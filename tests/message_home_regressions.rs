//! A message that an older build stored under another group goes to its own once the server sends
//! it again with the id of that group, in storage and in the loaded list.

use std::collections::HashSet;
use std::sync::Once;

use rusqlite::params;
use serde_json::json;
use zalo_rust::app_core::model::delivery::{Delivery, Merged, Reader};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::message_model::{MessageKind, WireMessageRef};
use zalo_rust::store::{persist_received_messages, persist_threads, MessageStore, StoredMessage};

const UIN: &str = "1000000000001";
const WRONG: &str = "5550001";
const HOME: &str = "5550002";
const ID: &str = "7000000000005";
const TS: i64 = 1_760_000_005_000;
const LIVE: Delivery =
    Delivery { startup: false, live: true, history: false, user_initiated: false, window_edge: None };
const HISTORY: Delivery =
    Delivery { startup: false, live: false, history: true, user_initiated: false, window_edge: None };

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage { id: id.into(), sender: "An".into(), text: text.into(), ts, ..ChatMessage::default() }
}

fn group(id: &str, messages: Vec<ChatMessage>) -> Thread {
    Thread { id: id.into(), name: format!("Nhóm {id}"), is_group: true, messages, ..Thread::default() }
}

/// The message as the server sends it, with the group it names under `key`.
fn sent_again(key: &str, named: &str) -> ChatMessage {
    let mut sent = message(ID, "họp lúc 9 giờ", TS);
    sent.wire_ref = WireMessageRef::from_raw(&json!({ "msgId": ID, key: named }));
    sent
}

/// Storage as the bug left it: the message is in `WRONG`, starred and edited.
fn wrong_store() -> MessageStore {
    let mut store = MessageStore::open(":memory:").unwrap();
    let mut held = message(ID, "họp lúc 9 giờ", TS);
    held.is_starred = true;
    held.edited = true;
    held.reactions = vec!["❤️".into()];
    let wrong = group(WRONG, vec![message("7000000000001", "chào nhóm", TS - 4_000), held]);
    persist_threads(&mut store, &[wrong, group(HOME, vec![message("7000000000002", "xin chào", TS - 3_000)])]).unwrap();
    assert!(store.take_rehomed().is_empty());
    store
}

fn owner(store: &MessageStore, id: &str) -> Option<String> {
    store.conn.query_row("SELECT thread_id FROM messages WHERE msg_id = ?1", [id], |r| r.get(0)).ok()
}

