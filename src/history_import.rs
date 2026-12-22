//! "Nhập lịch sử" (Settings → import history) runs here, off the UI thread.
//!
//! The import copies and upgrades the source, then writes the account database in one
//! transaction per source. For a large history that takes seconds, so the UI thread only
//! starts it and later merges the reloaded thread list it reports back.
//!
//! While a spawned import runs, its destination is registered ([`is_importing_into`]) so that
//! deleting that account's files waits: the import would recreate the database afterwards.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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

/// Destinations of running imports, by database file name (`<uin>_history.db` names an account
/// whatever the data directory), with how many imports target each.
fn running() -> &'static Mutex<HashMap<OsString, usize>> {
    static RUNNING: OnceLock<Mutex<HashMap<OsString, usize>>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Marks an import into one database as running until dropped (also while unwinding).
#[must_use = "the import counts as running only while the guard lives"]
pub struct RunningImport {
    key: Option<OsString>,
}

impl Drop for RunningImport {
    fn drop(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        let mut map = running().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = map.get_mut(&key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                map.remove(&key);
            }
        }
    }
}

/// Register an import into `db_path` as running (see [`is_importing_into`]). [`spawn`] does
/// this itself; a direct [`run`] call is not registered.
pub fn begin_import(db_path: &str) -> RunningImport {
    let key = Path::new(db_path).file_name().map(OsString::from);
    if let Some(key) = &key {
        let mut map = running().lock().unwrap_or_else(|e| e.into_inner());
        *map.entry(key.clone()).or_insert(0) += 1;
    }
    RunningImport { key }
}

/// Whether a spawned import is writing the database `db` (matched by file name).
#[must_use]
pub fn is_importing_into(db: &Path) -> bool {
    db.file_name().is_some_and(|name| {
        running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .is_some_and(|count| *count > 0)
    })
}

/// Run [`run`] on a new thread and hand the result to `done` (on that thread). `done` runs
/// exactly once: also when the import panics, or, on the calling thread, when no thread can be
/// started. The destination stays registered as running until `done` has returned.
pub fn spawn(
    src: PathBuf,
    db_path: String,
    done: impl FnOnce(Result<HistoryImportOutcome, String>) + Send + 'static,
) {
    let slot = Arc::new(Mutex::new(Some(done)));
    let worker_slot = Arc::clone(&slot);
    let guard = begin_import(&db_path);
    let started = std::thread::Builder::new()
        .name("history-import".into())
        .spawn(move || {
            let _running = guard;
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
