//! Deleting a message can bring a marker with the time of the deletion and no content. It must not
//! become the newest message, which moved the conversation to the top as "Chưa có tin nhắn".

use serde_json::{json, Value};
use zalo_rust::chat::{merge_previews_for_account, ChatMessage, Thread};
use zalo_rust::store::{persist_threads, MessageStore, StoredMessage};

const OWN: &str = "1000000000001";
const PEER: &str = "2000000000002";
const SENT: i64 = 1_700_000_000_000;
const DELETED: i64 = SENT + 3_600_000;

fn conversation() -> Thread {
    let kept = ChatMessage { id: "100".into(), text: "còn lại".into(), ts: SENT, ..Default::default() };
    Thread { id: PEER.into(), name: "Trang".into(), preview: "còn lại".into(), messages: vec![kept], ..Default::default() }
}

fn frame(msg_type: &str, content: Value) -> Value {
    let marker = json!({
        "msgId": "200", "cliMsgId": "201", "uidFrom": "0", "idTo": PEER,
        "msgType": msg_type, "ts": DELETED.to_string(), "content": content,
    });
    json!({ "data": { "msgs": [marker] } })
}

fn ids(thread: &Thread) -> Vec<&str> {
    thread.messages.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn a_marker_without_content_is_not_a_message() {
    for content in [json!([{ "globalDelMsgId": "150", "destId": PEER }]), json!("")] {
        let mut threads = vec![conversation()];
        merge_previews_for_account(&mut threads, &frame("chat.delete", content.clone()), Some(OWN));
        assert_eq!((ids(&threads[0]), threads[0].preview.as_str()), (vec!["100"], "còn lại"));

        let mut none = Vec::new();
        merge_previews_for_account(&mut none, &frame("chat.delete", content), Some(OWN));
        assert!(none.is_empty(), "a marker opens no conversation");
    }
}

#[test]
fn a_message_with_content_still_arrives() {
    let mut threads = vec![conversation()];
    merge_previews_for_account(&mut threads, &frame("webchat", json!("mới")), Some(OWN));
    assert_eq!((ids(&threads[0]), threads[0].preview.as_str()), (vec!["100", "200"], "mới"));
}

#[test]
fn markers_are_not_stored_and_stored_ones_are_passed_over() {
    let mut store = MessageStore::open(":memory:").unwrap();
    let marker = ChatMessage { id: "200".into(), ts: DELETED, is_outgoing: true, ..Default::default() };
    let mut with_marker = conversation();
    with_marker.messages.push(marker.clone());
    assert_eq!(persist_threads(&mut store, &[with_marker]).unwrap(), 1);

    // As an older version left it.
    let mut old = StoredMessage::from(&marker);
    old.thread_id = PEER.into();
    assert!(store.upsert_message(&old).unwrap());

    let blank = || Thread { id: PEER.into(), name: "Trang".into(), ..Default::default() };
    let mut listed = vec![blank()];
    store.hydrate_thread_summaries(&mut listed).unwrap();
    assert_eq!((listed[0].preview.as_str(), listed[0].presentation.last_message_ts), ("còn lại", SENT));

    let mut opened = vec![blank()];
    store.hydrate_threads(&mut opened, 50).unwrap();
    assert_eq!((ids(&opened[0]), opened[0].preview.as_str()), (vec!["100"], "còn lại"));
}

#[test]
fn a_late_recall_changes_the_stored_message_and_not_its_time() {
    let mut store = MessageStore::open(":memory:").unwrap();
    persist_threads(&mut store, &[conversation()]).unwrap();
    let mut updates = Vec::new();
    for target in ["100", "999"] {
        let frame = frame("chat.undo", json!({ "globalMsgId": target, "cliMsgId": format!("7{target}") }));
        let mut threads = vec![Thread { id: PEER.into(), name: "Trang".into(), ..Default::default() }];
        merge_previews_for_account(&mut threads, &frame, Some(OWN));
        updates.append(&mut threads);
    }
    let late = zalo_rust::late_recall::take(&mut updates, |_| Some(&[]));
    assert!(updates.is_empty() && late.len() == 2);
    assert!(store.recall_stored(&late[0]).unwrap());
    assert!(!store.recall_stored(&late[1]).unwrap(), "nothing is stored for an unknown message");

    let mut opened = vec![Thread { id: PEER.into(), name: "Trang".into(), ..Default::default() }];
    store.hydrate_threads(&mut opened, 50).unwrap();
    let kept = &opened[0].messages;
    assert_eq!((kept.len(), kept[0].text.as_str(), kept[0].ts), (1, "[Đã thu hồi] còn lại", SENT));
}
