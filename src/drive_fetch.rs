//! Bring a chat file back from Google Drive: find it by its message or link, download it, open it
//! with the key of the account and check it, and only then put it where it was asked for.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use rusqlite::{Connection, OptionalExtension};

use crate::drive_backup::Drive;
use crate::drive_store::{self, FileStore, Kind, Stored};
use crate::local_backup::CANCELLED;

/// Prefix of the link of a file that came from a restored Zalo backup.
const RESTORED: &str = "backup-media:";

/// What the user opens: a link of a message, and the message when it is known.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub url: String,
    pub msg_id: Option<String>,
}

/// A file of the account that is on Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub msg_id: String,
    pub kind: Kind,
    /// Preview link of the message.
    pub thumb: Option<String>,
    pub stored: Stored,
}

/// The stored file behind `wanted`, `None` when it is not on Drive. A link alone is looked for in
/// the messages of all stored files.
///
/// # Errors
/// Returns the SQLite error.
pub fn find(conn: &Connection, wanted: &Wanted) -> Result<Option<Found>> {
    let known = wanted.msg_id.as_deref().or_else(|| wanted.url.strip_prefix(RESTORED));
    let msg_id = match known {
        Some(id) => Some(id.to_owned()),
        None if wanted.url.is_empty() => None,
        None => conn
            .query_row(
                "SELECT i.msg_id FROM drive_items i JOIN messages m ON m.msg_id = i.msg_id
                 WHERE i.state = 1 AND instr(m.raw_json, ?1) > 0 AND json_valid(m.raw_json)
                   AND ?1 IN (json_extract(m.raw_json, '$.link_url'), json_extract(m.raw_json, '$.photo_original_url'),
                              json_extract(m.raw_json, '$.link_thumb'))
                 ORDER BY i.ts DESC LIMIT 1",
                [&wanted.url],
                |r| r.get(0),
            )
            .optional()?,
    };
    let Some(msg_id) = msg_id else { return Ok(None) };
    let Some(stored) = drive_store::find(conn, &msg_id)? else { return Ok(None) };
    let (kind, raw): (String, Option<String>) = conn.query_row(
        "SELECT i.kind, m.raw_json FROM drive_items i LEFT JOIN messages m ON m.msg_id = i.msg_id WHERE i.msg_id = ?1",
        [&msg_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let raw: serde_json::Value = raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
    let thumb = raw["link_thumb"].as_str().filter(|url| !url.is_empty()).map(str::to_owned);
    Ok(Some(Found { msg_id, kind: Kind::parse(&kind), thumb, stored }))
}

/// Unfinished copies next to the target; removed however the fetch ends.
struct Parts {
    sealed: PathBuf,
    plain: PathBuf,
}

impl Drop for Parts {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.sealed);
        let _ = std::fs::remove_file(&self.plain);
    }
}

/// Write the original content of `stored` to `target`, replacing what is there. `target` only
/// changes once the whole file is there and checked.
///
/// # Errors
/// Returns a Vietnamese error when Drive cannot be read, no key opens the file, it is damaged, it
/// cannot be written here, or `cancelled` was set.
pub async fn fetch(
    drive: &Drive,
    store: &FileStore,
    stored: &Stored,
    target: &Path,
    cancelled: &Arc<AtomicBool>,
    progress: &dyn Fn(u64, u64),
) -> Result<()> {
    let dir = target.parent().context("Đường dẫn lưu tệp không hợp lệ")?;
    std::fs::create_dir_all(dir)?;
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).map_err(|_| anyhow::anyhow!("Không tạo được số ngẫu nhiên"))?;
    let name = format!(".{:016x}", u64::from_be_bytes(raw));
    let parts = Parts { sealed: dir.join(format!("{name}.sealed")), plain: dir.join(format!("{name}.part")) };
    let stopped = async {
        while !cancelled.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        biased;
        () = stopped => bail!(CANCELLED),
        done = drive.download(&stored.drive_id, &parts.sealed, progress) => done?,
    }
    let (store, hash, target, cancelled) = (store.clone(), stored.hash.clone(), target.to_owned(), cancelled.clone());
    tokio::task::spawn_blocking(move || {
        drive_store::open(&store, &parts.sealed, &parts.plain, &hash, &cancelled)?;
        std::fs::rename(&parts.plain, &target).context("Không ghi được tệp vào máy")
    })
    .await
    .context("Tác vụ mở tệp kết thúc ngoài dự kiến")?
}

/// Extensions of files that run something when they are opened.
const PROGRAMS: &[&str] = &[
    "app", "appimage", "appref-ms", "apk", "bat", "chm", "cmd", "com", "command", "cpl", "deb", "desktop", "dmg",
    "exe", "gadget", "hta", "htm", "html", "inf", "iso", "img", "jar", "js", "jse", "lnk", "msc", "msi", "msix",
    "msp", "pif", "pkg", "ps1", "py", "pyw", "reg", "rpm", "run", "scr", "scf", "sh", "svg", "url", "vb", "vbe",
    "vbs", "vhd", "vhdx", "website", "workflow", "ws", "wsc", "wsf", "wsh", "xll",
];

/// Whether opening the file `name` could run a program. Such a file is only shown in its folder.
#[must_use]
pub fn may_run(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']);
    name.rsplit_once('.').is_none_or(|(_, ext)| PROGRAMS.contains(&ext.to_ascii_lowercase().as_str()))
}