fn ids(messages: &[ChatMessage]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn a_stored_message_goes_to_the_group_the_server_names() {
    for (key, named) in [("grid", HOME), ("groupId", HOME), ("idTo", HOME), ("toId", "g5550002")] {
        let mut store = wrong_store();
        for table in ["saved_items", "message_reminders"] {
            let sql = format!("INSERT INTO {table} (msg_id, thread_id, due_at) VALUES (?1, ?2, 0)");
            store.conn.execute(&sql, params![ID, WRONG]).unwrap();
        }
        store
            .conn
            .execute("INSERT INTO message_edits (msg_id, thread_id, old_text) VALUES (?1, ?2, 'cũ')", [ID, WRONG])
            .unwrap();
        persist_received_messages(&mut store, &[group(HOME, vec![sent_again(key, named)])]).unwrap();

        assert_eq!(owner(&store, ID).as_deref(), Some(HOME), "{key}");
        for table in ["saved_items", "message_reminders", "message_edits"] {
            let sql = format!("SELECT thread_id FROM {table} WHERE msg_id = ?1");
            let kept: String = store.conn.query_row(&sql, [ID], |r| r.get(0)).unwrap();
            assert_eq!(kept, HOME, "{table}");
        }
        let last = |id: &str| -> i64 {
            store.conn.query_row("SELECT last_ts FROM threads WHERE thread_id = ?1", [id], |r| r.get(0)).unwrap()
        };
        assert_eq!((last(WRONG), last(HOME)), (TS - 4_000, TS));

        let moved = store.take_rehomed();
        assert_eq!(moved.len(), 1);
        let (home, left) = (&moved[0].home, &moved[0].left);
        assert_eq!((home.id.as_str(), ids(&home.messages)), (HOME, vec![ID]));
        let kept = &home.messages[0];
        assert!(kept.is_starred && kept.edited);
        assert_eq!(kept.reactions, ["❤️"]);
        assert_eq!((left.id.as_str(), left.preview.as_str()), (WRONG, "chào nhóm"));
        assert!(store.take_rehomed().is_empty(), "told once");

        persist_threads(&mut store, &[group(HOME, vec![sent_again(key, named)])]).unwrap();
        assert!(store.take_rehomed().is_empty(), "it is there already");
        assert_eq!(store.messages_for(HOME, 50).unwrap().len(), 2);
        assert_eq!(store.messages_for(WRONG, 50).unwrap().len(), 1);
    }
}

#[test]
fn a_stored_message_stays_without_proof() {
    let no_group = message(ID, "họp lúc 9 giờ", TS);
    let mut other_time = sent_again("grid", HOME);
    other_time.ts += 1_000;
    let mut other_side = sent_again("grid", HOME);
    other_side.is_outgoing = true;
    let other_group = sent_again("grid", "5550003");
    // The group a message names comes before whom it is addressed to.
    let mut contradicted = sent_again("idTo", HOME);
    contradicted.wire_ref = WireMessageRef::from_raw(&json!({ "msgId": ID, "idTo": HOME, "grid": WRONG }));
    let no_group_named = sent_again("grid", "0");
    for sent in [no_group, other_time, other_side, other_group, contradicted, no_group_named] {
        let mut store = wrong_store();
        persist_received_messages(&mut store, &[group(HOME, vec![sent])]).unwrap();
        assert_eq!(owner(&store, ID).as_deref(), Some(WRONG));
        assert!(store.take_rehomed().is_empty());
    }
    let mut store = wrong_store();
    let person = Thread { is_group: false, ..group(HOME, vec![sent_again("idTo", HOME)]) };
    persist_received_messages(&mut store, &[person]).unwrap();
    assert_eq!(owner(&store, ID).as_deref(), Some(WRONG), "a person is no group");
}

#[test]
fn a_message_of_a_person_or_a_backup_is_never_taken() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let person = Thread { is_group: false, ..group("6660001", vec![message(ID, "họp lúc 9 giờ", TS)]) };
    persist_threads(&mut store, &[person]).unwrap();
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    assert_eq!(owner(&store, ID).as_deref(), Some("6660001"));

    let mut store = wrong_store();
    let raw = json!({ "backup_wire": { "msgId": ID } }).to_string();
    store.conn.execute("UPDATE messages SET raw_json = ?1 WHERE msg_id = ?2", [raw.as_str(), ID]).unwrap();
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    assert_eq!(owner(&store, ID).as_deref(), Some(WRONG));
}

#[test]
fn a_history_cleared_in_its_group_does_not_get_the_message_back() {
    let mut store = wrong_store();
    let last = StoredMessage {
        msg_id: "7000000000009".into(),
        thread_id: HOME.into(),
        text: "sau đó".into(),
        ts: TS + 1_000,
        ..StoredMessage::from(&message("", "", 0))
    };
    store.upsert_message(&last).unwrap();
    store.delete_thread_marked(HOME, true, false, &Default::default()).unwrap();
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    assert_eq!(owner(&store, ID).as_deref(), Some(WRONG));
    assert!(store.messages_for(HOME, 50).unwrap().is_empty());
}

#[test]
fn a_recall_finds_the_message_in_the_other_group() {
    let mut store = wrong_store();
    let mut recall = sent_again("grid", HOME);
    recall.text = "[Tin nhắn đã thu hồi]".into();
    recall.kind = MessageKind::Recall;
    recall.ts += 60_000;
    persist_received_messages(&mut store, &[group(HOME, vec![recall])]).unwrap();
    let stored = store.messages_for(HOME, 50).unwrap();
    let recalled = stored.iter().find(|m| m.msg_id == ID).unwrap();
    assert!(recalled.text.contains("thu hồi"), "{}", recalled.text);
    assert_eq!(recalled.ts, TS);
}

/// Reading a conversation must not hide the message that proves where it belongs.
#[test]
fn a_read_from_storage_keeps_the_proof() {
    let store = wrong_store();
    let mut page = group(HOME, vec![sent_again("grid", HOME)]);
    store.hydrate_single_thread(&mut page, 20).unwrap();
    assert_eq!(ids(&page.messages), ["7000000000002", ID]);
    let mut page = group(HOME, vec![message(ID, "họp lúc 9 giờ", TS)]);
    store.hydrate_single_thread(&mut page, 20).unwrap();
    assert_eq!(ids(&page.messages), ["7000000000002"]);
}

