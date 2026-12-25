//! Regression tests for the incoming "typing" signal: wire parsing and indicator lifetime.

use std::time::{Duration, Instant};

use serde_json::json;
use zalo_rust::chat::{extract_typing_and_seen_controls, ChatMessage, Thread, TypingEvent};
use zalo_rust::typing_state::{TypingState, TYPING_TTL};

fn event(thread: &str, uid: &str, is_typing: bool) -> TypingEvent {
    TypingEvent { thread_id: thread.into(), uid: uid.into(), is_typing }
}

fn update(thread: &str, is_group: bool, message: ChatMessage) -> Thread {
    Thread { id: thread.into(), is_group, messages: vec![message], ..Default::default() }
}

fn message(id: &str, sender_uid: &str, is_outgoing: bool) -> ChatMessage {
    let mut msg = ChatMessage { id: id.into(), is_outgoing, ..Default::default() };
    msg.wire_ref.sender = Some(sender_uid.into());
    msg
}

#[test]
fn reads_the_cmd_602_actions_without_outer_braces() {
    let payload = json!({ "actions": [
        { "act_type": "typing", "act": "typing", "data": "\"uid\":\"1001\",\"ts\":\"1700000000000\",\"isPC\":1" },
        { "act_type": "typing", "act": "gtyping", "data": "\"uid\":\"1002\",\"gid\":\"9001\",\"ts\":\"1700000000000\",\"isPC\":0" },
        { "act_type": "typing", "act": "typing", "data": "not json" },
        { "act_type": "other", "act": "x", "data": "\"uid\":\"1003\"" }
    ]});
    let (typing, seen) = extract_typing_and_seen_controls(&payload);
    assert_eq!(typing, vec![event("1001", "1001", true), event("9001", "1002", true)]);
    assert!(seen.is_empty());
}

#[test]
fn still_reads_the_controls_shape() {
    let payload = json!({ "controls": [
        { "content": { "act_type": "typing", "act": "typing", "data": { "fromUid": "1001", "status": 0 } } },
        { "content": { "act_type": "typing", "act": "typing", "data": "{\"uid\":\"1002\",\"grid\":\"g9001\"}" } }
    ]});
    let (typing, _) = extract_typing_and_seen_controls(&payload);
    assert_eq!(typing, vec![event("1001", "1001", false), event("9001", "1002", true)]);
}

#[test]
fn indicator_expires_and_stops_on_request() {
    let now = Instant::now();
    let mut state = TypingState::default();
    state.apply(event("1", "1", true), Some("An".into()), "me", now);
    assert_eq!(state.label("1", false, now).as_deref(), Some("Đang soạn tin"));
    assert_eq!(state.label("1", true, now).as_deref(), Some("An đang soạn tin"));
    assert_eq!(state.next_end(now), Some(now + TYPING_TTL));
    assert_eq!(state.next_end(now + TYPING_TTL), None);
    assert!(state.is_typing("1", now + TYPING_TTL - Duration::from_millis(1)));
    assert_eq!(state.label("1", false, now + TYPING_TTL), None);

    state.apply(event("1", "1", false), None, "me", now);
    assert!(!state.is_typing("1", now));
}

#[test]
fn unknown_member_has_no_raw_id_and_own_typing_is_ignored() {
    let now = Instant::now();
    let mut state = TypingState::default();
    state.apply(event("g", "me", true), None, "me", now);
    assert!(!state.is_typing("g", now));
    state.apply(event("g", "123456", true), None, "me", now);
    assert_eq!(state.label("g", true, now).as_deref(), Some("Có người đang soạn tin"));
}

#[test]
fn only_a_new_message_from_the_typing_peer_clears_the_indicator() {
    let now = Instant::now();
    let mut state = TypingState::default();
    state.apply(event("9", "1", true), None, "me", now);

    state.message_arrived(&update("9", true, message("m1", "2", false)), &[]);
    state.message_arrived(&update("9", true, message("m2", "1", true)), &[]);
    let old = message("m3", "1", false);
    state.message_arrived(&update("9", true, old.clone()), &[old]);
    state.message_arrived(&update("8", true, message("m4", "1", false)), &[]);
    assert!(state.is_typing("9", now));

    state.message_arrived(&update("9", true, message("m5", "1", false)), &[]);
    assert!(!state.is_typing("9", now));
}
