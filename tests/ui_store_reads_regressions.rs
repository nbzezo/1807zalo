//! P4: the display refreshes of the GUI (scheduled, saved, due saved, label usage) read through
//! `store_reads::run` on the store writer, and their results apply only to the account turn that
//! asked for them.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::chat::SidebarMember;
use zalo_rust::labels::{LabelTarget, Labels};
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::store_reads::{applies, run, StoreRead, StoreReadKind};

fn store() -> MessageStore {
    let mut st = MessageStore::open(":memory:").unwrap();
    zalo_rust::scheduler::init_scheduler_schema(&st.conn).unwrap();
    st.conn
        .execute(
            "INSERT INTO scheduled_messages (thread_id, thread_name, is_group, text, deliver_at, created_at, status, error_msg)
             VALUES ('t1', 'A', 0, 'hẹn', 2000000000, 1, 'pending', ''), ('t2', 'B', 0, 'xong', 2000000000, 1, 'sent', '')",
            [],
        )
        .unwrap();
    st.save_message_item("m1", "t1", 1).unwrap();
    st.save_message_item("m2", "t1", 2).unwrap();
    st.set_saved_note_due("m2", "t1", "nhắc", 100).unwrap();
    st
}

fn stored(msg_id: &str, thread_id: &str, text: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: msg_id.into(),
        thread_id: thread_id.into(),
        sender_id: "7".into(),
        sender_name: "An".into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: false,
        raw_json: String::new(),
    }
}

#[test]
fn the_message_a_draft_answers_is_read_alone() {
    let mut st = store();
    for (id, thread, text, ts) in
        [("801", "t1", "trước", 5_000), ("802", "t1", "gốc", 5_000), ("803", "t1", "sau", 6_000), ("804", "t2", "khác", 5_000)]
    {
        st.upsert_message(&stored(id, thread, text, ts)).unwrap();
    }
    let read = |thread_id: &str, msg_id: &str| {
        let kind = StoreReadKind::ReplyMessage { thread_id: thread_id.into(), msg_id: msg_id.into() };
        let StoreRead::ReplyMessage { message, .. } = run(kind, &st, "1").unwrap() else { panic!() };
        message.map(|message| (message.id, message.sender, message.text))
    };
    assert_eq!(read("t1", "802"), Some(("802".into(), "An".into(), "gốc".into())));
    assert_eq!(read("t1", "804"), None, "of another conversation");
    assert_eq!(read("t1", "999"), None);
}

#[test]
fn a_new_chat_learns_when_its_messages_vanish() {
    let mut st = store();
    st.upsert_thread_vanish("7", 60, 5).unwrap();
    let vanish = |id: &str| {
        let person = SidebarMember { id: id.into(), name: "An".into(), ..Default::default() };
        let StoreRead::NewChat { person, vanish } = run(StoreReadKind::NewChat { person }, &st, "1").unwrap() else {
            panic!()
        };
        assert_eq!(person.id, id);
        vanish.map(|vanish| (vanish.duration_sec, vanish.started_at_sec))
    };
    assert_eq!((vanish("7"), vanish("8")), (Some((60, 5)), None));
}

#[test]
fn scheduled_lists_only_pending_rows() {
    let st = store();
    let StoreRead::Scheduled(rows) = run(StoreReadKind::Scheduled { announce_sent: false }, &st, "1").unwrap() else {
        panic!("wrong kind");
    };
    assert_eq!(rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["hẹn"]);
}

#[test]
fn saved_and_due_saved_read_the_saved_box() {
    let st = store();
    let StoreRead::Saved(all) = run(StoreReadKind::Saved, &st, "1").unwrap() else {
        panic!("wrong kind");
    };
    assert_eq!(all.len(), 2);
    let StoreRead::DueSaved(due) = run(StoreReadKind::DueSaved { now_sec: 150 }, &st, "1").unwrap() else {
        panic!("wrong kind");
    };
    assert_eq!(due.iter().map(|s| s.msg_id.as_str()).collect::<Vec<_>>(), ["m2"]);
    let StoreRead::DueSaved(none) = run(StoreReadKind::DueSaved { now_sec: 50 }, &st, "1").unwrap() else {
        panic!("wrong kind");
    };
    assert!(none.is_empty());
}

#[test]
fn label_usage_counts_links_of_the_account() {
    let st = store();
    let labels = Labels::new(&st.conn, "1").unwrap();
    let id = labels.create("Khách", [1, 2, 3]).unwrap();
    labels.set_link(LabelTarget::Thread, "t1", id, true).unwrap();
    labels.set_link(LabelTarget::Thread, "t2", id, true).unwrap();
    let StoreRead::LabelUsage(usage) = run(StoreReadKind::LabelUsage, &st, "1").unwrap() else {
        panic!("wrong kind");
    };
    assert_eq!(usage.get(&id), Some(&2));
    let StoreRead::LabelUsage(other) = run(StoreReadKind::LabelUsage, &st, "2").unwrap() else {
        panic!("wrong kind");
    };
    assert!(!other.contains_key(&id), "usage is per account");
}

#[test]
fn results_apply_only_to_the_turn_that_asked() {
    let origin = AccountStamp::new("1", 7);
    assert!(applies(&origin, "1", 7));
    assert!(!applies(&origin, "1", 8), "a new turn of the same account");
    assert!(!applies(&origin, "2", 7), "another account");
    assert!(!applies(&origin, "", 7), "signed out");
}

#[test]
fn the_display_refreshes_go_through_the_store_writer() {
    // Supplementary source check: the four refreshes no longer open SQLite on the UI thread.
    let gui = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui.rs")).unwrap().replace("\r\n", "\n");
    let labels = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui/shared_labels.rs")).unwrap().replace("\r\n", "\n");
    for (text, name) in [
        (&gui, "fn refresh_scheduled_items(&mut self)"),
        (&gui, "fn refresh_saved_items(&mut self)"),
        (&gui, "fn toast_due_saved(&mut self)"),
        (&labels, "fn refresh_label_usage(&mut self)"),
    ] {
        let start = text.find(name).unwrap_or_else(|| panic!("{name}"));
        let body = &text[start..start + text[start..].find("\n    }\n").unwrap()];
        assert!(!body.contains("MessageStore::open") && !body.contains("list_pending_scheduled("), "{body}");
        assert!(body.contains("request_store_read("), "{body}");
    }
}

#[test]
fn only_the_worker_refresh_announces_an_auto_send() {
    use zalo_rust::store_reads::announces_auto_send;
    let worker = StoreReadKind::Scheduled { announce_sent: true };
    let ui = StoreReadKind::Scheduled { announce_sent: false };
    assert!(announces_auto_send(&worker, 3, 2), "the worker sent one item");
    assert!(!announces_auto_send(&worker, 2, 2), "nothing left the list");
    assert!(!announces_auto_send(&worker, 2, 3), "an item was added");
    assert!(!announces_auto_send(&ui, 3, 2), "a cancel from the UI is not an auto send");
    assert!(!announces_auto_send(&StoreReadKind::Saved, 3, 2));
}

#[test]
fn the_worker_refresh_asks_for_the_announcement() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui.rs")).unwrap_or_default().replace("\r\n", "\n");
    let at = src.find("GuiEvent::ScheduledListUpdated { .. } => {").unwrap_or(0);
    assert!(at > 0, "handler not found");
    let body = &src[at..at + 400.min(src.len() - at)];
    assert!(body.contains("StoreReadKind::Scheduled { announce_sent: true }"), "{body}");
    assert!(!body.contains("scheduled_items.len()"), "the length is only known when the reply arrives");
}
