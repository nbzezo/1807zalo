//! Changes of friendship: `act_type: "fr"` control events. Made-up ids, no network.

use serde_json::{json, Value};
use zalo_rust::call::decode_polled_control_events;
use zalo_rust::chat::{ChatMessage, FriendshipStatus};
use zalo_rust::friend_events::{extract_friend_controls, FriendAct, FriendEvent};
use zalo_rust::message_model::MessageKind;
use zalo_rust::store::{persist_threads, MessageStore};
use zalo_rust::ui_core::lucide;
use zalo_rust::ui_core::message_kind::notice_icon;

const ME: &str = "1000";
const LAN: &str = "2001";

fn payload(act: &str, data: Value) -> Value {
    json!({ "controls": [{ "actionId": "77", "content": { "act_type": "fr", "act": act, "data": data } }] })
}

fn only(act: &str, data: Value) -> FriendEvent {
    let mut events = extract_friend_controls(&payload(act, data));
    assert_eq!(events.len(), 1, "{act}");
    events.remove(0)
}

#[test]
fn a_new_friend_is_read_however_the_id_is_written() {
    for data in [json!(LAN), json!(2001), json!("\"2001\"")] {
        let event = only("add", data);
        assert_eq!((event.act, event.person(ME)), (FriendAct::Befriended, LAN));
        assert_eq!(event.status(ME), FriendshipStatus::Friend);
        assert_eq!(event.notice(ME, "Lan").as_deref(), Some("Bạn và Lan đã trở thành bạn bè"));
    }
    let gone = only("remove", json!(LAN));
    assert_eq!((gone.status(ME), gone.notice(ME, "Lan")), (FriendshipStatus::Stranger, None));
}

#[test]
fn a_request_is_told_to_the_one_who_was_asked() {
    let data = json!({ "fromUid": LAN, "toUid": ME, "src": 30, "message": "Chào bạn" });
    for data in [data.clone(), Value::String(data.to_string())] {
        let event = only("req_v2", data);
        assert_eq!((event.person(ME), event.status(ME)), (LAN, FriendshipStatus::IncomingPending));
        assert_eq!(event.notice(ME, "Lan").as_deref(), Some("Lan muốn kết bạn với bạn: “Chào bạn”"));
    }
    let mine = only("req_v2", json!({ "fromUid": ME, "toUid": LAN, "message": "" }));
    assert_eq!((mine.person(ME), mine.status(ME)), (LAN, FriendshipStatus::OutgoingPending));
    assert_eq!(mine.notice(ME, "Lan"), None);
    for act in ["reject", "undo_req"] {
        let ended = only(act, json!({ "fromUid": LAN, "toUid": ME }));
        assert_eq!((ended.status(ME), ended.notice(ME, "Lan")), (FriendshipStatus::Stranger, None));
    }
}

#[test]
fn what_is_no_change_of_friendship_is_left_alone() {
    for (act, data) in [
        ("req", json!({ "fromUid": LAN, "toUid": ME })),
        ("block", json!(LAN)),
        ("add", json!("")),
        ("add", json!({ "uid": LAN })),
        ("req_v2", json!("x")),
        ("req_v2", json!({ "toUid": ME })),
    ] {
        assert!(extract_friend_controls(&payload(act, data)).is_empty(), "{act}");
    }
    let group = json!({ "controls": [{ "content": { "act_type": "group", "act": "add", "data": LAN } }] });
    assert!(extract_friend_controls(&group).is_empty());
}

#[test]
fn old_events_replayed_at_the_first_poll_are_not_told() {
    let data = payload("add", json!(LAN));
    assert!(decode_polled_control_events(&data, true, 1_766_400_000).friends.is_empty());
    assert_eq!(decode_polled_control_events(&data, false, 1_766_400_000).friends.len(), 1);
}

#[test]
fn every_kind_of_notice_has_its_own_icon() {
    let icon = |id: &str| notice_icon(&ChatMessage { id: id.into(), ..Default::default() });
    let ids = ["join_700_1_2_1", "leave_700_1_2_1", "remove_700_1_2_1", "block_700_1_2_1", "rename_700_1"];
    let icons = ids.map(|id| icon(&format!("sys_grp_{id}")));
    let out = lucide::USER_MINUS;
    assert_eq!(icons, [lucide::USER_PLUS, out, out, out, lucide::PENCIL]);
    assert_eq!(icon("sys_fr_2001_77"), lucide::HANDSHAKE);
    assert_eq!(icon("9001"), lucide::INFO);
}

#[test]
fn the_line_in_the_conversation_stays_a_notice_once_stored() {
    let event = only("add", json!(LAN));
    let thread = event.thread(ME, "Lan", None, 1_766_400_000_000);
    assert_eq!(thread.presentation.is_friend, Some(true));
    let line = &thread.messages[0];
    assert_eq!((line.id.as_str(), &line.kind), ("sys_fr_2001_77", &MessageKind::System));

    let mut store = MessageStore::open(":memory:").unwrap();
    persist_threads(&mut store, std::slice::from_ref(&thread)).unwrap();
    let mut loaded = Vec::new();
    store.hydrate_threads(&mut loaded, 20).unwrap();
    let kept: Vec<_> = loaded[0].messages.iter().map(|m| (m.id.as_str(), &m.kind)).collect();
    assert_eq!(kept, [("sys_fr_2001_77", &MessageKind::System)]);
    assert!(zalo_rust::group_events::is_notice_id("sys_fr_2001_77"));

    assert!(FriendEvent::begun(LAN).thread(ME, "Lan", None, 5).messages.is_empty(), "the app told of it already");
}

/// After a restart the list holds no messages, so only the database knows that a repeated event is old.
#[test]
fn an_event_repeated_after_a_restart_was_told() {
    let event = only("add", json!(LAN));
    let mut store = MessageStore::open(":memory:").unwrap();
    assert!(!event.was_told(ME, &store).unwrap(), "it is news");
    let first = event.thread(ME, "Lan", None, 1_766_400_000_000);
    persist_threads(&mut store, &[first]).unwrap();
    assert!(event.was_told(ME, &store).unwrap());

    let again = FriendEvent {
        action_id: "78".into(),
        ..event.clone()
    };
    assert!(
        again.was_told(ME, &store).unwrap(),
        "they were friends already"
    );
    let asked = FriendEvent {
        act: FriendAct::Asked,
        action_id: "79".into(),
        ..event.clone()
    };
    assert!(
        !asked.was_told(ME, &store).unwrap(),
        "a request is something else"
    );
    let other = FriendEvent {
        from: "2002".into(),
        ..event.clone()
    };
    assert!(!other.was_told(ME, &store).unwrap(), "so is another person");

    store.delete_thread(LAN).unwrap();
    assert!(
        event.was_told(ME, &store).unwrap(),
        "a deleted conversation does not come back"
    );
}
