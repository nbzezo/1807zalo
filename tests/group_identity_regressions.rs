//! Two groups are the same only by id: members' faces in a composite picture prove nothing.

use std::collections::HashSet;

use zalo_rust::chat::{deduplicate_threads, threads_represent_same_contact, ChatMessage, Thread};
use zalo_rust::store::{persist_threads, MessageStore};

const FACE: &str = "https://s120-ava-talk.zadn.vn/a/b/c/d/1/120/00000000000000000000000000000001.jpg?time=10";

fn faces(total: usize, second: &str) -> String {
    let other = format!("https://s120-ava-talk.zadn.vn/a/b/c/d/1/120/{second}.jpg?time=10");
    format!("multi:{total};An|{FACE};Bình|{other}")
}

fn group(id: &str, name: &str, avatar: String, text: &str) -> Thread {
    let message = ChatMessage { id: format!("9{id}"), text: text.into(), ts: 1_000, ..Default::default() };
    Thread {
        id: id.into(),
        name: name.into(),
        preview: text.into(),
        avatar: Some(avatar),
        is_group: true,
        messages: vec![message],
        ..Default::default()
    }
}

fn texts(threads: &[Thread]) -> Vec<(&str, Vec<&str>)> {
    threads.iter().map(|t| (t.id.as_str(), t.messages.iter().map(|m| m.text.as_str()).collect())).collect()
}

/// While the names are still loading, two groups with the same first face stay two groups.
#[test]
fn groups_with_the_same_first_face_keep_their_own_messages() {
    let first = group("1001", "Hợp tác", faces(16, "00000000000000000000000000000002"), "tin nhóm một");
    let second = group("1002", "Nhóm 1002", faces(9, "00000000000000000000000000000003"), "tin nhóm hai");
    let mut threads = vec![first, second];
    deduplicate_threads(&mut threads, None);
    assert_eq!(texts(&threads), [("1001", vec!["tin nhóm một"]), ("1002", vec!["tin nhóm hai"])]);
    let known: HashSet<String> = ["1001".to_owned()].into();
    deduplicate_threads(&mut threads, Some(&known));
    assert_eq!(threads.len(), 2);
}

/// Same name and same first face, but other members: still two groups.
#[test]
fn a_composite_picture_never_joins_two_groups() {
    let picture = |second| faces(3, second);
    let a = group("1001", "Dự án", picture("00000000000000000000000000000002"), "a");
    let b = group("1002", "Dự án", picture("00000000000000000000000000000003"), "b");
    assert!(!threads_represent_same_contact(&a, &b));
    let same_group = group("g1001", "", picture("00000000000000000000000000000002"), "a");
    assert!(threads_represent_same_contact(&a, &same_group), "the id still decides");
}

/// Groups may use the same photo; only the same name with it hints at one group under a new id.
#[test]
fn a_shared_photo_joins_groups_only_under_the_same_name() {
    let named = |id, name| group(id, name, FACE.to_owned(), "x");
    assert!(!threads_represent_same_contact(&named("1001", "Nhóm bán hàng"), &named("1002", "Kho")));
    assert!(!threads_represent_same_contact(&named("1001", "Kho"), &named("1002", "Nhóm 1002")));
    assert!(threads_represent_same_contact(&named("1001", "Kho"), &named("1002", "Kho")));
}

fn stored() -> (MessageStore, Vec<Thread>) {
    let mut a = group("1001", "Hợp tác", faces(16, "00000000000000000000000000000002"), "tin nhóm một");
    a.messages[0].ts = 1_700_000_600_000;
    let mut b = group("1002", "Ban xử lý", faces(9, "00000000000000000000000000000003"), "tin nhóm hai");
    b.messages[0].ts = 1_700_000_000_000;
    let mut threads = vec![a, b];
    let mut store = MessageStore::open(":memory:").expect("store");
    persist_threads(&mut store, &threads).expect("persist");
    for thread in &mut threads {
        thread.refresh_sidebar_presentation();
        thread.messages.clear();
    }
    (store, threads)
}

fn previews(threads: &[Thread]) -> Vec<(&str, &str)> {
    let mut rows: Vec<_> = threads.iter().map(|t| (t.id.as_str(), t.preview.as_str())).collect();
    rows.sort_unstable();
    rows
}

/// The list read at the start, when the server did not give the name of one group.
#[test]
fn a_group_without_a_name_yet_keeps_its_own_last_message() {
    let (store, mut threads) = stored();
    threads[1].name = "Nhóm 1002".into();
    store.hydrate_thread_summaries(&mut threads).expect("hydrate");
    assert_eq!(previews(&threads), [("1001", "tin nhóm một"), ("1002", "tin nhóm hai")]);
}

/// A list saved by an earlier version may hold the last message of the other group.
#[test]
fn a_saved_last_message_of_another_group_is_replaced() {
    let (store, mut threads) = stored();
    threads[1].preview = threads[0].preview.clone();
    let wrong = threads[0].presentation.clone();
    threads[1].presentation.last_message_id = wrong.last_message_id;
    threads[1].presentation.last_message_ts = wrong.last_message_ts;
    store.hydrate_thread_summaries(&mut threads).expect("hydrate");
    assert_eq!(previews(&threads), [("1001", "tin nhóm một"), ("1002", "tin nhóm hai")]);
    let second = threads.iter().find(|t| t.id == "1002").expect("the group");
    assert_eq!(second.presentation.last_message_ts, 1_700_000_000_000);
}
