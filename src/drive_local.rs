//! Copies of stored chat files on this machine, and the room the store takes on Drive.
//!
//! A copy is only removed after Drive was seen to still hold the same file, a backup that carries
//! its key and catalogue exists, and the copy is byte for byte what was uploaded. Downloads,
//! files the user sent and thumbnails are not copies in this sense and are never looked at.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Result};
use rusqlite::{params, Connection};

use crate::drive_backup::Drive;
use crate::drive_store::{self, FileStore, Kind, Stored};
use crate::local_backup::CANCELLED;

/// Schema step 19: messages whose file always stays on this machine.
pub(crate) fn add_pinned_column(conn: &Connection) -> Result<()> {
    let there: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('drive_items') WHERE name = 'pinned')",
        [],
        |r| r.get(0),
    )?;
    if !there {
        conn.execute_batch("ALTER TABLE drive_items ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;")?;
    }
    Ok(())
}

/// A stored file that is also on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCopy {
    pub msg_id: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub pinned: bool,
    /// Unix seconds it was last opened or downloaded.
    pub opened: i64,
    hash: String,
    drive_id: String,
    stored_bytes: u64,
    uploaded_at: i64,
}

/// Folder, below the media folder of the account, of the copy made for a stored file.
#[must_use]
pub fn copy_dir(media: &Path, hash: &str) -> PathBuf {
    let short: String = hash.chars().take(16).collect();
    media.join("files").join(format!("drive_{short}"))
}

/// The copy made for the file `stored`, below the media folder `media` of the account.
#[must_use]
pub fn copy_of(media: &Path, stored: &Stored) -> Option<PathBuf> {
    let dir = copy_dir(media, &stored.hash);
    let copies = names(&dir).into_iter().filter(|name| !name.starts_with('.')).map(|name| dir.join(name));
    let whole = |path: &PathBuf| path.metadata().is_ok_and(|meta| meta.is_file() && meta.len() == stored.bytes);
    copies.into_iter().find(whole)
}

/// File name of the local copy of a chat video.
#[must_use]
pub fn video_name(url: &str) -> String {
    format!("zlite_video_{}.mp4", crate::crypto::md5_hex(url))
}

fn names(dir: &Path) -> BTreeSet<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.filter_map(|entry| entry.file_name().into_string().ok()).collect()
}

fn seconds(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).ok().and_then(|d| i64::try_from(d.as_secs()).ok()).unwrap_or(0)
}

/// Note that the copy at `path` was opened now: the time it is kept starts again.
pub fn touch(path: &Path) {
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Stored files that are on this machine, below the media folder `media` of the account; only
/// those of one conversation when `thread` is given. Messages with the same file share a path.
///
/// # Errors
/// Returns the SQLite error.
pub fn copies(conn: &Connection, media: &Path, thread: Option<&str>) -> Result<Vec<LocalCopy>> {
    let (files, videos, voices) =
        (names(&media.join("files")), names(&media.join("videos")), names(&media.join("voices")));
    if files.is_empty() && videos.is_empty() && voices.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = conn.prepare(
        "SELECT i.msg_id, i.kind, i.pinned, f.hash, f.drive_id, f.bytes, f.stored_bytes, f.uploaded_at,
                CASE WHEN i.kind = 'video' THEN (SELECT m.raw_json FROM messages m WHERE m.msg_id = i.msg_id) END
         FROM drive_items i JOIN drive_files f ON f.hash = i.hash
         WHERE i.state = 1 AND (?1 IS NULL OR i.thread_id = ?1)",
    )?;
    let positive = |n: i64| u64::try_from(n).unwrap_or(0);
    let mut rows = found.query([thread])?;
    let mut copies = Vec::new();
    while let Some(row) = rows.next()? {
        let (msg_id, kind, hash): (String, String, String) = (row.get(0)?, row.get(1)?, row.get(3)?);
        let mut paths = Vec::new();
        let dir = copy_dir(media, &hash);
        if dir.file_name().and_then(|n| n.to_str()).is_some_and(|name| files.contains(name)) {
            paths.extend(names(&dir).into_iter().filter(|name| !name.starts_with('.')).map(|name| dir.join(name)));
        }
        match Kind::parse(&kind) {
            Kind::Video => {
                let raw: Option<String> = row.get(8)?;
                let raw: serde_json::Value =
                    raw.and_then(|raw| serde_json::from_str(&raw).ok()).unwrap_or_default();
                let name = raw["link_url"].as_str().map(video_name);
                paths.extend(name.filter(|name| videos.contains(name)).map(|name| media.join("videos").join(name)));
            }
            Kind::Voice => {
                let id: String = msg_id
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                    .collect();
                for prefix in [format!("voice_{id}_"), format!("voice_{id}.")] {
                    let mine = voices.range(prefix.clone()..).take_while(|name| name.starts_with(&prefix));
                    paths.extend(mine.map(|name| media.join("voices").join(name)));
                }
            }
            Kind::Photo | Kind::Document => {}
        }
        let bytes = positive(row.get(5)?);
        for path in paths {
            let Ok(meta) = path.symlink_metadata() else { continue };
            if !meta.is_file() || meta.len() != bytes {
                continue;
            }
            copies.push(LocalCopy {
                msg_id: msg_id.clone(),
                path,
                bytes,
                pinned: row.get(2)?,
                opened: meta.modified().map(seconds).unwrap_or(0),
                hash: hash.clone(),
                drive_id: row.get(4)?,
                stored_bytes: positive(row.get(6)?),
                uploaded_at: row.get(7)?,
            });
        }
    }
    Ok(copies)
}

/// Keep the file of a message on this machine, or let it go again.
///
/// # Errors
/// Returns the SQLite error.
pub fn set_pinned(conn: &Connection, msg_id: &str, pinned: bool) -> Result<()> {
    conn.execute("UPDATE drive_items SET pinned = ?2 WHERE msg_id = ?1", params![msg_id, pinned])?;
    Ok(())
}

/// What [`Sweep::run`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swept {
    pub removed: u64,
    pub bytes: u64,
    /// Copies kept because no backup carries their key and catalogue yet.
    pub needs_backup: bool,
}

