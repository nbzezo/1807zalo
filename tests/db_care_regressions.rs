//! Failed writes are told, a wipe reports what it could not remove, deleted text leaves the file,
//! one connection stays open, and the vanish sweep reads only what it needs.

use std::path::Path;

use rusqlite::ffi;
use zalo_rust::chat::{ChatMessage, Thread, VANISH_EXPIRED_TEXT};
use zalo_rust::persist_queue::{failure_text, DAMAGED_TEXT};
use zalo_rust::store::{persist_threads, MessageStore};
use zalo_rust::{db_keeper, store_migration::remove_database};

const START: i64 = 1_700_000_000;

fn message(id: &str, text: &str, at: i64) -> ChatMessage {
    ChatMessage { id: id.into(), sender: "5550001".into(), text: text.into(), ts: at * 1000, ..Default::default() }
}

fn thread(messages: Vec<ChatMessage>) -> Thread {
    Thread { id: "100".into(), name: "An".into(), messages, ..Default::default() }
}

#[test]
fn only_messages_of_the_vanish_mode_are_due_and_the_next_one_is_known() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let list = thread(vec![
        message("9001", "trước khi bật", START - 5),
        message("9002", "hết hạn", START),
        message("9003", VANISH_EXPIRED_TEXT, START + 1),
        message("9004", "còn hạn", START + 50),
        message("9005", "còn hạn lâu hơn", START + 70),
    ]);
    persist_threads(&mut store, &[list]).unwrap();
    assert_eq!(store.vanishing("100", 500, START * 1000).unwrap(), (vec![], None), "off");
    store.upsert_thread_vanish("100", 60, START).unwrap();
    let at = |sec: i64| store.vanishing("100", 500, sec * 1000).unwrap();
    assert_eq!(at(START + 59), (vec![], Some((START + 60) * 1000)));
    assert_eq!(at(START + 60), (vec!["9002".to_owned()], Some((START + 110) * 1000)));
    assert_eq!(at(START + 200).1, None);
    assert_eq!(at(START + 200).0.len(), 3);
    assert!(store.vanishing("100", 1, (START + 110) * 1000).unwrap().0.is_empty(), "only the newest are looked at");
}

#[test]
fn deleted_text_is_gone_from_the_file_also_in_an_existing_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.db");
    let name = path.to_str().unwrap();
    let mut store = MessageStore::open(name).unwrap();
    let old = rusqlite::Connection::open(name).unwrap();
    old.execute_batch("INSERT INTO messages_fts(messages_fts, rank) VALUES('secure-delete', 0);").unwrap();
    drop((store, old));
    store = MessageStore::open(name).unwrap();
    let mut messages: Vec<_> = (0..40).map(|i| message(&format!("8{i:03}"), "thường", START + i)).collect();
    messages.push(message("9001", "xqzsecretword", START + 100));
    persist_threads(&mut store, &[thread(messages)]).unwrap();
    store.maintenance_compact().unwrap();
    let held = |needle: &[u8]| {
        ["h.db", "h.db-wal"].iter().any(|f| {
            let bytes = std::fs::read(dir.path().join(f)).unwrap_or_default();
            bytes.windows(needle.len()).any(|w| w == needle)
        })
    };
    assert!(held(b"xqzsecretword"));
    store.delete_message("100", "9001", (START + 100) * 1000).unwrap();
    store.maintenance_compact().unwrap();
    assert!(!held(b"xqzsecretword"), "neither the row nor the search index keeps it");
}

#[test]
fn a_kept_connection_spares_the_checkpoint_and_goes_before_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.db");
    let name = path.to_str().unwrap();
    let wal = dir.path().join("h.db-wal");
    let write = |id: &str| {
        let mut store = MessageStore::open(name).unwrap();
        persist_threads(&mut store, &[thread(vec![message(id, "a", START)])]).unwrap();
    };
    db_keeper::hold(name);
    assert!(!db_keeper::holds(name) && !path.exists(), "it creates no database");
    write("9001");
    assert!(!wal.exists(), "the last connection to close empties the journal");
    db_keeper::hold(name);
    write("9002");
    assert!(db_keeper::holds(name) && std::fs::metadata(&wal).unwrap().len() > 0);
    db_keeper::checkpoint();
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
    write("9003");
    assert_eq!(MessageStore::open(name).unwrap().messages_for("100", 9).unwrap().len(), 3);

    remove_database(&path).unwrap();
    assert!(!db_keeper::holds(name) && !path.exists() && !wal.exists());
    remove_database(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(remove_database(&path).is_err(), "what cannot be removed is reported");
}

#[test]
fn a_failed_write_says_what_to_do() {
    let told = |code| failure_text(&anyhow::Error::from(rusqlite::Error::SqliteFailure(ffi::Error::new(code), None)).context("x"));
    assert_eq!(told(ffi::SQLITE_CORRUPT), DAMAGED_TEXT);
    assert_eq!(told(ffi::SQLITE_NOTADB), DAMAGED_TEXT);
    assert!(told(ffi::SQLITE_FULL).contains("đầy"));
    assert!(told(ffi::SQLITE_READONLY).contains("quyền ghi"));
    assert!(told(ffi::SQLITE_BUSY).contains("tự thử lại"));
    assert!(failure_text(&anyhow::anyhow!("other")).contains("tự thử lại"));
}

#[test]
fn the_worker_reports_failed_writes_and_failed_wipes() {
    let read = |file: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap().replace("\r\n", "\n");
    let worker = read("src/app_core/worker.rs");
    assert!(worker.contains("GuiEvent::PersistFailed { origin: origin.clone(), tell }"));
    let wipe = &worker[worker.find("WorkerCmd::WipeLocalData => {").unwrap()..];
    let failed = wipe.find("if let Err(e) = removed {").unwrap();
    assert!(wipe.find("remove_database(db)?").unwrap() < failed);
    assert!(failed < wipe.find("send(GuiEvent::LocalDataWiped)").unwrap());
    assert!(read("src/app_core/exit.rs").contains("&& !persist_queue::is_failing()"));
}
