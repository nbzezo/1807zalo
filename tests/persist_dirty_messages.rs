//! P2: thread batches carry only the messages that changed since the last queued write.
//!
//! The GUI keeps a ledger of what it last queued for each message; a batch carries the changed
//! (dirty) ones plus the newest message of each thread, a merged batch keeps every dirty message
//! of the batches it absorbed, a failed write is kept by the writer for the next one, an account
//! switch starts over with a reconciling write, and a periodic reconciling write still carries
//! every message.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::message_model::MessageKind;
use zalo_rust::persist_queue::{
    apply_to_store, drain, PersistBatch, PersistJob, PersistLedger, RetryQueue, RECONCILE_EVERY,
    RECONCILE_EVERY_BATCHES,
};
use zalo_rust::store::{persist_threads, MessageStore};

const UIN: &str = "123456789";

fn message(id: &str, text: &str, ts: i64) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        sender: "5550001".into(),
        text: text.into(),
        ts,
        ..Default::default()
    }
}

fn thread(id: &str, count: usize) -> Thread {
    Thread {
        id: id.into(),
        name: format!("Hội thoại {id}"),
        messages: (0..count)
            .map(|i| message(&format!("{id}{i:04}"), &format!("tin {i}"), 1_700_000_000_000 + i as i64))
            .collect(),
        ..Default::default()
    }
}

fn inbox() -> Vec<Thread> {
    vec![thread("100", 30), thread("200", 30), thread("300", 5)]
}

fn ids(t: &Thread) -> Vec<&str> {
    t.messages.iter().map(|m| m.id.as_str()).collect()
}

fn in_batch<'a>(batch: &'a PersistBatch, id: &str) -> &'a Thread {
    batch.threads.iter().find(|t| t.id == id).expect("thread in batch")
}

fn only(id: &str) -> HashSet<String> {
    HashSet::from([id.to_string()])
}

/// Plan and commit one batch as the GUI does when the worker accepted it.
fn queue(ledger: &mut PersistLedger, epoch: u64, threads: &mut [Thread], changed: Option<&HashSet<String>>, now: Instant) -> PersistBatch {
    let (batch, update) = ledger.plan(UIN, epoch, threads, changed, now).expect("a batch");
    ledger.commit(update);
    batch
}

fn stored_text(store: &MessageStore, thread_id: &str, msg_id: &str) -> Option<String> {
    store
        .messages_for(thread_id, 10_000)
        .unwrap()
        .into_iter()
        .find(|m| m.msg_id == msg_id)
        .map(|m| m.text)
}

#[test]
fn the_first_batch_of_an_account_reconciles_every_message() {
    let ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    let (batch, update) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert!(update.reconcile(), "no ledger yet for this account: write everything");
    assert!(batch.full);
    assert_eq!(batch.threads.len(), 3);
    assert_eq!(in_batch(&batch, "100").messages.len(), 30);
    assert_eq!(in_batch(&batch, "200").messages.len(), 30);
}

#[test]
fn unchanged_messages_are_not_sent_to_the_writer_again() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);

    let (batch, update) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert!(!update.reconcile());
    assert!(!batch.full);
    assert_eq!(batch.threads.len(), 1);
    // Only the newest message rides along (the thread-list summary and `last_ts` read it).
    assert_eq!(ids(in_batch(&batch, "100")), ["1000029"]);

    // A whole-list batch still lists every thread, each without its unchanged history.
    let (batch, update) = ledger.plan(UIN, 1, &mut threads, None, now).expect("batch");
    assert!(!update.reconcile());
    assert!(batch.full, "the thread list stays complete");
    assert_eq!(batch.order, ["100", "200", "300"]);
    assert!(batch.threads.iter().all(|t| t.messages.len() == 1), "{:?}", batch.threads.iter().map(ids).collect::<Vec<_>>());
}

