use std::collections::HashSet;

use zalo_rust::chat::{deduplicate_threads, deduplicate_touched, without_messages, ChatMessage, Thread};
use zalo_rust::persist_queue::{list_order, PersistBatch, SummaryCache};

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        sender: "Synthetic".into(),
        text: text.into(),
        time: "08:00".into(),
        ts,
        ..Default::default()
    }
}

fn thread(id: &str, name: &str, messages: Vec<ChatMessage>) -> Thread {
    Thread {
        id: id.into(),
        name: name.into(),
        messages,
        ..Default::default()
    }
}

fn group(id: &str, name: &str) -> Thread {
    Thread {
        is_group: true,
        ..thread(id, name, vec![message(&format!("{id}9"), "nhóm", 10)])
    }
}

/// A list as it looks after an earlier full pass.
fn deduplicated_list() -> Vec<Thread> {
    let mut reply = message("3002", "trả lời", 30);
    reply.reply_to_id = Some("3001".into());
    let mut threads = vec![
        thread("100", "An", vec![message("1001", "chào", 10)]),
        thread("200", "Bình", vec![message("2001", "ok", 20)]),
        thread("300", "Chi", vec![message("3001", "gốc", 29), reply]),
        group("4000", "Nhóm bạn"),
        thread("500", "Cloud của tôi", vec![message("5001", "ghi chú", 50)]),
    ];
    deduplicate_threads(&mut threads, None);
    threads
}

fn ids_of(threads: &[Thread]) -> HashSet<String> {
    threads.iter().map(|t| t.id.clone()).collect()
}

fn as_json(threads: &[Thread]) -> serde_json::Value {
    serde_json::to_value(threads).expect("threads serialize")
}

/// Run the fast path and the full pass on the same list and require the same result.
fn assert_same_as_full(
    mut threads: Vec<Thread>,
    touched: &[&str],
    authoritative: Option<&HashSet<String>>,
) -> bool {
    let mut full = threads.clone();
    deduplicate_threads(&mut full, authoritative);
    let touched: HashSet<String> = touched.iter().map(|id| id.to_string()).collect();
    let ran_full = deduplicate_touched(&mut threads, &touched, authoritative);
    assert_eq!(as_json(&threads), as_json(&full));
    ran_full
}

#[test]
fn a_new_message_in_one_thread_skips_the_full_pass() {
    let mut threads = deduplicated_list();
    threads[1].messages.push(message("2002", "mới", 21));
    threads[1].messages.push(message("2003", "sendBubbleMessage", 22));
    threads[1].preview.clear();
    let live = ids_of(&threads);
    assert!(!assert_same_as_full(threads.clone(), &["200"], Some(&live)));
    assert!(!assert_same_as_full(threads, &["200"], None));
}

#[test]
fn an_added_thread_skips_the_full_pass() {
    let mut threads = deduplicated_list();
    threads.push(thread("600", "Dũng", vec![message("6001", "xin chào", 60)]));
    let live = ids_of(&threads);
    assert!(!assert_same_as_full(threads, &["600"], Some(&live)));
}

#[test]
fn a_repeated_id_runs_the_full_pass() {
    let mut threads = deduplicated_list();
    threads.push(thread("200", "Bình", vec![message("2009", "trùng", 90)]));
    let live = ids_of(&threads);
    assert!(assert_same_as_full(threads, &["200"], Some(&live)));
}

#[test]
fn a_raw_group_id_runs_the_full_pass() {
    let mut threads = deduplicated_list();
    threads.push(group("g4000", "Nhóm bạn"));
    assert!(assert_same_as_full(threads, &["g4000"], None));
}

#[test]
fn the_same_contact_under_a_new_id_runs_the_full_pass() {
    let avatar = Some("https://cdn.example.test/avatar/abcdef123456.jpg".to_string());
    let mut threads = deduplicated_list();
    threads[0].avatar = avatar.clone();
    deduplicate_threads(&mut threads, None);
    threads.push(Thread {
        avatar,
        ..thread("700", "Người dùng 700", vec![message("7001", "hi", 70)])
    });
    assert!(assert_same_as_full(threads, &["700"], None));
}

#[test]
fn cloud_messages_run_the_full_pass() {
    let mut threads = deduplicated_list();
    threads[4].messages.push(message("5002", "ghi chú mới", 51));
    assert!(assert_same_as_full(threads, &["500"], None));

    let mut threads = deduplicated_list();
    threads[0].messages.push(message("5001", "chép từ cloud", 52));
    assert!(assert_same_as_full(threads, &["100"], None));
}

