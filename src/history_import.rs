//! "Nhập lịch sử" (Settings → import history) runs here, off the UI thread.
//!
//! The import copies and upgrades the source, then writes the account database in one
//! transaction per source. For a large history that takes seconds, so the UI thread only
//! starts it and later merges the reloaded thread list it reports back.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::chat::Thread;
use crate::store::{import_history_from_path, ImportReport, MessageStore};

/// What a finished import hands back to the UI.
#[derive(Debug)]
pub struct HistoryImportOutcome {
    pub report: ImportReport,
    /// Every stored thread of the account with its newest messages, read after the import.
    pub threads: Vec<Thread>,
    /// Whether that read succeeded; `false` leaves the UI list as it was.
    pub refreshed: bool,
}

/// Import `src` into the account database at `db_path`, then read the account's threads back
/// (newest [`MessageStore::PRELOAD_MSGS`] messages each).
///
/// # Errors
/// Returns the Vietnamese message of the failed import.
pub fn run(src: &Path, db_path: &str) -> Result<HistoryImportOutcome, String> {
    let report = import_history_from_path(src, db_path).map_err(|e| format!("{e}"))?;
    let mut threads = Vec::new();
    let refreshed = MessageStore::open(db_path)
        .and_then(|store| store.hydrate_threads(&mut threads, MessageStore::PRELOAD_MSGS))
        .is_ok();
    Ok(HistoryImportOutcome { report, threads, refreshed })
}

/// Run [`run`] on a new thread and hand the result to `done` (on that thread). `done` runs
/// exactly once: also when the import panics, or, on the calling thread, when no thread can be
/// started.
pub fn spawn(
    src: PathBuf,
    db_path: String,
    done: impl FnOnce(Result<HistoryImportOutcome, String>) + Send + 'static,
) {
    let slot = Arc::new(Mutex::new(Some(done)));
    let worker_slot = Arc::clone(&slot);
    let started = std::thread::Builder::new()
        .name("history-import".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&src, &db_path)))
                .unwrap_or_else(|_| Err("Việc nhập lịch sử kết thúc ngoài dự kiến".to_string()));
            if result.is_err() {
                crate::logger::log_error("history_import", "import failed; reason shown to the user");
            }
            deliver(&worker_slot, result);
        });
    if started.is_err() {
        deliver(&slot, Err("Không khởi động được việc nhập lịch sử".to_string()));
    }
}

fn deliver<F: FnOnce(Result<HistoryImportOutcome, String>)>(
    slot: &Mutex<Option<F>>,
    result: Result<HistoryImportOutcome, String>,
) {
    let done = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(done) = done {
        done(result);
    }
}
