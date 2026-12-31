//! Where received attachments were saved on this machine, so the message menu can offer
//! "Mở thư mục" (reveal the file in the OS file manager).
//!
//! Paths are remembered per attachment URL for the session. After a restart the database of the
//! account tells them ([`on_machine`]), else the expected location (download folder + resolved
//! file name) is checked.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::drive_fetch::Wanted;

/// Where the file of a message already is, as far as the database of the account tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnMachine {
    /// Where the user saved it, or sent it from.
    pub saved: Option<PathBuf>,
    /// The copy the app made to open or play it. It goes away once it was kept long enough. Only
    /// looked for when the user has none.
    pub kept: Option<PathBuf>,
}

/// Look for the file of a message on this machine. `media` is the media folder of the account.
///
/// # Errors
/// Returns the SQLite error.
pub fn on_machine(conn: &rusqlite::Connection, media: &Path, wanted: &Wanted) -> anyhow::Result<OnMachine> {
    let saved = crate::drive_store::saved_path(conn, &wanted.url, wanted.msg_id.as_deref())?;
    if saved.is_some() {
        return Ok(OnMachine { saved, kept: None });
    }
    let played = media.join("videos").join(crate::drive_local::video_name(&wanted.url));
    if played.metadata().is_ok_and(|meta| meta.is_file() && meta.len() > 0) {
        return Ok(OnMachine { saved, kept: Some(played) });
    }
    let stored = crate::drive_fetch::find(conn, wanted)?;
    let kept = stored.and_then(|found| crate::drive_local::copy_of(media, &found.stored));
    Ok(OnMachine { saved, kept })
}

/// Saved-file paths keyed by attachment URL, plus URLs whose download should reveal the file
/// once it finishes.
#[derive(Debug, Default)]
pub struct DownloadedFiles {
    by_url: HashMap<String, PathBuf>,
    reveal_when_done: HashSet<String>,
}

impl DownloadedFiles {
    /// Remember that the attachment at `url` was saved to `path`.
    pub fn record(&mut self, url: &str, path: impl Into<PathBuf>) {
        if url.trim().is_empty() {
            return;
        }
        self.by_url.insert(url.to_string(), path.into());
    }

    /// The saved path remembered for `url`, if any.
    pub fn path_for(&self, url: &str) -> Option<&Path> {
        self.by_url.get(url).map(PathBuf::as_path)
    }

    /// Forget the path for `url` (the file was moved or deleted).
    pub fn forget(&mut self, url: &str) {
        self.by_url.remove(url);
    }

    /// Reveal the file of `url` once its download finishes.
    pub fn reveal_when_done(&mut self, url: &str) {
        self.reveal_when_done.insert(url.to_string());
    }

    /// True (once) when the finished download of `url` should be revealed.
    pub fn take_reveal(&mut self, url: &str) -> bool {
        self.reveal_when_done.remove(url)
    }

    /// Drop pending reveals, keeping remembered paths (a download failed or was cancelled).
    pub fn cancel_reveal(&mut self, url: &str) {
        self.reveal_when_done.remove(url);
    }
}

/// Find the saved copy of an attachment: the remembered path when it still exists, else
/// `download_dir/file_name` when that exists. `exists` is the file-existence probe.
pub fn locate_saved_file(
    remembered: Option<&Path>,
    download_dir: &Path,
    file_name: &str,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(path) = remembered.filter(|p| exists(p)) {
        return Some(path.to_path_buf());
    }
    let name = file_name.trim();
    if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
        return None;
    }
    let guess = download_dir.join(name);
    exists(&guess).then_some(guess)
}

/// Destination picked in the "save as" dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveTarget {
    pub path: PathBuf,
    /// The path existed when the dialog closed, so the user agreed to replace it.
    pub replace: bool,
}

impl SaveTarget {
    /// Folder the file goes into; empty when the path has no parent.
    pub fn dir(&self) -> &Path {
        self.path.parent().unwrap_or_else(|| Path::new(""))
    }

    pub fn file_name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Folder the "save as" dialog starts in: the one used last when it still exists, else the
/// configured download folder.
pub fn save_dialog_start_dir(
    last_dir: &str,
    download_dir: &Path,
    is_dir: impl Fn(&Path) -> bool,
) -> PathBuf {
    let last = Path::new(last_dir.trim());
    if !last.as_os_str().is_empty() && is_dir(last) {
        last.to_path_buf()
    } else {
        download_dir.to_path_buf()
    }
}

/// Move a finished download onto the exact path the user picked. Downloads first land under a
/// fresh name, so a failed transfer never damages the file being replaced. When the move is not
/// possible (the old file is open elsewhere, or another file took the name meanwhile) the
/// download keeps its own name and that path is returned.
pub fn settle_saved_file(saved: PathBuf, target: &SaveTarget) -> PathBuf {
    if saved == target.path || (!target.replace && target.path.exists()) {
        return saved;
    }
    match std::fs::rename(&saved, &target.path) {
        Ok(()) => target.path.clone(),
        Err(e) => {
            crate::logger::log_error("downloaded_files::settle", &format!("rename failed: {}", e.kind()));
            saved
        }
    }
}
