//! The directory for temporary files without links in its path. On macOS it lies behind `/var`,
//! a link, and the app refuses links on the way to the files of a note.

use std::path::PathBuf;

pub fn real_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir();
    // Windows would answer with a `\\?\` path, which the app never uses.
    if cfg!(windows) {
        return dir;
    }
    dir.canonicalize().unwrap_or(dir)
}