#[test]
fn edited_recalled_vanished_renamed_reacted_and_new_messages_are_sent() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    let mut store = MessageStore::open(":memory:").unwrap();
    persist_threads(&mut store, &queue(&mut ledger, 1, &mut threads, None, now).threads).unwrap();

    let t = &mut threads[0];
    t.messages[1].text = "tin 1 (đã sửa)".into();
    t.messages[1].edited = true;
    t.messages[2].kind = MessageKind::Recall;
    t.messages[2].text = "[Tin nhắn đã thu hồi]".into();
    t.messages[3].link_title = Some("Bài viết".into());
    t.messages[3].link_url = Some("https://example.invalid/a".into());
    assert!(zalo_rust::chat::apply_vanish_expiry(&mut t.messages[3]), "the message vanishes");
    t.messages[4].sender = "Người gửi mới".into();
    t.messages[5].reactions = vec!["/-heart".into()];
    t.messages[6].is_starred = true;
    t.messages.push(message("1009999", "tin mới", 1_700_000_001_000));

    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    let mut sent = ids(in_batch(&batch, "100"));
    sent.sort_unstable();
    assert_eq!(sent, ["1000001", "1000002", "1000003", "1000004", "1000005", "1000006", "1009999"]);

    persist_threads(&mut store, &batch.threads).unwrap();
    assert_eq!(stored_text(&store, "100", "1000001").as_deref(), Some("tin 1 (đã sửa)"));
    let recalled = stored_text(&store, "100", "1000002").unwrap_or_default();
    assert!(recalled.contains("thu hồi") && recalled != "tin 2", "{recalled}");
    assert_eq!(stored_text(&store, "100", "1000003"), Some(threads[0].messages[3].text.clone()));
    assert_eq!(stored_text(&store, "100", "1009999").as_deref(), Some("tin mới"));
}

#[test]
fn a_thread_rename_or_kind_change_sends_all_its_messages() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);
    // The thread name decides how outgoing 1:1 senders are stored ("Tôi").
    threads[1].name = "Tên mới".into();
    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("200")), now).expect("batch");
    assert_eq!(in_batch(&batch, "200").messages.len(), 30);
}

#[test]
fn a_batch_that_never_reached_the_queue_leaves_its_messages_dirty() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);
    threads[0].messages[0].text = "sửa".into();
    let (batch, _not_committed) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert!(ids(in_batch(&batch, "100")).contains(&"1000000"));
    let (again, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert!(ids(in_batch(&again, "100")).contains(&"1000000"), "still dirty after a submit that failed");
}

#[test]
fn a_send_confirmed_under_the_same_id_is_written() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    let mut pending = message("local-echo-1", "đang gửi", 1_699_999_999_000);
    pending.is_outgoing = true;
    pending.delivery = zalo_rust::message_model::DeliveryState::Pending;
    pending.id = "out_1".into();
    threads[2].messages.insert(0, pending);
    queue(&mut ledger, 1, &mut threads, None, now);
    // Confirmed with the same id: it is written now, though nothing else about it changed.
    threads[2].messages[0].delivery = zalo_rust::message_model::DeliveryState::ServerAccepted;
    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("300")), now).expect("batch");
    assert!(ids(in_batch(&batch, "300")).contains(&threads[2].messages[0].id.as_str()));
}