struct List {
    data: ThreadDataState,
    settings: AppSettings,
}

impl List {
    /// `WRONG` holds the message and is unread; `HOME` has an older one. Nothing is open to read.
    fn new() -> Self {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| std::env::set_current_dir(tempfile::tempdir().unwrap().keep()).unwrap());
        let mut held = message(ID, "họp lúc 9 giờ", TS);
        held.is_starred = true;
        held.edited = true;
        let mut wrong = group(WRONG, vec![message("7000000000001", "chào nhóm", TS - 4_000), held]);
        wrong.unread.last_seen_id = Some("7000000000001".into());
        wrong.preview = "họp lúc 9 giờ".into();
        wrong.refresh_sidebar_presentation();
        let mut home = group(HOME, vec![message("7000000000002", "xin chào", TS - 3_000)]);
        home.unread.last_seen_id = Some("7000000000002".into());
        home.refresh_sidebar_presentation();
        let mut data = ThreadDataState { threads: vec![wrong, home], ..Default::default() };
        data.unread_counts.insert(WRONG.into(), 1);
        data.notified_msg_ids.insert(ID.into());
        Self { data, settings: AppSettings::default() }
    }

    fn merge(&mut self, how: Delivery, updates: Vec<Thread>) -> Merged {
        let reader = Reader {
            uin: UIN,
            settings: &self.settings,
            unlocked_hidden: &HashSet::new(),
            reading: false,
            parked: false,
            masked: false,
        };
        self.data.merge_batch(updates, how, &reader, &mut (String::new(), 0), &mut |_, _| false)
    }

    fn thread(&self, id: &str) -> &Thread {
        self.data.threads.iter().find(|t| t.id == id).unwrap()
    }

    fn unread(&self, id: &str) -> usize {
        self.data.unread_counts.get(id).copied().unwrap_or(0)
    }
}

#[test]
fn a_loaded_message_goes_to_the_group_the_server_names() {
    for how in [LIVE, HISTORY] {
        let mut list = List::new();
        let merged = list.merge(how, vec![group(HOME, vec![sent_again("grid", HOME)])]);
        assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001"]);
        assert_eq!(ids(&list.thread(HOME).messages), ["7000000000002", ID]);
        let kept = &list.thread(HOME).messages[1];
        assert!(kept.is_starred && kept.edited);
        assert_eq!(list.thread(WRONG).preview, "chào nhóm");
        assert_eq!(list.thread(WRONG).presentation.last_message_id, "7000000000001");
        assert_eq!(list.thread(HOME).preview, "họp lúc 9 giờ");
        assert_eq!((list.unread(WRONG), list.unread(HOME)), (0, 1));
        assert!(merged.unread_changed);
        assert!(!merged.alert && merged.banners.is_empty(), "it was announced when it came first");
        assert!(merged.script_messages.is_empty());
        assert!(merged.touched.contains(WRONG) && merged.touched.contains(HOME));
    }
}

#[test]
fn a_page_read_before_does_not_bring_it_back() {
    let mut list = List::new();
    list.merge(LIVE, vec![group(HOME, vec![sent_again("grid", HOME)])]);
    list.merge(HISTORY, vec![group(WRONG, vec![message(ID, "họp lúc 9 giờ", TS)])]);
    assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001"]);
    assert_eq!(ids(&list.thread(HOME).messages), ["7000000000002", ID]);
}

/// The same batch holds the stored copy of the wrong group and the proof.
#[test]
fn a_batch_with_both_copies_keeps_one() {
    for wrong_first in [true, false] {
        let mut list = List::new();
        list.data.threads.iter_mut().for_each(|t| t.messages.clear());
        let mut held = message(ID, "họp lúc 9 giờ", TS);
        held.is_starred = true;
        let mut batch = vec![group(WRONG, vec![held]), group(HOME, vec![sent_again("grid", HOME)])];
        if !wrong_first {
            batch.reverse();
        }
        list.merge(HISTORY, batch);
        assert!(list.thread(WRONG).messages.is_empty());
        assert_eq!(ids(&list.thread(HOME).messages), [ID]);
        assert!(list.thread(HOME).messages[0].is_starred);
    }
}

