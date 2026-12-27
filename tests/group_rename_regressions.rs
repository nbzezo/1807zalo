//! A group renamed on another device takes the new name here: group list names, group control
//! events, the notice line, and the stored row.
//!
//! Synthetic identifiers and offline payloads only (no network, no real user data).

use serde_json::{json, Value};
use zalo_rust::call::decode_polled_control_events;
use zalo_rust::chat::{apply_server_group_name, merge_server_groups, server_group_names, Thread};
use zalo_rust::group_events::{
    extract_group_member_controls, extract_group_name_controls, is_notice_id, rename_threads, GroupNameBook,
    GroupNameEvent,
};
use zalo_rust::message_model::MessageKind;
use zalo_rust::store::{persist_threads, MessageStore};

const SELF_UIN: &str = "1000";
const GROUP: &str = "5550001";
const T0: i64 = 1_766_400_000_000;

fn payload(act: &str, name: &str, source: &str, time: i64, stringified: bool) -> Value {
    let data = json!({ "groupId": GROUP, "groupName": name, "sourceId": source, "time": time.to_string() });
    let data = if stringified { Value::String(data.to_string()) } else { data };
    json!({ "controls": [{ "actionId": "77", "content": { "act_type": "group", "act": act, "data": data } }] })
}

fn event(act: &str, name: &str, time: i64) -> GroupNameEvent {
    extract_group_name_controls(&payload(act, name, "2001", time, true)).remove(0)
}

fn group(name: &str, alias: bool) -> Thread {
    let mut thread = Thread { id: GROUP.into(), name: name.into(), is_group: true, ..Default::default() };
    thread.presentation.contact_name = alias;
    thread
}

fn names(name: &str) -> Vec<(String, String)> {
    vec![(GROUP.into(), name.into())]
}

#[test]
fn update_event_is_parsed_from_string_and_object_data() {
    let from_str = extract_group_name_controls(&payload("update", " Tên mới ", "2001", T0, true));
    assert_eq!(from_str, extract_group_name_controls(&payload("update", " Tên mới ", "2001", T0, false)));
    assert_eq!(from_str[0].group_id, GROUP);
    assert_eq!(from_str[0].name, "Tên mới");
    assert_eq!(from_str[0].ts_ms, T0);
    assert!(from_str[0].is_info_update);
    assert!(!event("update_setting", "Tên mới", T0).is_info_update);
    assert!(extract_group_member_controls(&payload("update", "Tên mới", "2001", T0, true)).is_empty());
}

#[test]
fn events_without_a_usable_name_or_group_are_ignored() {
    assert!(extract_group_name_controls(&payload("update", "", "2001", T0, true)).is_empty());
    assert!(extract_group_name_controls(&payload("update", "Nhóm 5550001", "2001", T0, true)).is_empty());
    let other = json!({ "controls": [{ "content": { "act_type": "mute", "act": "update", "data": { "groupName": "X", "groupId": GROUP } } }] });
    assert!(extract_group_name_controls(&other).is_empty());
    let bad = json!({ "controls": [{ "content": { "act_type": "group", "act": "update", "data": "không phải json" } }] });
    assert!(extract_group_name_controls(&bad).is_empty());
}

#[test]
fn long_poll_history_does_not_rename() {
    let p = payload("update", "Tên mới", "2001", T0, true);
    assert!(decode_polled_control_events(&p, true, T0 / 1000).group_names.is_empty());
    assert_eq!(decode_polled_control_events(&p, false, T0 / 1000).group_names.len(), 1);
}

#[test]
fn server_name_replaces_a_real_name_but_not_an_alias_or_with_a_placeholder() {
    let mut thread = group("Tên cũ", false);
    assert!(apply_server_group_name(&mut thread, "Tên mới"));
    assert_eq!(thread.name, "Tên mới");
    assert!(!apply_server_group_name(&mut thread, "Tên mới"));
    assert!(!apply_server_group_name(&mut thread, "Nhóm 5550001"));
    assert!(!apply_server_group_name(&mut thread, "  "));
    assert_eq!(thread.name, "Tên mới");

    let mut aliased = group("Gia đình", true);
    assert!(!apply_server_group_name(&mut aliased, "Tên mới"));
    assert_eq!(aliased.name, "Gia đình");

    let mut person = Thread { id: "2001".into(), name: "An".into(), ..Default::default() };
    assert!(!apply_server_group_name(&mut person, "Tên mới"));
}

#[test]
fn refreshed_group_list_renames_and_keeps_aliases() {
    let mut list = vec![group("Tên cũ", false)];
    merge_server_groups(&mut list, vec![group("Tên mới", false)]);
    assert_eq!(list[0].name, "Tên mới");

    let mut list = vec![group("Gia đình", true)];
    merge_server_groups(&mut list, vec![group("Tên mới", false)]);
    assert_eq!(list[0].name, "Gia đình");
    assert!(list[0].presentation.contact_name);

    assert_eq!(server_group_names(&[group("Nhóm 5550001", false)]), []);
    assert_eq!(server_group_names(&[group("Tên mới", false)]), names("Tên mới"));
}

