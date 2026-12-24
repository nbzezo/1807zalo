//! Edit history, saved items and reminders stay with their message when its id changes: a local
//! send that gets its server id, and an edit (recall + resend) that replaces the message.

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::store::{persist_threads, MessageStore, StoredMessage};

const T: &str = "555";
const TS: i64 = 1_760_000_000_000;

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn stored(id: &str, text: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: T.into(),
        sender_id: "111".into(),
        sender_name: "Tôi".into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: true,
        raw_json: String::new(),
    }
}

fn link_everything(st: &mut MessageStore, id: &str) {
    st.save_message_edit(id, T, "bản đầu", 1).unwrap();
    st.save_message_item(id, T, 1).unwrap();
    st.set_saved_note_due(id, T, "ghi chú", 99).unwrap();
    st.add_reminder(T, id, 99, "nhắc", 1).unwrap();
}

fn ids(st: &MessageStore, table: &str) -> Vec<String> {
    let mut q = st.conn.prepare(&format!("SELECT msg_id FROM {table} ORDER BY msg_id")).unwrap();
    let rows = q.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn assert_all_follow(st: &MessageStore, id: &str) {
    for table in ["message_edits", "saved_items", "message_reminders"] {
        let got = ids(st, table);
        assert!(!got.is_empty() && got.iter().all(|g| g == id), "{table}: {got:?}");
    }
    let saved = st.list_saved_items();
    assert_eq!((saved.len(), saved[0].note.as_str(), saved[0].due_at), (1, "ghi chú", 99));
    assert!(!saved[0].original_deleted, "the saved item still finds its message");
}

#[test]
fn links_follow_a_sent_message_to_its_server_id() {
    let mut st = store();
    st.upsert_message(&stored("out_1760000000000", "xin chào", TS)).unwrap();
    link_everything(&mut st, "out_1760000000000");
    st.upsert_message(&stored("7123456789012", "xin chào", TS + 500)).unwrap();
    assert_eq!(ids(&st, "messages"), ["7123456789012"]);
    assert_all_follow(&st, "7123456789012");
}

fn thread_with(id: &str, text: &str, edited: bool) -> Vec<Thread> {
    let m = ChatMessage {
        id: id.into(),
        client_message_id: "1760000000000".into(),
        text: text.into(),
        ts: TS,
        is_outgoing: true,
        edited,
        ..Default::default()
    };
    vec![Thread { id: T.into(), name: "An".into(), messages: vec![m], ..Default::default() }]
}

fn old_texts(st: &MessageStore, id: &str) -> Vec<String> {
    st.list_message_edits(id).into_iter().map(|e| e.old_text).collect()
}

/// The bubble takes the new id, so the history has to be found under it. The thread is written by
/// another queue: it may land before or after the edit is recorded.
#[test]
fn an_edited_message_keeps_its_history_whichever_write_lands_first() {
    for thread_first in [true, false] {
        let mut st = store();
        persist_threads(&mut st, &thread_with("7000000000001", "một", false)).unwrap();
        link_everything(&mut st, "7000000000001");
        for (old, new, from, to, at) in [
            ("7000000000001", "7000000000002", "một", "hai", 10),
            ("7000000000002", "7000000000003", "hai", "ba", 20),
        ] {
            if thread_first {
                persist_threads(&mut st, &thread_with(new, to, true)).unwrap();
            }
            st.replace_edited_message(old, new, T, from, at).unwrap();
            persist_threads(&mut st, &thread_with(new, to, true)).unwrap();
        }
        assert_eq!(old_texts(&st, "7000000000003"), ["bản đầu", "một", "hai"], "thread first: {thread_first}");
        assert_all_follow(&st, "7000000000003");
        assert_eq!(ids(&st, "messages"), ["7000000000003"], "one row, thread first: {thread_first}");
        let text: String = st.conn.query_row("SELECT text FROM messages", [], |r| r.get(0)).unwrap();
        assert_eq!(text, "ba");
    }
}

#[test]
fn links_move_even_when_the_row_cannot_take_the_new_id() {
    // The new id is already stored.
    let mut st = store();
    st.upsert_message(&stored("7000000000001", "một", TS)).unwrap();
    st.upsert_message(&stored("7000000000002", "hai", TS + 60_000)).unwrap();
    link_everything(&mut st, "7000000000001");
    st.replace_edited_message("7000000000001", "7000000000002", T, "một", 10).unwrap();
    assert_all_follow(&st, "7000000000002");
    assert_eq!(ids(&st, "messages").len(), 2, "no message row is removed");
}

#[test]
fn a_message_with_backup_rows_moves_with_them() {
    for thread_first in [true, false] {
        let mut st = store();
        persist_threads(&mut st, &thread_with("7000000000001", "một", false)).unwrap();
        st.conn
            .execute_batch(
                "INSERT INTO backup_media (msg_id, data, extension) VALUES ('7000000000001', x'00', 'jpg');
                 INSERT INTO backup_unknown_records (msg_id, payload) VALUES ('7000000000001', 'x');",
            )
            .unwrap();
        link_everything(&mut st, "7000000000001");
        if thread_first {
            persist_threads(&mut st, &thread_with("7000000000002", "hai", true)).unwrap();
        }
        st.replace_edited_message("7000000000001", "7000000000002", T, "một", 10).unwrap();
        persist_threads(&mut st, &thread_with("7000000000002", "hai", true)).unwrap();
        for table in ["messages", "backup_media", "backup_unknown_records"] {
            assert_eq!(ids(&st, table), ["7000000000002"], "{table}, thread first: {thread_first}");
        }
        assert_all_follow(&st, "7000000000002");
        assert_eq!(old_texts(&st, "7000000000002"), ["bản đầu", "một"]);
    }
}

/// The user deletes the edited bubble while the edit is still queued: storage knows the row only
/// by its old id, so the delete finds nothing and the edit must finish it.
#[test]
fn an_edit_recorded_after_the_new_message_was_deleted_does_not_bring_it_back() {
    let mut st = store();
    persist_threads(&mut st, &thread_with("7000000000001", "một", false)).unwrap();
    st.save_message_edit("7000000000001", T, "bản đầu", 1).unwrap();
    persist_threads(&mut st, &thread_with("7000000000002", "hai", true)).unwrap();
    st.conn
        .execute("INSERT INTO deleted_messages (msg_id, thread_id) VALUES ('7000000000002', ?1)", [T])
        .unwrap();
    st.replace_edited_message("7000000000001", "7000000000002", T, "một", 10).unwrap();
    assert!(ids(&st, "messages").is_empty(), "the deleted message is gone");
    assert!(ids(&st, "message_edits").is_empty(), "and so is its history");
}

#[test]
fn an_edit_without_an_id_change_is_still_recorded() {
    let mut st = store();
    st.replace_edited_message("7000000000001", "7000000000001", T, "một", 10).unwrap();
    st.replace_edited_message("7000000000001", "", T, "hai", 20).unwrap();
    st.replace_edited_message("", "", T, "ba", 30).unwrap();
    assert_eq!(old_texts(&st, "7000000000001"), ["một", "hai"]);
}

#[test]
fn a_v16_database_gets_the_trigger_and_keeps_its_rows() {
    let mut st = store();
    st.upsert_message(&stored("out_1760000000000", "xin chào", TS)).unwrap();
    link_everything(&mut st, "out_1760000000000");
    st.conn.execute_batch("DROP TRIGGER message_links_follow_id; PRAGMA user_version = 16;").unwrap();
    let report = st.migrate().unwrap();
    assert_eq!((report.from, report.to, report.backup), (16, zalo_rust::store_migration::SCHEMA_VERSION, None));
    st.upsert_message(&stored("7123456789012", "xin chào", TS + 500)).unwrap();
    assert_all_follow(&st, "7123456789012");
}

#[test]
fn the_gui_records_an_edit_under_the_new_id() {
    let gui = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui.rs")).unwrap();
    assert!(gui.contains("st.replace_edited_message(&old_msg_id, &new_msg_id,"));
}