#[test]
fn a_loaded_message_stays_without_proof() {
    let mut other_time = sent_again("grid", HOME);
    other_time.ts += 1_000;
    for sent in [message(ID, "họp lúc 9 giờ", TS), other_time, sent_again("grid", "5550003")] {
        let mut list = List::new();
        list.merge(LIVE, vec![group(HOME, vec![sent])]);
        assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001", ID]);
        assert_eq!(list.unread(WRONG), 1);
    }
    // The held copy came with its own group: the other one must be the error.
    let mut list = List::new();
    list.data.threads[0].messages[1].wire_ref = sent_again("grid", WRONG).wire_ref;
    list.merge(LIVE, vec![group(HOME, vec![sent_again("grid", HOME)])]);
    assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001", ID]);
}

/// The batch ends with both groups named for one message. The loaded copy with its own group stays.
#[test]
fn storage_does_not_take_a_loaded_message_that_names_its_group() {
    let mut store = wrong_store();
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    let mut list = List::new();
    list.data.threads[0].messages[1].wire_ref = sent_again("grid", WRONG).wire_ref;
    list.data.take_rehomed(store.take_rehomed());
    assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001", ID]);
    assert_eq!(list.unread(WRONG), 1);
}

/// Neither loaded nor in the preview, but it counted as unread.
#[test]
fn a_message_that_only_storage_held_is_no_longer_unread_there() {
    let mut store = wrong_store();
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    let mut list = List::new();
    let wrong = &mut list.data.threads[0];
    wrong.messages.clear();
    wrong.preview = "tin sau".into();
    wrong.presentation.last_message_id = "7000000000008".into();
    wrong.presentation.last_message_ts = TS + 9_000;
    list.data.unread_counts.insert(WRONG.into(), 2);
    let moved = store.take_rehomed();
    list.data.take_rehomed(moved.clone());
    assert_eq!((list.unread(WRONG), list.thread(WRONG).preview.as_str()), (1, "tin sau"));
    list.data.take_rehomed(moved);
    assert_eq!(list.unread(WRONG), 1, "counted out once");
}

/// Only the preview shows the message: storage says what the newest one is now.
#[test]
fn a_message_only_in_the_preview_leaves_it() {
    let mut store = wrong_store();
    let mut list = List::new();
    list.data.threads.iter_mut().for_each(|t| t.messages.clear());
    list.merge(LIVE, vec![group(HOME, vec![sent_again("grid", HOME)])]);
    assert_eq!(list.thread(WRONG).preview, "");
    assert_eq!((list.unread(WRONG), list.unread(HOME)), (0, 1));

    persist_threads(&mut store, &list.data.threads).unwrap();
    let changed = list.data.take_rehomed(store.take_rehomed());
    assert_eq!(changed, HashSet::from([WRONG.to_owned(), HOME.to_owned()]));
    assert_eq!(list.thread(WRONG).preview, "chào nhóm");
    assert_eq!(list.thread(WRONG).presentation.last_message_id, "7000000000001");
    assert!(list.thread(WRONG).messages.is_empty());
    let kept = &list.thread(HOME).messages[0];
    assert!(kept.is_starred && kept.edited, "from storage");
    assert_eq!(kept.reactions, ["❤️"]);
    persist_threads(&mut store, &list.data.threads).unwrap();
    assert!(store.messages_for(HOME, 1).unwrap()[0].raw_json.contains("is_starred"));
}

/// A longer conversation in memory is not shortened by what storage says about the old group.
#[test]
fn news_of_the_old_group_keep_its_preview() {
    let mut store = wrong_store();
    let mut list = List::new();
    list.data.threads[0].messages.push(message("7000000000008", "tin sau", TS + 9_000));
    list.merge(LIVE, vec![group(WRONG, Vec::new())]);
    persist_received_messages(&mut store, &[group(HOME, vec![sent_again("grid", HOME)])]).unwrap();
    list.data.take_rehomed(store.take_rehomed());
    assert_eq!(ids(&list.thread(WRONG).messages), ["7000000000001", "7000000000008"]);
    assert_eq!(list.thread(WRONG).preview, "tin sau");
    assert_eq!(list.unread(WRONG), 0);
}
