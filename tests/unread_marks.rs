//! Unread messages that tag the account, and conversations marked as unread by hand.

use serde_json::{json, Value};
use zalo_rust::app_core::model::threads::ThreadDataState;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::message_model::WireMessageRef;
use zalo_rust::unread::{has_unread_mention, parse_manual_unread_marks, ManualUnreadMark};

const ME: &str = "100200300";

fn message(id: &str, mentions: Value) -> ChatMessage {
    let wire_ref = WireMessageRef::from_raw(&json!({ "msgId": id, "mentions": mentions }));
    ChatMessage { id: id.into(), text: "@Tôi".into(), wire_ref, ..Default::default() }
}

#[test]
fn only_unread_messages_that_tag_the_account_count() {
    let tag = |uid: &str| json!([{ "uid": uid, "pos": 0, "len": 4 }]);
    let other = || message("3", tag("999"));
    let messages = [message("1", tag(ME)), message("2", tag("999")), other()];
    assert!(has_unread_mention(&messages, 3, ME));
    assert!(!has_unread_mention(&messages, 2, ME), "the tag was read");
    assert!(!has_unread_mention(&messages, 0, ME));
    assert!(!has_unread_mention(&messages, 3, ""), "signed out");
    assert!(has_unread_mention(&[message("1", tag("-1"))], 1, ME), "@All");
    assert!(has_unread_mention(&[message("1", json!(tag(ME).to_string()))], 1, ME), "a list kept as text");
    let mine = ChatMessage { is_outgoing: true, ..message("4", tag(ME)) };
    assert!(!has_unread_mention(std::slice::from_ref(&mine), 1, ME));
    assert!(has_unread_mention(&[message("1", tag(ME)), mine], 1, ME), "an own message is not counted");
    for broken in [Value::Null, json!("không phải JSON"), json!([{}]), json!({ "uid": ME })] {
        assert!(!has_unread_mention(&[message("1", broken)], 1, ME));
    }
}

#[test]
fn the_marks_of_the_server_are_read_whole_or_not_at_all() {
    let answer = json!({ "error_code": 0, "data": { "convsGroup": [{ "id": 201 }], "convsUser": [{ "id": "101" }] } });
    let marks = parse_manual_unread_marks(&answer).unwrap();
    assert_eq!(marks.iter().map(|m| m.is_group).collect::<Vec<_>>(), [true, false]);
    let group = Thread { id: "g201".into(), is_group: true, ..Default::default() };
    let person = Thread { id: "201".into(), ..Default::default() };
    assert!(marks[0].is_of(&group) && !marks[0].is_of(&person));
    for bad in [json!({ "error_code": 600 }), json!({ "data": {} }), json!({ "data": { "convsGroup": [{}], "convsUser": [] } })] {
        assert!(parse_manual_unread_marks(&bad).is_err());
    }
}

#[test]
fn marks_follow_the_other_devices_without_hiding_real_messages() {
    let mark = |id: &str| ManualUnreadMark { thread_id: id.into(), is_group: false };
    let mut data = ThreadDataState::default();
    for id in ["101", "102", "103"] {
        let mut thread = Thread { id: id.into(), messages: vec![message("50", Value::Null)], ..Default::default() };
        thread.unread.last_seen_id = Some(if id == "103" { "40" } else { "50" }.into());
        data.threads.push(thread);
    }
    data.unread_counts.insert("102".into(), 4);
    data.unread_counts.insert("103".into(), 1);
    data.take_unread_marks(&[mark("101"), mark("102"), mark("103"), mark("999")]);
    assert_eq!(data.unread_counts["101"], 1);
    assert_eq!(data.unread_counts["102"], 4, "the count of messages stays");
    assert_eq!(data.marked_unread.len(), 3);
    data.take_unread_marks(&[]);
    assert!(!data.unread_counts.contains_key("101"), "taken back on the phone");
    assert_eq!((data.unread_counts["102"], data.unread_counts["103"]), (4, 1), "messages wait there");
    assert!(data.marked_unread.is_empty());
}
