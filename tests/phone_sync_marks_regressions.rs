//! Phone sync asks from the last complete sync, not from the newest stored message.

use std::collections::HashMap;

use zalo_rust::chat::{Sync2QuerySpec, SYNC2_MAX_TS_RANGE_END};
use zalo_rust::phone_sync_marks::{completed_mark, marks_for_chunk, nothing_newer_on_phone, sync_from_ts};
use zalo_rust::store::{MessageStore, StoredMessage};

const DAY: i64 = 86_400_000;
const T0: i64 = 1_733_000_000_000;

fn add(store: &mut MessageStore, thread: &str, id: &str, ts: i64) {
    store
        .upsert_message(&StoredMessage {
            msg_id: id.into(),
            thread_id: thread.into(),
            text: format!("tin {id}"),
            ts,
            sender_id: "200002".into(),
            sender_name: "Bạn".into(),
            msg_type: "webchat".into(),
            is_outgoing: false,
            raw_json: "{}".into(),
        })
        .unwrap();
}

fn from_ts(store: &MessageStore, thread: &str) -> i64 {
    let newest = store.thread_ts_bounds().unwrap().get(thread).map(|b| b.1);
    sync_from_ts(newest, store.phone_sync_marks().unwrap().get(thread).copied())
}

#[test]
fn message_received_after_reopening_does_not_hide_the_gap() {
    let mut store = MessageStore::open(":memory:").unwrap();
    add(&mut store, "200002", "1001", T0);
    store.advance_phone_sync_marks(&[("200002".into(), Some(T0))]).unwrap();
    // Closed for nine days; the newest message arrives first when the app opens again.
    add(&mut store, "200002", "1009", T0 + 9 * DAY);
    assert_eq!(from_ts(&store, "200002"), T0 + 1);

    store.advance_phone_sync_marks(&[("200002".into(), Some(T0 + 9 * DAY))]).unwrap();
    assert_eq!(from_ts(&store, "200002"), T0 + 9 * DAY + 1);
}

#[test]
fn never_synced_conversation_is_asked_from_the_start() {
    let mut store = MessageStore::open(":memory:").unwrap();
    add(&mut store, "200002", "1001", T0);
    assert_eq!(from_ts(&store, "200002"), 0);
    assert_eq!(from_ts(&store, "unknown"), 0);
}

#[test]
fn marks_only_move_forward_and_fall_back_to_stored_messages() {
    let mut store = MessageStore::open(":memory:").unwrap();
    add(&mut store, "a", "1001", T0 + DAY);
    store
        .advance_phone_sync_marks(&[("a".into(), None), ("empty".into(), None)])
        .unwrap();
    store.advance_phone_sync_marks(&[("a".into(), Some(T0))]).unwrap();
    assert_eq!(store.phone_sync_marks().unwrap(), HashMap::from([("a".to_string(), T0 + DAY)]));
}

#[test]
fn mark_is_capped_at_the_newest_stored_message() {
    assert_eq!(sync_from_ts(Some(T0), Some(T0 + DAY)), T0 + 1);
    assert_eq!(sync_from_ts(None, Some(T0)), 0);
}

#[test]
fn skips_only_when_the_phone_has_nothing_after_the_mark() {
    assert!(nothing_newer_on_phone(T0 + 1, T0));
    assert!(!nothing_newer_on_phone(T0 + 1, T0 + 1));
    assert!(!nothing_newer_on_phone(0, T0));
    assert!(!nothing_newer_on_phone(T0 + 1, 0));
}

#[test]
fn completed_chunk_marks_only_its_own_partitions() {
    // The phone lags behind the PC: only what the phone had is proven.
    let a = completed_mark("a", Some(T0 + DAY), T0);
    assert_eq!(a, ("a".to_string(), Some(T0)));
    let b = completed_mark("b", Some(T0), SYNC2_MAX_TS_RANGE_END);
    assert_eq!(b, ("b".to_string(), Some(T0)));
    assert_eq!(completed_mark("c", None, SYNC2_MAX_TS_RANGE_END).1, None);

    let marks = HashMap::from([("oneone/a".to_string(), a.clone()), ("oneone/b".to_string(), b)]);
    let chunk = [Sync2QuerySpec { partition: "oneone/a".into(), from: 1, to: 2, limit: 3 }];
    assert_eq!(marks_for_chunk(&chunk, &marks), vec![a]);
}

#[test]
fn existing_database_is_seeded_once_with_its_newest_messages() {
    let dir = std::env::temp_dir().join(format!("phone_sync_marks_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.db");
    let path = path.to_str().unwrap();
    {
        let mut store = MessageStore::open(path).unwrap();
        add(&mut store, "a", "1001", T0);
    }
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch("DROP TABLE phone_sync_marks")
        .unwrap();
    {
        let mut store = MessageStore::open(path).unwrap();
        assert_eq!(from_ts(&store, "a"), T0 + 1);
        add(&mut store, "a", "1002", T0 + DAY);
    }
    let reopened = MessageStore::open(path).unwrap();
    assert_eq!(from_ts(&reopened, "a"), T0 + 1);
    drop(reopened);
    let _ = std::fs::remove_dir_all(&dir);
}
