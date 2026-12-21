//! "Nhập lịch sử" runs off the UI thread: the Settings handler only starts it, a worker thread
//! imports and reloads the thread list, and the result comes back once. Temp files only, no
//! network, no real `session.json`.

use std::path::Path;
use std::sync::mpsc::channel;
use std::time::Duration;

use rusqlite::Connection;
use zalo_rust::history_import;
use zalo_rust::store::MessageStore;

fn write_source(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE messages (
            msg_id TEXT PRIMARY KEY, thread_id TEXT NOT NULL, sender_id TEXT, sender_name TEXT,
            text TEXT, msg_type TEXT, ts INTEGER, is_outgoing INTEGER, raw_json TEXT);
         CREATE TABLE threads (thread_id TEXT PRIMARY KEY, name TEXT, is_group INTEGER, last_ts INTEGER);
         INSERT INTO messages VALUES ('m1', '111', '111', 'An', 'xin chào', 'webchat', 1700000000000, 0, '');
         INSERT INTO threads VALUES ('111', 'An', 0, 1700000000000);
         PRAGMA user_version = 8;",
    )
    .unwrap();
}

#[test]
fn run_imports_and_reads_the_account_threads_back() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("old.db");
    write_source(&src);
    let dst = dir.path().join("dst.db").to_string_lossy().into_owned();

    let outcome = history_import::run(&src, &dst).unwrap();
    assert_eq!(outcome.report.messages_imported, 1);
    assert!(outcome.refreshed);
    let thread = outcome
        .threads
        .iter()
        .find(|t| t.id == "111")
        .expect("the imported thread is in the reloaded list");
    assert!(thread.messages.iter().any(|m| m.text == "xin chào"));

    let store = MessageStore::open(&dst).unwrap();
    let rows: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn spawn_runs_on_its_own_thread_and_reports_once() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("old.db");
    write_source(&src);
    let dst = dir.path().join("dst.db").to_string_lossy().into_owned();

    let (tx, rx) = channel();
    history_import::spawn(src, dst, move |result| {
        let name = std::thread::current().name().map(str::to_owned);
        let _ = tx.send((name, result.map(|o| o.report.messages_imported)));
    });
    let (name, result) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(name.as_deref(), Some("history-import"), "not run on the caller's thread");
    assert_eq!(result, Ok(1));
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "reported exactly once");
}

#[test]
fn spawn_reports_a_failed_import_in_vietnamese() {
    let dir = tempfile::tempdir().unwrap();
    let dst = dir.path().join("dst.db").to_string_lossy().into_owned();
    let (tx, rx) = channel();
    history_import::spawn(dir.path().join("missing.db"), dst, move |result| {
        let _ = tx.send(result.map(|o| o.report.messages_imported));
    });
    let err = rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap_err();
    assert!(err.contains("không tồn tại"), "{err}");
}

#[test]
fn the_settings_handler_does_not_import_on_the_ui_thread() {
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    let gui = include_str!("../src/gui.rs").replace("\r\n", "\n");
    for (name, source) in [("src/gui/modals.rs", &modals), ("src/gui.rs", &gui)] {
        assert!(
            !source.contains("store::import_history_from_path"),
            "{name} must start the import through history_import::spawn"
        );
    }
    assert!(modals.contains("crate::history_import::spawn("));
    assert!(
        modals.contains("PickPurpose::MigrateDir | PickPurpose::MigrateFile => self.start_history_import(dir_path)"),
        "both pickers go through the background start"
    );
}

#[test]
fn a_local_wipe_and_a_history_import_never_overlap() {
    let modals = include_str!("../src/gui/modals.rs").replace("\r\n", "\n");
    assert!(
        modals.contains("if self.history_import_in_flight {\n                self.show_toast(\"Đang nhập lịch sử; hãy chờ nhập xong rồi xoá dữ liệu cục bộ.\");"),
        "the wipe is refused while an import writes the database"
    );
    let start = modals
        .split("fn start_history_import(")
        .nth(1)
        .and_then(|body| body.split("crate::history_import::spawn(").next())
        .unwrap();
    assert!(start.contains("if self.local_wipe_pending {"), "the import is refused during a wipe");
}