#[test]
fn only_a_changed_known_name_gives_a_notice() {
    let mut book = GroupNameBook::default();
    // First sight of the group: take the name, but there is nothing to compare it with.
    let first = book.observe(SELF_UIN, &[event("update", "Tên cũ", T0)], T0);
    assert_eq!(first.names, names("Tên cũ"));
    assert!(first.renames.is_empty());
    // Avatar-only update.
    assert_eq!(book.observe(SELF_UIN, &[event("update", "Tên cũ", T0 + 1)], T0), Default::default());
    // Rename, then the same event over the other channel.
    let rename = event("update", "Tên mới", T0 + 2);
    let seen = book.observe(SELF_UIN, std::slice::from_ref(&rename), T0);
    assert_eq!((seen.names, seen.renames.len()), (names("Tên mới"), 1));
    assert_eq!(book.observe(SELF_UIN, &[rename], T0), Default::default());
    // Another act that carries a new name renames without a notice.
    let joined = book.observe(SELF_UIN, &[event("join", "Tên khác", T0 + 3)], T0);
    assert_eq!((joined.names, joined.renames.len()), (names("Tên khác"), 0));
}

#[test]
fn stale_events_and_lists_do_not_undo_a_newer_name() {
    let mut book = GroupNameBook::default();
    assert_eq!(book.seed(SELF_UIN, &names("Tên mới"), T0), names("Tên mới"));
    let old = event("join", "Tên cũ", T0 - 3_600_000);
    assert_eq!(book.observe(SELF_UIN, &[old], T0 + 5), Default::default());

    let renamed = book.observe(SELF_UIN, &[event("update", "Tên mới nhất", T0 + 10)], T0 + 20);
    assert_eq!(renamed.renames.len(), 1);
    assert_eq!(book.observe(SELF_UIN, &[event("join", "Tên mới", T0 + 9)], T0 + 30), Default::default());
    // A list requested before the event arrived is older than the event.
    assert!(book.seed(SELF_UIN, &names("Tên mới"), T0 + 15).is_empty());
    assert_eq!(book.seed(SELF_UIN, &names("Tên mới"), T0 + 40), names("Tên mới"));
}

#[test]
fn another_account_starts_without_known_names() {
    let mut book = GroupNameBook::default();
    book.seed(SELF_UIN, &names("Tên cũ"), T0);
    let seen = book.observe("3000", &[event("update", "Tên mới", T0)], T0);
    assert_eq!(seen.names, names("Tên mới"));
    assert!(seen.renames.is_empty());
}

#[test]
fn notice_names_the_actor_when_known() {
    let ev = event("update", "Tên mới", T0);
    assert_eq!(ev.notice_text(SELF_UIN, |_| Some("An".into())), "An đã đổi tên nhóm thành “Tên mới”");
    assert_eq!(ev.notice_text("2001", |_| None), "Bạn đã đổi tên nhóm thành “Tên mới”");
    assert_eq!(ev.notice_text(SELF_UIN, |_| None), "Tên nhóm đã được đổi thành “Tên mới”");

    let threads = rename_threads(&[ev.clone(), ev], SELF_UIN, 1, |_| None);
    assert_eq!(threads[0].id, GROUP);
    let row = &threads[0].messages[0];
    assert_eq!(row.kind, MessageKind::System);
    assert_eq!(row.ts, T0);
    assert!(is_notice_id(&row.id));
    assert_eq!(row.id, threads[1].messages[0].id);
}

#[test]
fn stored_name_follows_the_server_and_an_alias_stays() {
    let read = |store: &MessageStore| {
        let mut loaded = Vec::new();
        store.hydrate_threads(&mut loaded, 5).expect("hydrate");
        loaded.remove(0).name
    };
    let mut store = MessageStore::open(":memory:").expect("in-memory store");
    persist_threads(&mut store, &[group("Tên cũ", false)]).expect("persist");
    assert_eq!(store.sync_group_names(&names("Tên mới")).expect("sync"), 1);
    assert_eq!(store.sync_group_names(&names("Tên mới")).expect("sync"), 0);
    assert_eq!(store.sync_group_names(&names("Nhóm 5550001")).expect("sync"), 0);
    assert_eq!(read(&store), "Tên mới");
    // A late snapshot with the old name does not bring it back.
    persist_threads(&mut store, &[group("Tên cũ", false)]).expect("persist");
    assert_eq!(read(&store), "Tên mới");

    let mut aliased = MessageStore::open(":memory:").expect("in-memory store");
    persist_threads(&mut aliased, &[group("Gia đình", true)]).expect("persist");
    assert_eq!(aliased.sync_group_names(&names("Tên mới")).expect("sync"), 0);
    assert_eq!(read(&aliased), "Gia đình");
}