/// One look for copies that were kept long enough.
pub struct Sweep<'a> {
    pub drive: &'a Drive,
    pub db: &'a Path,
    /// Media folder of the account.
    pub media: &'a Path,
    pub store: &'a FileStore,
    /// Unix seconds of the last finished backup.
    pub last_backup: i64,
    pub now: i64,
    pub cancelled: &'a AtomicBool,
}

impl Sweep<'_> {
    /// Remove copies not opened for as long as the settings say.
    ///
    /// # Errors
    /// Returns an error when the catalogue or Drive cannot be read, or the run was cancelled.
    pub async fn run(&self) -> Result<Swept> {
        let mut swept = Swept::default();
        let Some(keep) = self.store.keep.secs() else { return Ok(swept) };
        let mut by_path: HashMap<PathBuf, LocalCopy> = HashMap::new();
        for copy in copies(&drive_store::connect(self.db)?, self.media, None)? {
            let pinned = copy.pinned;
            by_path.entry(copy.path.clone()).or_insert(copy).pinned |= pinned;
        }
        let old = |copy: &LocalCopy| !copy.pinned && copy.opened > 0 && copy.opened.saturating_add(keep) <= self.now;
        for copy in by_path.into_values().filter(old) {
            ensure!(!self.cancelled.load(Ordering::SeqCst), CANCELLED);
            if copy.uploaded_at >= self.last_backup {
                swept.needs_backup = true;
                continue;
            }
            if drive_store::fingerprint(&copy.path).ok() != Some((copy.hash.clone(), copy.bytes)) {
                continue;
            }
            let there = crate::drive_backup::until_cancelled(self.cancelled, self.drive.size_of(&copy.drive_id)).await?;
            let untouched = copy.path.metadata().and_then(|meta| meta.modified()).map(seconds).ok() == Some(copy.opened);
            if there == Some(copy.stored_bytes) && untouched && std::fs::remove_file(&copy.path).is_ok() {
                if let Some(dir) = copy.path.parent().filter(|dir| *dir == copy_dir(self.media, &copy.hash)) {
                    let _ = std::fs::remove_dir(dir);
                }
                swept.removed += 1;
                swept.bytes += copy.bytes;
            }
        }
        Ok(swept)
    }
}

/// Room taken on Drive by the files of one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Month {
    /// "2026-12", by the newest message with the file.
    pub key: String,
    pub files: u64,
    pub bytes: u64,
}

/// Room taken on Drive by the files of one conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadUse {
    pub thread_id: String,
    pub name: String,
    pub is_group: bool,
    pub bytes: u64,
}

/// What the store holds, for the page that manages it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    /// Largest first.
    pub kinds: Vec<(Kind, u64)>,
    /// Largest first. A file sent to two conversations counts in both.
    pub threads: Vec<ThreadUse>,
    /// Newest first.
    pub months: Vec<Month>,
}

/// Each stored file once, with its month and the kind of its message.
const FILES: &str = "SELECT f.hash, f.drive_id, f.stored_bytes, MIN(i.kind) AS kind,
        strftime('%Y-%m', MAX(i.ts) / 1000, 'unixepoch', 'localtime') AS month
    FROM drive_files f JOIN drive_items i ON i.hash = f.hash AND i.state = 1 GROUP BY f.hash";

