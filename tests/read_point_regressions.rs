//! Regression tests for T4: a thread's read point only moves forward, in RAM and in SQLite,
//! and both follow the same merge rule.

use zalo_rust::store::{MessageStore, StoredMessage, StoredThread};
use zalo_rust::unread::{merged_read_point, UnreadState};

const TID: &str = "1000000000000000001";

/// (stored read point, incoming read point, expected read point). `None` = nothing stored.
const CASES: &[(Option<&str>, &str, Option<&str>)] = &[
    // any + empty -> old
    (Some("100"), "", Some("100")),
    (Some("local_abc"), "", Some("local_abc")),
    (None, "", None),
    // none / empty + anything -> new
    (None, "100", Some("100")),
    (Some(""), "100", Some("100")),
    (None, "fixture-1", Some("fixture-1")),
    (Some(""), "local_abc", Some("local_abc")),
    // numeric + numeric -> larger, ties keep old
    (Some("100"), "90", Some("100")),
    (Some("90"), "100", Some("100")),
    (Some("999"), "1000", Some("1000")),
    (Some("1000"), "999", Some("1000")),
    (Some("100"), "100", Some("100")),
    (Some("7590000000000000001"), "7590000000000000002", Some("7590000000000000002")),
    (Some("7590000000000000002"), "7590000000000000001", Some("7590000000000000002")),
    // leading zeros compare by value; the stored text is kept as received
    (Some("0100"), "99", Some("0100")),
    (Some("99"), "0100", Some("0100")),
    // numeric + non-numeric -> old
    (Some("100"), "local_abc", Some("100")),
    // non-numeric + numeric -> new
    (Some("local_abc"), "100", Some("100")),
    // non-numeric + non-numeric -> new
    (Some("local_abc"), "local_def", Some("local_def")),
];

fn stored_read_point(db: &MessageStore, tid: &str) -> Option<String> {
    db.all_threads()
        .unwrap()
        .into_iter()
        .find(|t| t.thread_id == tid)
        .map(|t| t.last_read_msg_id)
}

fn norm(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

#[test]
fn merge_rule_table_in_rust() {
    for &(old, new, want) in CASES {
        assert_eq!(merged_read_point(old, new), want, "old={old:?} new={new:?}");
    }
}

#[test]
fn merge_rule_table_in_sql_matches_rust() {
    for &(old, new, want) in CASES {
        let mut db = MessageStore::open(":memory:").unwrap();
        if let Some(old) = old {
            db.set_thread_read(TID, old).unwrap();
        }
        db.set_thread_read(TID, new).unwrap();
        let got = norm(stored_read_point(&db, TID));
        let rust = merged_read_point(old, new).filter(|s| !s.is_empty()).map(str::to_string);
        assert_eq!(got, rust, "SQL and Rust differ: old={old:?} new={new:?}");
        assert_eq!(got.as_deref(), want.filter(|s| !s.is_empty()), "old={old:?} new={new:?}");
    }
}

fn thread(read: &str) -> StoredThread {
    StoredThread {
        thread_id: TID.into(),
        name: "User A".into(),
        last_ts: 1_780_000_000_000,
        last_read_msg_id: read.into(),
        ..Default::default()
    }
}

#[test]
fn upsert_thread_never_moves_the_read_point_back_or_clears_it() {
    let mut db = MessageStore::open(":memory:").unwrap();
    db.upsert_thread(&thread("200")).unwrap();
    db.upsert_thread(&thread("150")).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("200"));
    db.upsert_thread(&thread("")).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("200"));
    db.upsert_thread(&thread("250")).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("250"));
}

#[test]
fn upsert_thread_keeps_a_non_numeric_fallback_point() {
    let mut db = MessageStore::open(":memory:").unwrap();
    db.upsert_thread(&thread("fixture-1")).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("fixture-1"));
    db.upsert_thread(&thread("300")).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("300"));
}

#[test]
fn sync_batch_with_older_read_point_does_not_move_back() {
    let mut db = MessageStore::open(":memory:").unwrap();
    db.set_thread_read(TID, "500").unwrap();
    let msg = StoredMessage {
        msg_id: "450".into(),
        thread_id: TID.into(),
        sender_id: "fixture-sender".into(),
        sender_name: "User A".into(),
        text: "hello".into(),
        msg_type: "text".into(),
        ts: 1_780_000_000_000,
        is_outgoing: false,
        raw_json: "{}".into(),
    };
    db.upsert_sync_batch(&[thread("450")], &[msg]).unwrap();
    assert_eq!(stored_read_point(&db, TID).as_deref(), Some("500"));
}

#[test]
fn advance_seen_replaces_a_non_numeric_point_with_a_numeric_one() {
    let mut state = UnreadState {
        last_seen_id: Some("local_abc".into()),
        ..Default::default()
    };
    state.advance_seen("100");
    assert_eq!(state.last_seen_id.as_deref(), Some("100"));
}

#[test]
fn advance_seen_still_ignores_non_numeric_and_older_points() {
    let mut state = UnreadState {
        last_seen_id: Some("100".into()),
        ..Default::default()
    };
    state.advance_seen("local_abc");
    state.advance_seen("90");
    assert_eq!(state.last_seen_id.as_deref(), Some("100"));
}

#[test]
fn read_point_writes_go_through_the_store_writer() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut calls = 0;
    for rel in ["src/gui.rs", "src/gui/workspace.rs", "src/app_core/model/threads.rs"] {
        let src = std::fs::read_to_string(root.join(rel)).unwrap();
        let mut from = 0;
        while let Some(pos) = src[from..].find("set_thread_read(") {
            let at = from + pos;
            from = at + 1;
            calls += 1;
            let head = &src[at.saturating_sub(400)..at];
            assert!(
                !head.contains("std::thread::spawn"),
                "{rel}: set_thread_read still runs in a bare thread:\n{head}"
            );
        }
    }
    assert!(calls > 0, "no read point is written any more");
}
