//! P10: precedence between the thread-list file (`threads.json`, here the RAM list) and the
//! SQLite `threads` / `messages` rows, as documented in `docs/khao-sat-2026-12-19/dot3/P10-kiem-ke.md`
//! section 4. These pin the current rules: SQLite wins for every field it stores.

use zalo_rust::chat::Thread;
use zalo_rust::store::{MessageStore, StoredMessage, StoredThread};

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn stored(id: &str, name: &str) -> StoredThread {
    StoredThread {
        thread_id: id.into(),
        name: name.into(),
        is_group: false,
        last_ts: 1_700_000_000_000,
        vanish_duration_sec: 0,
        vanish_started_at_sec: 0,
        last_read_msg_id: String::new(),
    }
}

fn listed(id: &str, name: &str) -> Thread {
    Thread { id: id.into(), name: name.into(), ..Default::default() }
}

fn message(thread: &str, id: &str, text: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: "5550001".into(),
        sender_name: "An".into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: false,
        raw_json: String::new(),
    }
}

#[test]
fn a_real_stored_name_replaces_a_placeholder_but_not_a_real_listed_name() {
    let mut s = store();
    s.upsert_thread(&stored("100", "Chị Hoa")).unwrap();
    s.upsert_thread(&stored("200", "Anh Ba")).unwrap();
    let mut list = vec![listed("100", "Người dùng 100"), listed("200", "Ba (đặt tên)")];
    s.hydrate_thread_summaries(&mut list).unwrap();
    assert_eq!(list[0].name, "Chị Hoa", "SQLite name replaces a placeholder");
    assert_eq!(list[1].name, "Ba (đặt tên)", "a real listed name stays");
}

#[test]
fn the_stored_read_point_only_moves_forward() {
    let mut s = store();
    s.upsert_thread(&stored("100", "A")).unwrap();
    s.set_thread_read("100", "500").unwrap();
    s.upsert_thread(&stored("200", "B")).unwrap();
    s.set_thread_read("200", "300").unwrap();
    let mut ahead = listed("100", "A");
    ahead.unread.last_seen_id = Some("400".into());
    let mut behind = listed("200", "B");
    behind.unread.last_seen_id = Some("900".into());
    let mut list = vec![ahead, behind];
    s.hydrate_thread_summaries(&mut list).unwrap();
    assert_eq!(list[0].unread.last_seen_id.as_deref(), Some("500"), "SQLite ahead wins");
    assert_eq!(list[1].unread.last_seen_id.as_deref(), Some("900"), "RAM ahead is kept");
}

#[test]
fn threads_only_in_sqlite_are_appended_after_the_listed_order() {
    let mut s = store();
    s.upsert_thread(&stored("100", "A")).unwrap();
    s.upsert_thread(&stored("300", "C")).unwrap();
    let mut list = vec![listed("200", "B"), listed("100", "A")];
    s.hydrate_thread_summaries(&mut list).unwrap();
    let ids: Vec<&str> = list.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["200", "100", "300"], "listed order first, SQLite-only rows after");
}

#[test]
fn a_newer_stored_message_replaces_the_listed_preview_and_an_older_one_does_not() {
    let mut s = store();
    s.upsert_thread(&stored("100", "A")).unwrap();
    s.upsert_message(&message("100", "9001", "tin mới trong DB", 2_000)).unwrap();
    s.upsert_thread(&stored("200", "B")).unwrap();
    s.upsert_message(&message("200", "9002", "tin cũ trong DB", 1_000)).unwrap();
    let mut stale = listed("100", "A");
    stale.preview = "bản xem trước cũ".into();
    stale.presentation.last_message_ts = 1_500;
    let mut fresh = listed("200", "B");
    fresh.preview = "bản xem trước mới".into();
    fresh.presentation.last_message_ts = 1_500;
    let mut list = vec![stale, fresh];
    s.hydrate_thread_summaries(&mut list).unwrap();
    assert_eq!(list[0].preview, "tin mới trong DB");
    assert_eq!(list[0].presentation.last_message_id, "9001");
    assert_eq!(list[1].preview, "bản xem trước mới");
}

#[test]
fn an_enabled_vanish_in_ram_wins_and_otherwise_sqlite_supplies_it() {
    let mut s = store();
    let mut row = stored("100", "A");
    row.vanish_duration_sec = 86_400;
    row.vanish_started_at_sec = 10;
    s.upsert_thread_with_vanish_intent(&row, true).unwrap();
    let mut row = stored("200", "B");
    row.vanish_duration_sec = 3_600;
    row.vanish_started_at_sec = 20;
    s.upsert_thread_with_vanish_intent(&row, true).unwrap();
    let mut on = listed("100", "A");
    on.vanish = Some(zalo_rust::chat::VanishSetting { duration_sec: 60, started_at_sec: 30 });
    let mut list = vec![on, listed("200", "B")];
    s.hydrate_thread_summaries(&mut list).unwrap();
    assert_eq!(list[0].vanish.as_ref().map(|v| v.duration_sec), Some(60));
    assert_eq!(list[1].vanish.as_ref().map(|v| v.duration_sec), Some(3_600));
}

#[test]
fn the_startup_snapshot_never_overwrites_an_existing_threads_row() {
    let mut s = store();
    s.upsert_thread(&stored("100", "Tên trong DB")).unwrap();
    s.set_thread_read("100", "700").unwrap();
    let json = r#"[{"id":"100","name":"Tên trong JSON","preview":"","time":"","avatar":null,
        "is_group":false,"messages":[],"unread":{"last_seen_id":"100"}},
        {"id":"200","name":"Chỉ có trong JSON","preview":"","time":"","avatar":null,
        "is_group":false,"messages":[]}]"#;
    let summaries = s.ingest_startup_snapshot(json.as_bytes()).unwrap();
    assert_eq!(summaries.len(), 2);
    let mut list = summaries;
    s.hydrate_thread_summaries(&mut list).unwrap();
    assert_eq!(list[0].unread.last_seen_id.as_deref(), Some("700"), "read point from SQLite");
    let mut probe = vec![listed("100", "Người dùng 100"), listed("200", "Người dùng 200")];
    s.hydrate_thread_summaries(&mut probe).unwrap();
    assert_eq!(probe[0].name, "Tên trong DB", "the JSON name did not replace the stored row");
    assert_eq!(probe[1].name, "Chỉ có trong JSON", "a JSON-only thread gets a row");
}