/// Measure the store.
///
/// # Errors
/// Returns the SQLite error.
pub fn usage(conn: &Connection) -> Result<Usage> {
    let positive = |n: i64| u64::try_from(n).unwrap_or(0);
    let mut kinds = conn.prepare(&format!("SELECT kind, SUM(stored_bytes) FROM ({FILES}) GROUP BY kind ORDER BY 2 DESC"))?;
    let kinds = kinds.query_map([], |r| Ok((Kind::parse(&r.get::<_, String>(0)?), positive(r.get(1)?))))?;
    let kinds = kinds.collect::<rusqlite::Result<_>>()?;
    let mut months = conn
        .prepare(&format!("SELECT month, COUNT(*), SUM(stored_bytes) FROM ({FILES}) GROUP BY month ORDER BY month DESC"))?;
    let months =
        months.query_map([], |r| Ok(Month { key: r.get(0)?, files: positive(r.get(1)?), bytes: positive(r.get(2)?) }))?;
    let months = months.collect::<rusqlite::Result<_>>()?;
    let mut threads = conn.prepare(
        "SELECT u.thread_id, COALESCE(t.name, ''), COALESCE(t.is_group, 0), u.bytes
         FROM (SELECT thread_id, SUM(stored_bytes) AS bytes FROM
                 (SELECT DISTINCT i.thread_id, f.hash, f.stored_bytes FROM drive_items i
                  JOIN drive_files f ON f.hash = i.hash WHERE i.state = 1)
               GROUP BY thread_id) u
         LEFT JOIN threads t ON t.thread_id = u.thread_id ORDER BY u.bytes DESC, u.thread_id",
    )?;
    let threads = threads.query_map([], |r| {
        Ok(ThreadUse { thread_id: r.get(0)?, name: r.get(1)?, is_group: r.get(2)?, bytes: positive(r.get(3)?) })
    })?;
    let threads = threads.collect::<rusqlite::Result<_>>()?;
    Ok(Usage { kinds, threads, months })
}

/// One file of a month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthFile {
    /// Newest message with the file.
    pub msg_id: String,
    hash: String,
    drive_id: String,
    /// Whether this machine has a copy.
    pub here: bool,
    pub kind: Kind,
    /// Text of the message: the name of a document.
    pub text: String,
    /// Unix milliseconds.
    pub ts: i64,
}

/// Files of the month `key`, as [`usage`] counts them.
///
/// # Errors
/// Returns the SQLite error.
pub fn month_files(conn: &Connection, media: &Path, key: &str) -> Result<Vec<MonthFile>> {
    let here: HashSet<String> = copies(conn, media, None)?.into_iter().map(|copy| copy.hash).collect();
    let mut found = conn.prepare(&format!(
        "SELECT i.msg_id, x.hash, x.drive_id, i.kind, COALESCE(m.text, ''), i.ts
         FROM ({FILES}) x
         JOIN drive_items i ON i.msg_id =
             (SELECT msg_id FROM drive_items WHERE hash = x.hash AND state = 1 ORDER BY ts DESC, msg_id LIMIT 1)
         LEFT JOIN messages m ON m.msg_id = i.msg_id
         WHERE x.month = ?1"
    ))?;
    let rows = found.query_map([key], |r| {
        let hash: String = r.get(1)?;
        Ok(MonthFile {
            msg_id: r.get(0)?,
            here: here.contains(&hash),
            hash,
            drive_id: r.get(2)?,
            kind: Kind::parse(&r.get::<_, String>(3)?),
            text: r.get(4)?,
            ts: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Delete `files` from Drive for good and leave their messages out of the store; copies on this
/// machine stay. The number deleted so far goes to `progress`.
///
/// # Errors
/// Returns an error when Drive refuses, cannot be reached, or the run was cancelled; what was
/// deleted until then is recorded.
pub async fn delete_files(
    drive: &Drive,
    db: &Path,
    files: &[MonthFile],
    cancelled: &AtomicBool,
    progress: &dyn Fn(usize),
) -> Result<()> {
    for (done, file) in files.iter().enumerate() {
        ensure!(!cancelled.load(Ordering::SeqCst), CANCELLED);
        progress(done);
        drive.delete(&file.drive_id).await?;
        let mut conn = drive_store::connect(db)?;
        let tx = conn.transaction()?;
        tx.execute("UPDATE drive_items SET state = 2, forced = 0, hash = NULL, error = '' WHERE hash = ?1 AND state = 1", [&file.hash])?;
        tx.execute("DELETE FROM drive_files WHERE hash = ?1", [&file.hash])?;
        tx.commit()?;
    }
    Ok(())
}

/// Whole days, at least one, until a copy opened at `opened` may be removed.
#[must_use]
pub fn days_left(store: &FileStore, opened: i64, now: i64) -> Option<i64> {
    const DAY: i64 = 24 * 60 * 60;
    store.keep.secs().map(|keep| ((opened + keep - now).max(1) + DAY - 1) / DAY)
}
