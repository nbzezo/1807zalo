//! Where received attachments were saved on this machine, so the message menu can offer
//! "Mở thư mục" (reveal the file in the OS file manager).
//!
//! Paths are remembered per attachment URL for the session. After a restart the expected
//! location (download folder + resolved file name) is checked instead.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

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
