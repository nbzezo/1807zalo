//! The thread-row upsert that every persist batch runs once per thread goes through the
//! connection's statement cache, like the message upsert since P1, and still merges rows the
//! same way.

use zalo_rust::store::{MessageStore, StoredThread};

fn store_src() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/store.rs"))
        .unwrap()
        .replace("\r\n", "\n")
}

fn body<'a>(src: &'a str, signature: &str) -> &'a str {
    let start = src.find(signature).expect(signature);
    let end = start + src[start..].find("\n    }\n").expect("end of fn");
    &src[start..end]
}

#[test]
fn the_thread_upsert_path_runs_its_statements_through_the_statement_cache() {
    let src = store_src();
    for signature in ["    fn upsert_thread_on_conn(", "    fn upsert_thread_vanish_on_conn("] {
        let body = body(&src, signature);
        assert!(!body.contains("conn.execute("), "compile-per-call execute in {signature}");
        assert!(body.contains("cached_execute(conn,"), "{signature} uses the statement cache");
    }
}

fn thread(name: &str, last_ts: i64, vanish: i64) -> StoredThread {
    StoredThread {
        thread_id: "5550001".into(),
        name: name.into(),
        is_group: false,
        last_ts,
        vanish_duration_sec: vanish,
        vanish_started_at_sec: if vanish > 0 { 100 } else { 0 },
        last_read_msg_id: String::new(),
    }
}

fn row(store: &MessageStore) -> (String, i64, i64, i64) {
    store
        .conn
        .query_row(
            "SELECT name, last_ts, vanish_duration_sec, (SELECT COUNT(*) FROM thread_vanish WHERE thread_id = '5550001')
             FROM threads WHERE thread_id = '5550001'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

#[test]
fn repeated_thread_upserts_merge_the_row_as_before() {
    let mut store = MessageStore::open(":memory:").unwrap();
    for _ in 0..3 {
        store.upsert_thread_with_vanish_intent(&thread("An", 10, 3600), true).unwrap();
    }
    assert_eq!(row(&store), ("An".into(), 10, 3600, 1));
    // An older `last_ts` never moves it back; a generic name never replaces a real one.
    store.upsert_thread_with_vanish_intent(&thread("Người dùng 5550001", 5, 3600), true).unwrap();
    assert_eq!(row(&store), ("An".into(), 10, 3600, 1));
    // A history-only upsert keeps the vanish setting; the user turning it off removes it.
    store.upsert_thread(&thread("An", 20, 0)).unwrap();
    assert_eq!(row(&store), ("An".into(), 20, 3600, 1));
    store.upsert_thread_with_vanish_intent(&thread("An", 20, 0), true).unwrap();
    assert_eq!(row(&store), ("An".into(), 20, 0, 0));
}