#[test]
fn merged_batches_keep_every_dirty_message() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);

    threads[0].messages[3].text = "sửa lần 1".into();
    let first = queue(&mut ledger, 1, &mut threads, Some(&only("100")), now);
    threads[0].messages[4].text = "sửa lần 2".into();
    let second = queue(&mut ledger, 1, &mut threads, Some(&only("100")), now);
    threads[1].messages[0].text = "sửa ở 200".into();
    let whole = queue(&mut ledger, 1, &mut threads, None, now);
    assert!(!ids(in_batch(&second, "100")).contains(&"1000003"), "already queued with the first batch");

    let mut written = Vec::new();
    drain(
        PersistJob::Write(first),
        {
            let mut rest = vec![PersistJob::Write(second), PersistJob::Write(whole)].into_iter();
            move || rest.next()
        },
        |job| written.push(job),
    );
    assert_eq!(written.len(), 1, "one merged write");
    let PersistJob::Write(merged) = &written[0] else { panic!("a write") };
    assert!(merged.full);
    assert_eq!(merged.tickets, 3);
    let sent = ids(in_batch(merged, "100"));
    assert!(sent.contains(&"1000003") && sent.contains(&"1000004"), "{sent:?}");
    assert!(ids(in_batch(merged, "200")).contains(&"2000000"));

    let mut store = MessageStore::open(":memory:").unwrap();
    apply_to_store(&mut store, &written[0]).unwrap();
    assert_eq!(stored_text(&store, "100", "1000003").as_deref(), Some("sửa lần 1"));
    assert_eq!(stored_text(&store, "100", "1000004").as_deref(), Some("sửa lần 2"));
    assert_eq!(stored_text(&store, "200", "2000000").as_deref(), Some("sửa ở 200"));
}

#[test]
fn a_later_copy_of_a_message_wins_when_batches_merge() {
    let mut earlier = PersistBatch::changed(UIN.into(), 1, vec![thread("100", 2)], vec!["100".into()]);
    let mut newer = thread("100", 0);
    newer.messages.push(message("1000001", "bản mới", 1_700_000_000_001));
    earlier.absorb(PersistBatch::changed(UIN.into(), 1, vec![newer], vec!["100".into()]));
    let t = in_batch(&earlier, "100");
    assert_eq!(t.messages.len(), 2);
    assert_eq!(t.messages.iter().find(|m| m.id == "1000001").map(|m| m.text.as_str()), Some("bản mới"));
}

#[test]
fn a_failed_write_keeps_its_dirty_messages_for_the_next_write() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    let mut store = MessageStore::open(":memory:").unwrap();
    persist_threads(&mut store, &queue(&mut ledger, 1, &mut threads, None, now).threads).unwrap();
    let mut retry = RetryQueue::default();

    threads[0].messages[7].text = "ghi lỗi".into();
    threads[0].messages[7].edited = true;
    let failing = retry.merge(queue(&mut ledger, 1, &mut threads, Some(&only("100")), now), 0);
    store
        .conn
        // A main-schema trigger: cached statements are re-prepared after it (a TEMP one is not seen).
        .execute_batch("CREATE TRIGGER p2_fail BEFORE UPDATE ON messages BEGIN SELECT RAISE(ABORT, 'disk full'); END;")
        .unwrap();
    let job = PersistJob::Write(failing);
    assert!(apply_to_store(&mut store, &job).is_err());
    let PersistJob::Write(failing) = job else { unreachable!() };
    retry.keep(failing, 0);
    assert!(retry.kept().is_some(), "the failed batch is kept");
    assert_eq!(retry.kept().map(|b| b.tickets), Some(0), "its submissions were already settled");
    store.conn.execute_batch("DROP TRIGGER p2_fail;").unwrap();

    threads[1].messages[2].text = "lô sau".into();
    threads[1].messages[2].edited = true;
    let next = queue(&mut ledger, 1, &mut threads, Some(&only("200")), now);
    assert!(next.threads.iter().all(|t| t.id != "100"), "the new batch alone does not carry thread 100");
    let merged = retry.merge(next, 0);
    assert!(retry.kept().is_none());
    assert_eq!(merged.tickets, 1, "only the new submission is settled by this write");
    apply_to_store(&mut store, &PersistJob::Write(merged)).unwrap();
    assert_eq!(stored_text(&store, "100", "1000007").as_deref(), Some("ghi lỗi"));
    assert_eq!(stored_text(&store, "200", "2000002").as_deref(), Some("lô sau"));
}

