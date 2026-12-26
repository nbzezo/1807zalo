//! Which conversation, and which side of it, a 1:1 message belongs to when both people talk.
//! `B` is the signed-in account; `A` is the other person.

use serde_json::{json, Value};
use zalo_rust::chat::{merge_group_history, merge_group_history_for_account, merge_previews_for_account, merge_thread_into, Thread};

const A: &str = "1111111111111111111";
const B: &str = "2222222222222222222";

/// What B's session receives. The server names the receiver either by id or as `"0"`.
fn exchange(receiver: &str) -> Value {
    json!({"error_code": 0, "data": {"msgs": [
        {"msgId": "9001", "cliMsgId": "1", "uidFrom": A, "idTo": receiver, "dName": "Người A",
         "msgType": "webchat", "ts": "1796926851000", "content": "Tôi là A"},
        {"msgId": "9002", "cliMsgId": "2", "uidFrom": "0", "idTo": A, "dName": "Người B",
         "msgType": "webchat", "ts": "1796926852000", "content": "Tôi là B"}
    ]}})
}

fn assert_two_sided(threads: &[Thread], case: &str) {
    assert_eq!(threads.len(), 1, "{case}: one conversation, got {:?}", threads.iter().map(|t| &t.id).collect::<Vec<_>>());
    assert_eq!(threads[0].id, A, "{case}");
    let sides: Vec<(&str, bool)> = threads[0].messages.iter().map(|m| (m.text.as_str(), m.is_outgoing)).collect();
    assert_eq!(sides, [("Tôi là A", false), ("Tôi là B", true)], "{case}");
}

#[test]
fn both_people_show_on_their_own_side_of_one_conversation() {
    for receiver in [B, "0"] {
        let mut threads = Vec::new();
        merge_previews_for_account(&mut threads, &exchange(receiver), Some(B));
        assert_two_sided(&threads, &format!("receiver {receiver}"));
    }
}

/// `merge_previews` cannot tell the account's own uid from another person's, so code that has a
/// session must name the account (phone sync and the terminal refresh once did not).
#[test]
fn session_code_always_names_the_account() {
    for (file, source) in [
        ("history_sync.rs", include_str!("../src/history_sync.rs")),
        ("tui.rs", include_str!("../src/tui.rs")),
        ("app_core/worker.rs", include_str!("../src/app_core/worker.rs")),
        ("background_accounts.rs", include_str!("../src/background_accounts.rs")),
    ] {
        assert!(!source.contains("merge_previews("), "{file} merges messages without the signed-in account");
        assert!(!source.contains("merge_group_history("), "{file} merges group history without the signed-in account");
    }
}

const GROUP: &str = "3333333333333333333";

/// Group history that names the signed-in account by uid, as Cloud payloads do.
fn group_history() -> Value {
    json!({"error_code": 0, "data": {"groupMsgs": [
        {"msgId": "9101", "cliMsgId": "11", "uidFrom": A, "idTo": GROUP, "dName": "Người A",
         "msgType": "webchat", "ts": "1796926851000", "content": "Tin đến"},
        {"msgId": "9102", "cliMsgId": "12", "uidFrom": B, "idTo": GROUP, "dName": "Người B",
         "msgType": "webchat", "ts": "1796926852000", "content": "Gửi từ điện thoại"}
    ]}})
}

fn group() -> Thread {
    Thread { id: GROUP.into(), name: "Nhóm thử".into(), is_group: true, ..Thread::default() }
}

fn sides(thread: &Thread) -> Vec<(&str, bool)> {
    thread.messages.iter().map(|m| (m.text.as_str(), m.is_outgoing)).collect()
}

const EXPECTED: [(&str, bool); 2] = [("Tin đến", false), ("Gửi từ điện thoại", true)];

#[test]
fn own_group_message_from_the_phone_is_outgoing_in_history() {
    let mut thread = group();
    merge_group_history_for_account(&mut thread, &group_history(), Some(B));
    assert_eq!(sides(&thread), EXPECTED);
}

/// A row stored on the wrong side moves over; it must not show up a second time.
#[test]
fn history_moves_an_own_message_stored_as_received_without_a_duplicate() {
    let mut stored = group();
    merge_group_history(&mut stored, &group_history());
    assert!(!stored.messages[1].is_outgoing, "the old reading put it on the wrong side");
    for m in &mut stored.messages {
        m.wire_ref = Default::default(); // not kept in the database
    }

    let mut reloaded = stored.clone();
    merge_group_history_for_account(&mut reloaded, &group_history(), Some(B));
    assert_eq!(sides(&reloaded), EXPECTED);

    merge_thread_into(&mut stored, reloaded, true);
    assert_eq!(sides(&stored), EXPECTED);
}
