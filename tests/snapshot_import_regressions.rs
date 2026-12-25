//! The stored conversation list is imported at startup while other parts of the program write to
//! the same database.

use std::sync::atomic::{AtomicBool, Ordering};

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::store::MessageStore;

fn thread(number: i64) -> Thread {
    let message =
        ChatMessage { id: format!("m{number}"), text: "Chào".into(), ts: 1_000 + number, ..Default::default() };
    Thread { id: (1_000 + number).to_string(), name: "An".into(), messages: vec![message], ..Default::default() }
}

#[test]
fn the_import_waits_for_other_writers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db").to_string_lossy().into_owned();
    let mut store = MessageStore::open(&path).unwrap();
    let mut other = MessageStore::open(&path).unwrap();
    let snapshot = serde_json::to_vec(&(0..300).map(thread).collect::<Vec<_>>()).unwrap();
    let done = AtomicBool::new(false);
    let imported = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                other.set_draft("7", "Đang viết", "", 1).unwrap();
                std::thread::yield_now();
            }
        });
        let imported = store.ingest_startup_snapshot(snapshot.as_slice());
        done.store(true, Ordering::Relaxed);
        imported
    });
    assert_eq!(imported.unwrap().len(), 300);
}