#[test]
fn a_kept_batch_never_crosses_into_another_account_turn() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);
    threads[0].messages[0].text = "của lượt 1".into();
    let mut retry = RetryQueue::default();
    retry.keep(queue(&mut ledger, 1, &mut threads, Some(&only("100")), now), 0);

    // Same UIN, new activation: the ledger starts over and the kept batch is dropped.
    let (batch, update) = ledger.plan(UIN, 2, &mut threads, Some(&only("200")), now).expect("batch");
    assert!(update.reconcile(), "a new account turn reconciles");
    assert_eq!(in_batch(&batch, "100").messages.len(), 30);
    let merged = retry.merge(batch, 0);
    assert_eq!(merged.epoch, 2);
    assert!(retry.kept().is_none(), "the other turn's batch is dropped, not written");

    // Another account with the same thread ids gets its own reconciling write too.
    ledger.commit(update);
    let (_, other) = ledger.plan("987654321", 2, &mut threads, Some(&only("100")), now).expect("batch");
    assert!(other.reconcile());
}

#[test]
fn a_cleared_or_deleted_conversation_is_forgotten_by_the_ledger_and_the_retry() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, now);
    ledger.forget_thread("100");
    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert_eq!(in_batch(&batch, "100").messages.len(), 30, "messages brought back are written again");

    let mut retry = RetryQueue::default();
    retry.keep(PersistBatch::changed(UIN.into(), 1, vec![thread("100", 2), thread("200", 2)], vec!["100".into(), "200".into()]), 0);
    retry.forget_thread("100");
    let kept = retry.kept().expect("kept");
    assert_eq!(kept.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["200"]);
}

#[test]
fn a_reconciling_write_comes_every_n_batches_and_after_ten_minutes() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let start = Instant::now();
    queue(&mut ledger, 1, &mut threads, None, start);
    for _ in 0..RECONCILE_EVERY_BATCHES {
        let (_, update) = ledger.plan(UIN, 1, &mut threads, None, start).expect("batch");
        assert!(!update.reconcile());
        ledger.commit(update);
    }
    let (batch, update) = ledger.plan(UIN, 1, &mut threads, Some(&only("300")), start).expect("batch");
    assert!(update.reconcile(), "after {RECONCILE_EVERY_BATCHES} batches");
    assert!(batch.full && batch.threads.iter().all(|t| t.messages.len() >= 5));
    ledger.commit(update);

    let (_, update) = ledger.plan(UIN, 1, &mut threads, None, start + RECONCILE_EVERY - Duration::from_secs(1)).expect("batch");
    assert!(!update.reconcile());
    let (_, update) = ledger.plan(UIN, 1, &mut threads, None, start + RECONCILE_EVERY).expect("batch");
    assert!(update.reconcile(), "after {RECONCILE_EVERY:?}");
}

#[test]
fn the_reconciling_write_repairs_rows_the_store_lost() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let start = Instant::now();
    let mut store = MessageStore::open(":memory:").unwrap();
    persist_threads(&mut store, &queue(&mut ledger, 1, &mut threads, None, start).threads).unwrap();
    store.conn.execute("DELETE FROM messages WHERE msg_id = '2000005'", []).unwrap();

    let partial = queue(&mut ledger, 1, &mut threads, None, start);
    persist_threads(&mut store, &partial.threads).unwrap();
    assert_eq!(stored_text(&store, "200", "2000005"), None, "a partial batch does not rewrite unchanged rows");

    let (batch, update) = ledger.plan(UIN, 1, &mut threads, None, start + RECONCILE_EVERY).expect("batch");
    assert!(update.reconcile());
    persist_threads(&mut store, &batch.threads).unwrap();
    assert_eq!(stored_text(&store, "200", "2000005").as_deref(), Some("tin 5"));
}