#[test]
fn without_messages_keeps_the_rest_and_leaves_the_original_alone() {
    let mut threads = deduplicated_list();
    let copy = without_messages(&mut threads[2]);
    assert!(copy.messages.is_empty());
    assert_eq!(copy.id, "300");
    assert_eq!(copy.name, "Chi");
    assert_eq!(threads[2].messages.len(), 2);
}

fn changed(threads: Vec<Thread>, order: &[&str]) -> PersistBatch {
    PersistBatch::changed(
        "123456789".into(),
        7,
        threads,
        order.iter().map(|id| id.to_string()).collect(),
    )
}

#[test]
fn later_batches_fold_into_the_pending_one() {
    let mut pending = PersistBatch::full("123456789".into(), 7, deduplicated_list());
    assert!(pending.same_account(&changed(vec![], &[])));
    let mut newer = thread("200", "Bình", vec![message("2002", "mới", 21)]);
    newer.preview = "mới".into();
    pending.absorb(changed(vec![newer], &["200", "100", "300", "4000", "500"]));
    assert!(pending.full);
    assert_eq!(pending.threads.len(), 5);
    let bình = pending.threads.iter().find(|t| t.id == "200").expect("thread 200");
    // P2: the later copy's fields win and the messages of both copies are kept.
    assert_eq!(bình.preview, "mới");
    assert_eq!(bình.messages.last().map(|m| m.id.as_str()), Some("2002"));
    assert!(bình.messages.iter().any(|m| m.id == "2001"), "the earlier copy's messages stay");
    assert_eq!(pending.order[0], "200");

    let mut deltas = changed(vec![thread("100", "An", vec![])], &["100"]);
    deltas.absorb(changed(vec![thread("200", "Bình", vec![])], &["200", "100"]));
    assert!(!deltas.full);
    assert_eq!(list_order(&deltas.threads), ["100", "200"]);
    deltas.absorb(PersistBatch::full("123456789".into(), 7, vec![thread("300", "Chi", vec![])]));
    assert!(deltas.full);
    // P2: a whole-list batch no longer carries every message, so the threads only the earlier
    // batches had are kept (written before the later list) instead of being dropped.
    assert_eq!(list_order(&deltas.threads), ["100", "200", "300"]);
    assert_eq!(deltas.order, ["300"]);

    let other = PersistBatch::full("123456789".into(), 8, vec![]);
    assert!(!deltas.same_account(&other));
}

#[test]
fn the_thread_list_waits_for_a_full_batch_then_follows_changes() {
    let mut cache = SummaryCache::default();
    let order: Vec<String> = ["100", "200"].iter().map(|id| id.to_string()).collect();
    let early = cache.update("123456789", 7, false, vec![thread("100", "An", vec![])], &order);
    assert!(early.is_none(), "a changed-only batch cannot write an incomplete list");

    let all = vec![
        thread("100", "An", vec![message("1001", "chào", 10)]),
        thread("200", "Bình", vec![message("2001", "ok", 20)]),
        thread("0", "bỏ qua", vec![]),
    ];
    let list = cache.update("123456789", 7, true, all, &order).expect("full list");
    assert_eq!(list_order(&list), ["100", "200"]);
    assert!(list.iter().all(|t| t.messages.is_empty()));
    assert_eq!(list[0].preview, "chào");

    let moved: Vec<String> = ["200", "100"].iter().map(|id| id.to_string()).collect();
    let update = vec![thread("200", "Bình", vec![message("2002", "mới", 21)])];
    let list = cache.update("123456789", 7, false, update, &moved).expect("list");
    assert_eq!(list_order(&list), ["200", "100"]);
    assert_eq!(list[0].presentation.last_message_id, "2002");

    let dropped = vec!["100".to_string()];
    let list = cache.update("123456789", 7, false, vec![], &dropped).expect("list");
    assert_eq!(list_order(&list), ["100"]);
    let back = cache.update("123456789", 7, false, vec![], &moved);
    assert!(back.is_none(), "a removed thread is forgotten until it is sent again");

    let switched = cache.update("123456789", 8, false, vec![], &dropped);
    assert!(switched.is_none(), "a new epoch starts from nothing");
}