/// The GUI and the worker use the ledger and the retry the way the tests above assume.
#[test]
fn gui_and_worker_wire_the_ledger_and_the_retry() {
    let gui = std::fs::read_to_string("src/gui.rs").unwrap();
    let arrivals = std::fs::read_to_string("src/app_core/model/arrivals.rs").unwrap();
    let persist = arrivals.split("pub fn save_threads(").nth(1).expect("save fn");
    let plan = persist.find("ledger.plan_now(").expect("the ledger plans the batch");
    let submit = persist.find("submit_persist_batch(batch)").expect("submit");
    let commit = persist.find(".commit(").expect("commit");
    assert!(plan < submit && submit < commit, "fingerprints are remembered only after the queue took the batch");
    assert!(persist.contains("if submit_persist_batch(batch)"));
    let planned = gui.split("fn persist_planned(").nth(1).expect("persist fn");
    assert!(planned[..500].contains("arrivals::save_threads(&mut self.persist_ledger,"));

    let reset = gui.split("fn reset_account_scoped_state").nth(1).expect("reset");
    assert!(reset[..reset.find("\n    }\n").unwrap_or(reset.len())].contains("persist_ledger.reset()"));
    let removal = std::fs::read_to_string("src/gui/removal.rs").unwrap();
    let clear = removal.split("fn send_clear_job").nth(1).expect("send_clear_job");
    assert!(clear[..clear.find("\n    }\n").unwrap_or(clear.len())].contains("persist_ledger.forget_thread("));
    let delete = removal.split("fn delete_thread(").nth(1).expect("delete_thread");
    let sent = delete.find("WorkerCmd::DeleteThreadLocal(job)").expect("delete send");
    assert!(delete[..sent].contains("persist_ledger.forget_thread("));

    let w = std::fs::read_to_string("src/app_core/worker.rs").unwrap();
    let writer = w.split("crate::persist_queue::PersistJob::Write(batch) => {").nth(1).expect("writer");
    let writer = writer.split("crate::persist_queue::PersistJob::Clear(job) => {").next().expect("writer body");
    assert!(writer.contains("retry.merge(batch, generation)") && writer.contains("retry.keep(failed, generation)") && writer.contains("wipe_gen_persist.load("));
    let rest = w.split("crate::persist_queue::PersistJob::Clear(job) => {").nth(1).expect("clear");
    assert!(rest[..600].contains("retry.forget_thread(&job.thread_id)"));
    let del = rest.split("crate::persist_queue::PersistJob::Delete(job) => {").nth(1).expect("delete");
    assert!(del[..600].contains("retry.forget_thread(&job.thread_id)"));
}

#[test]
fn a_kept_batch_is_dropped_after_local_data_is_wiped() {
    let mut retry = RetryQueue::default();
    retry.keep(PersistBatch::changed(UIN.into(), 1, vec![thread("100", 2)], vec!["100".into()]), 4);
    let next = retry.merge(PersistBatch::changed(UIN.into(), 1, vec![thread("200", 1)], vec!["200".into()]), 5);
    assert!(retry.kept().is_none());
    assert!(next.threads.iter().all(|t| t.id == "200"), "wiped messages are not written back");
}

#[test]
fn a_batch_that_keeps_failing_is_dropped_after_the_retry_limit() {
    let mut retry = RetryQueue::default();
    let batch = || PersistBatch::changed(UIN.into(), 1, vec![thread("100", 1)], vec!["100".into()]);
    for _ in 1..zalo_rust::persist_queue::RETRY_LIMIT {
        let merged = retry.merge(batch(), 0);
        retry.keep(merged, 0);
        assert!(retry.kept().is_some());
    }
    let merged = retry.merge(batch(), 0);
    retry.keep(merged, 0);
    assert!(retry.kept().is_none(), "a batch that cannot be written no longer holds back later ones");
    // A success starts the count over.
    for _ in 1..zalo_rust::persist_queue::RETRY_LIMIT {
        let merged = retry.merge(batch(), 0);
        retry.keep(merged, 0);
    }
    drop(retry.merge(batch(), 0));
    retry.written();
    retry.keep(batch(), 0);
    assert!(retry.kept().is_some(), "the failures before the success do not count");
}

#[test]
fn copies_sharing_one_row_are_sent_together_in_list_order() {
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    let now = Instant::now();
    let mut copy = threads[0].messages[2].clone();
    copy.text = "bản sau".into();
    threads[0].messages.insert(10, copy);
    queue(&mut ledger, 1, &mut threads, None, now);
    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    let sent: Vec<&str> = in_batch(&batch, "100").messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(sent, ["tin 2", "bản sau", "tin 29"], "the last copy is written last, as in a full write");
}

#[test]
fn a_whole_list_batch_is_written_after_the_threads_only_the_earlier_batch_had() {
    let mut earlier = PersistBatch::changed(UIN.into(), 1, vec![thread("g123", 1)], vec!["g123".into()]);
    let mut renamed = thread("123", 1);
    renamed.messages[0].id = "g1230000".into();
    renamed.messages[0].text = "đã thu hồi".into();
    earlier.absorb(PersistBatch::full(UIN.into(), 1, vec![renamed]));
    let order: Vec<&str> = earlier.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(order, ["g123", "123"], "the later copy is written last and wins");
}

/// Every serialized field of a message is part of its fingerprint: changing any one of them
/// sends the message again.
#[test]
fn a_change_to_any_serialized_field_marks_the_message_dirty() {
    type Change = (&'static str, fn(&mut ChatMessage));
    let changes: &[Change] = &[
        ("kind", |m| m.kind = MessageKind::Photo),
        ("wire_ref", |m| m.wire_ref.server_id = Some(serde_json::json!("9"))),
        ("unread_policy", |m| m.unread_policy.params_ext_present = true),
        ("delivery", |m| m.delivery = zalo_rust::message_model::DeliveryState::Read),
        ("sender", |m| m.sender = "khác".into()),
        ("text", |m| m.text = "khác".into()),
        ("time", |m| m.time = "10:00".into()),
        ("is_outgoing", |m| m.is_outgoing = true),
        ("ts", |m| m.ts += 1),
        ("sticker_id", |m| m.sticker_id = Some(1)),
        ("sticker_cate_id", |m| m.sticker_cate_id = Some(1)),
        ("sticker_type", |m| m.sticker_type = Some(1)),
        ("reply_to_id", |m| m.reply_to_id = Some("1".into())),
        ("reply_to_sender", |m| m.reply_to_sender = Some("a".into())),
        ("reply_to_text", |m| m.reply_to_text = Some("a".into())),
        ("reply_to_thumb", |m| m.reply_to_thumb = Some("a".into())),
        ("reactions", |m| m.reactions.push("/-heart".into())),
        ("reaction_summaries", |m| m.reaction_summaries.push(Default::default())),
        ("reaction_summaries.count", |m| m.reaction_summaries = vec![zalo_rust::reactions::ReactionSummary { count: 2, ..Default::default() }]),
        ("reaction_snapshot", |m| m.reaction_snapshot = true),
        ("reaction_authoritative_snapshot", |m| m.reaction_authoritative_snapshot = true),
        ("reaction_snapshot_provenance", |m| m.reaction_snapshot_provenance.captured_at_ms = 5),
        ("reaction_versions", |m| {
            m.reaction_versions.insert("u".into(), Default::default());
        }),
        ("client_message_id", |m| m.client_message_id = "c1".into()),
        ("is_pinned", |m| m.is_pinned = true),
        ("board_topic_id", |m| m.board_topic_id = "t".into()),
        ("is_starred", |m| m.is_starred = true),
        ("link_url", |m| m.link_url = Some("u".into())),
        ("link_title", |m| m.link_title = Some("u".into())),
        ("link_desc", |m| m.link_desc = Some("u".into())),
        ("link_thumb", |m| m.link_thumb = Some("u".into())),
        ("photo_original_url", |m| m.photo_original_url = Some("u".into())),
        ("link_src", |m| m.link_src = Some("u".into())),
        ("location", |m| m.location = serde_json::from_value(serde_json::json!({"lat": 1.0, "lon": 2.0})).unwrap()),
        ("oa_card", |m| m.oa_card = Some(Default::default())),
        ("history_source", |m| m.history_source = Some(serde_json::json!({"a": 1}))),
        ("backup_media_ref", |m| m.backup_media_ref = Some("r".into())),
        ("backup_local_id", |m| m.backup_local_id = Some("b".into())),
        ("resolved_mention_uids", |m| {
            m.resolved_mention_uids.insert("@a".into(), "1".into());
        }),
        ("media_group", |m| m.media_group = Some(Default::default())),
        ("media_size", |m| m.media_size = Some([1, 2])),
        ("edited", |m| m.edited = true),
    ];
    let now = Instant::now();
    for (field, change) in changes {
        let mut ledger = PersistLedger::default();
        let mut threads = inbox();
        queue(&mut ledger, 1, &mut threads, None, now);
        change(&mut threads[0].messages[5]);
        let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
        let sent = in_batch(&batch, "100").messages.len();
        assert_eq!(sent, 2, "a change to `{field}` is sent");
    }
    // Nested values: a change from one present value to another is seen, not only presence.
    let nested: &[Change] = &[
        ("wire_ref", |m| m.wire_ref.server_id = Some(serde_json::json!("10"))),
        ("unread_policy", |m| m.unread_policy.count_unread = Some(serde_json::json!(1))),
        ("reaction_summaries", |m| m.reaction_summaries[0].count = 2),
        ("reaction_versions", |m| {
            if let Some(v) = m.reaction_versions.get_mut("u") {
                v.ts = 2;
            }
        }),
        ("reaction_snapshot_provenance", |m| m.reaction_snapshot_provenance.captured_at_ms = 6),
        ("location", |m| {
            if let Some(l) = m.location.as_mut() {
                l.lat = 3.0;
            }
        }),
        ("oa_card", |m| {
            if let Some(c) = m.oa_card.as_mut() {
                c.title = Some("thẻ".into());
            }
        }),
        ("history_source", |m| m.history_source = Some(serde_json::json!({"a": 2}))),
        ("media_group", |m| {
            if let Some(g) = m.media_group.as_mut() {
                g.index = 1;
            }
        }),
    ];
    let present = |m: &mut ChatMessage| {
        m.wire_ref.server_id = Some(serde_json::json!("9"));
        m.unread_policy.params_ext_present = true;
        m.reaction_summaries = vec![zalo_rust::reactions::ReactionSummary { count: 1, ..Default::default() }];
        m.reaction_versions.insert("u".into(), zalo_rust::reactions::ReactionVersion { ts: 1, ..Default::default() });
        m.reaction_snapshot_provenance.captured_at_ms = 5;
        m.location = serde_json::from_value(serde_json::json!({"lat": 1.0, "lon": 2.0})).unwrap();
        m.oa_card = Some(Default::default());
        m.history_source = Some(serde_json::json!({"a": 1}));
        m.media_group = Some(Default::default());
    };
    for (field, change) in nested {
        let mut ledger = PersistLedger::default();
        let mut threads = inbox();
        present(&mut threads[0].messages[5]);
        queue(&mut ledger, 1, &mut threads, None, now);
        change(&mut threads[0].messages[5]);
        let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
        assert_eq!(in_batch(&batch, "100").messages.len(), 2, "a change inside `{field}` is sent");
    }
    // Fields that are never stored do not resend the message.
    let mut ledger = PersistLedger::default();
    let mut threads = inbox();
    queue(&mut ledger, 1, &mut threads, None, now);
    threads[0].messages[5].translation = Some("bản dịch".into());
    threads[0].messages[5].reaction_snapshot_fresh = true;
    let (batch, _) = ledger.plan(UIN, 1, &mut threads, Some(&only("100")), now).expect("batch");
    assert_eq!(in_batch(&batch, "100").messages.len(), 1);
}
