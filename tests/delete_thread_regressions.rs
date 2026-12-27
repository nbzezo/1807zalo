//! T10a: deleting a conversation is atomic, ordered after queued writes, reports its result
//! honestly and only asks the server after the local delete succeeded. SQLite `:memory:`; the
//! GUI/worker wiring is covered by source scans (no network).

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::{apply_to_store, drain, DeleteJob, PersistBatch, PersistJob};
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::thread_delete::{
    after_local, deleted_toast, fold_incoming, local_fail_text, order_with_pending, plan_removal, restore_position, server_outcome,
    AfterLocal, Removal, CONFIRM_TEXT, SERVER_FAIL_TEXT,
};

fn store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn stored(id: &str, thread: &str, text: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: "s_id".into(),
        sender_name: "S".into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: false,
        raw_json: "{}".into(),
    }
}

fn count(store: &MessageStore, table: &str, thread: &str) -> i64 {
    store
        .conn
        .query_row(&format!("SELECT COUNT(*) FROM {table} WHERE thread_id = ?1"), [thread], |r| r.get(0))
        .unwrap()
}

fn thread(id: &str, text: &str) -> Thread {
    Thread {
        id: id.into(),
        name: format!("Tên {id}"),
        messages: vec![ChatMessage {
            id: format!("{id}-m1"),
            sender: "s_id".into(),
            text: text.into(),
            ts: 1_700_000_000_000,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn delete_thread_is_atomic_and_reports_failure() {
    let mut db = store();
    db.upsert_message(&stored("1", "T", "tin cần giữ", 1)).unwrap();
    db.add_group_watch("T", "khẩn").unwrap();
    db.conn
        .execute_batch("CREATE TRIGGER fail_watch_delete BEFORE DELETE ON group_watch BEGIN SELECT RAISE(ABORT, 'injected failure'); END;")
        .unwrap();
    assert!(db.delete_thread("T").is_err(), "a failing step is reported");
    assert_eq!(count(&db, "messages", "T"), 1, "a failing step rolls back the earlier deletes");
    assert_eq!(count(&db, "group_watch", "T"), 1);
}

#[test]
fn delete_thread_leaves_other_threads_and_search_clean() {
    let mut db = store();
    db.upsert_message(&stored("1", "T", "hẹn gặp ở bến cảng", 1)).unwrap();
    db.upsert_message(&stored("2", "U", "hẹn gặp ở bến xe", 2)).unwrap();
    db.add_group_watch("T", "cảng").unwrap();
    let fts_rows = |db: &MessageStore| -> i64 {
        db.conn
            .query_row("SELECT COUNT(*) FROM messages_fts WHERE messages_fts MATCH 'cang'", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(fts_rows(&db), 1);
    db.delete_thread("T").unwrap();
    assert_eq!(fts_rows(&db), 0, "no orphaned index rows for the deleted conversation");
    assert_eq!(count(&db, "messages", "T"), 0);
    assert_eq!(count(&db, "group_watch", "T"), 0);
    assert_eq!(count(&db, "messages", "U"), 1, "the other conversation is untouched");
    let hits = db.search_messages("hen gap", 10).unwrap();
    assert!(hits.iter().all(|m| m.thread_id != "T"), "search no longer finds the deleted conversation");
    assert!(hits.iter().any(|m| m.thread_id == "U"));
}

fn job(thread_id: &str) -> PersistJob {
    PersistJob::Delete(DeleteJob {
        origin: AccountStamp::new("111", 1),
        op_id: 7,
        thread_id: thread_id.into(),
        is_group: false,
        order: vec!["U".into()],
        held: Default::default(),
    })
}

fn write(threads: Vec<Thread>) -> PersistJob {
    PersistJob::Write(PersistBatch::changed("111".into(), 1, threads, vec!["U".into()]))
}

#[test]
fn queued_write_before_delete_cannot_bring_the_thread_back() {
    let mut db = store();
    for j in [write(vec![thread("T", "cũ"), thread("U", "khác")]), job("T")] {
        apply_to_store(&mut db, &j).unwrap();
    }
    assert_eq!(count(&db, "messages", "T"), 0);
    assert_eq!(count(&db, "threads", "T"), 0);
    assert_eq!(count(&db, "messages", "U"), 1);
}

#[test]
fn write_after_delete_does_not_contain_the_thread() {
    let mut db = store();
    apply_to_store(&mut db, &write(vec![thread("T", "cũ")])).unwrap();
    for j in [job("T"), write(vec![thread("U", "khác")])] {
        apply_to_store(&mut db, &j).unwrap();
    }
    assert_eq!(count(&db, "messages", "T"), 0);
    assert_eq!(count(&db, "threads", "T"), 0);
    assert_eq!(count(&db, "messages", "U"), 1);
}

#[test]
fn removal_keeps_the_open_conversation_by_id() {
    let ids = ["a", "b", "c", "d"];
    let none: [&str; 0] = [];
    assert_eq!(plan_removal(ids, &none, 2, "a"), Some(Removal { pos: 0, selected: 1, was_open: false }), "row above");
    assert_eq!(plan_removal(ids, &none, 1, "d"), Some(Removal { pos: 3, selected: 1, was_open: false }), "row below");
    assert_eq!(plan_removal(ids, &none, 1, "b"), Some(Removal { pos: 1, selected: 1, was_open: true }), "open row: next takes its place");
    assert_eq!(plan_removal(ids, &none, 3, "d"), Some(Removal { pos: 3, selected: 2, was_open: true }), "open last row: new last");
    assert_eq!(plan_removal(["a"], &none, 0, "a"), Some(Removal { pos: 0, selected: 0, was_open: true }), "only row");
    assert_eq!(plan_removal(ids, &none, 1, "zz"), None, "unknown id removes nothing (no index fallback)");
}

#[test]
fn deleting_the_open_conversation_opens_its_visible_neighbour() {
    let ids = ["a", "b", "c", "d", "e"];
    // Sidebar shows d, b, e (sorted and filtered): deleting open b opens e, the row below it.
    let visible = ["d", "b", "e"];
    assert_eq!(plan_removal(ids, &visible, 1, "b"), Some(Removal { pos: 1, selected: 3, was_open: true }));
    // The last visible row falls back to the visible row above it.
    assert_eq!(plan_removal(ids, &visible, 4, "e"), Some(Removal { pos: 4, selected: 1, was_open: true }));
    // A conversation hidden from the sidebar falls back to list order.
    assert_eq!(plan_removal(ids, &visible, 2, "c"), Some(Removal { pos: 2, selected: 2, was_open: true }));
    assert_eq!(restore_position(&["a", "b"], &[], "z", 3), 2, "old index, clamped");
}

fn kinds(jobs: Vec<PersistJob>) -> (Vec<String>, impl FnMut() -> Option<PersistJob>) {
    let mut rest = jobs.into_iter();
    (Vec::new(), move || rest.next())
}

fn label(job: &PersistJob) -> String {
    match job {
        PersistJob::Write(b) => format!("write:{}:{}", b.uin, b.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join("+")),
        PersistJob::Delete(d) => format!("delete:{}", d.thread_id),
        PersistJob::Clear(c) => format!("clear:{}", c.thread_id),
    }
}

fn batch(uin: &str, ids: &[&str]) -> PersistJob {
    PersistJob::Write(PersistBatch::changed(uin.into(), 1, ids.iter().map(|id| thread(id, "x")).collect(), Vec::new()))
}

#[test]
fn queue_flushes_earlier_writes_before_a_delete_and_keeps_order() {
    let (mut ran, next) = kinds(vec![batch("111", &["U"]), job("T"), job("V"), batch("111", &["U"]), batch("222", &["W"])]);
    drain(batch("111", &["T"]), next, |j| ran.push(label(&j)));
    assert_eq!(
        ran,
        ["write:111:T+U", "delete:T", "delete:V", "write:111:U", "write:222:W"],
        "merged writes land before the delete; consecutive deletes and account boundaries kept"
    );
}

#[test]
fn queue_driven_by_drain_cannot_resurrect_a_deleted_thread() {
    let mut db = store();
    let (_, next) = kinds(vec![job("T"), batch("111", &["U"])]);
    let mut errors = Vec::new();
    drain(batch("111", &["T"]), next, |j| {
        if let Err(e) = apply_to_store(&mut db, &j) {
            errors.push(e.to_string());
        }
    });
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(count(&db, "messages", "T"), 0);
    assert_eq!(count(&db, "threads", "T"), 0);
    assert_eq!(count(&db, "messages", "U"), 1);
}

#[test]
fn overlapping_failed_deletes_come_back_in_their_places() {
    let original = ["A", "B", "C"];
    for first in original {
        for second in original.iter().copied().filter(|s| *s != first) {
            // Delete `first`, then `second`; record the order each one saw.
            let mut list: Vec<&str> = original.to_vec();
            let before_first = list.clone();
            let pos_first = list.iter().position(|x| *x == first).unwrap();
            list.remove(pos_first);
            let before_second = order_with_pending(&list, &[(first, &before_first, pos_first)]);
            let before_second: Vec<&str> = before_second.iter().map(String::as_str).collect();
            let pos_second = list.iter().position(|x| *x == second).unwrap();
            list.remove(pos_second);
            let removed = list.clone();
            for restore_first_first in [true, false] {
                let mut now = removed.clone();
                let jobs = [(first, before_first.as_slice(), pos_first), (second, before_second.as_slice(), pos_second)];
                let order: Vec<_> = if restore_first_first { jobs.to_vec() } else { jobs.iter().rev().cloned().collect() };
                for (id, before, pos) in order {
                    let at = restore_position(&now, before, id, pos);
                    now.insert(at, id);
                }
                assert_eq!(now, original, "delete {first} then {second}, restore first-first={restore_first_first}");
            }
        }
    }
}

#[test]
fn messages_arriving_during_a_pending_delete_are_kept_for_rollback() {
    let mut held = thread("T", "cũ");
    let mut incoming = thread("T", "cũ");
    incoming.messages.push(ChatMessage { id: "T-m2".into(), text: "mới".into(), ts: 1_700_000_100_000, ..Default::default() });
    incoming.preview = "mới".into();
    fold_incoming(&mut held, incoming);
    assert_eq!(held.messages.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["T-m1", "T-m2"], "no duplicate, new one kept");
    assert_eq!(held.preview, "mới");
    let before = held.messages.len();
    fold_incoming(&mut held, thread("T", "cũ"));
    assert_eq!(held.messages.len(), before, "a copy with nothing new changes nothing");

    // An incoming copy with default metadata does not clear the held conversation's settings.
    let mut held = thread("T", "cũ");
    held.presentation.muted = true;
    held.presentation.hidden = true;
    held.unread.last_seen_id = Some("T-m1".into());
    let mut incoming = Thread { id: "T".into(), ..Default::default() };
    incoming.messages.push(ChatMessage { id: "T-m3".into(), text: "tiếp".into(), ts: 1_700_000_200_000, ..Default::default() });
    fold_incoming(&mut held, incoming);
    assert!(held.presentation.muted && held.presentation.hidden, "settings kept");
    assert_eq!(held.unread.last_seen_id.as_deref(), Some("T-m1"), "read position kept");
    assert!(held.messages.iter().any(|m| m.id == "T-m3"));
}

#[test]
fn a_failed_step_before_commit_rolls_the_whole_delete_back() {
    let mut db = store();
    db.upsert_message(&stored("1", "T", "giữ lại", 1)).unwrap();
    db.add_group_watch("T", "khẩn").unwrap();
    db.conn
        .execute("INSERT INTO group_notes (thread_id, note, updated_at) VALUES ('T', 'ghi chú', 1)", [])
        .unwrap();
    db.upsert_thread(&zalo_rust::store::StoredThread { thread_id: "T".into(), name: "Tên".into(), ..Default::default() })
        .unwrap();
    let threads_before = count(&db, "threads", "T");
    assert_eq!(threads_before, 1);
    let err = db.delete_thread_then("T", || anyhow::bail!("thread list not writable"));
    assert!(err.is_err());
    for (table, n) in [("messages", 1), ("group_watch", 1), ("group_notes", 1), ("threads", threads_before)] {
        assert_eq!(count(&db, table, "T"), n, "{table} intact after a failed list rewrite");
    }
}

#[test]
fn server_is_called_only_after_a_successful_local_delete() {
    assert_eq!(after_local(&Ok(0)), AfterLocal::DeleteOnServer(0));
    assert_eq!(after_local(&Ok(2)), AfterLocal::DeleteOnServer(2));
    assert_eq!(
        after_local(&Err("disk full".into())),
        AfterLocal::RestoreAndReport(local_fail_text("disk full"))
    );
    assert_eq!(local_fail_text("x"), "Không xoá được dữ liệu cuộc trò chuyện trên máy: x");
    assert_eq!(deleted_toast("Lan"), "Đã xoá hội thoại \"Lan\"");
}

#[test]
fn server_outcome_needs_an_explicit_success() {
    assert_eq!(server_outcome(&Ok(serde_json::json!({"error_code": 0}))), Ok(()));
    assert!(server_outcome(&Ok(serde_json::json!({"error_code": 114}))).is_err());
    assert!(server_outcome(&Ok(serde_json::json!({"data": {}}))).is_err(), "unrecognised reply");
    assert_eq!(server_outcome(&Err("lỗi kết nối: <html>".into())), Err("transport error".to_string()), "fixed English category for the log");
    assert_eq!(server_outcome(&Ok(serde_json::json!({"error_code": 114}))), Err("server error 114".to_string()));
    assert!(SERVER_FAIL_TEXT.starts_with("Đã xoá trên máy này, nhưng chưa xoá được trên tài khoản Zalo."));
    assert!(CONFIRM_TEXT.contains("chỉ phía bạn; người kia vẫn giữ tin nhắn"));
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a..].find(end).map(|b| a + b).unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn store_delete_runs_in_one_transaction_without_ignored_errors() {
    let store = src("src/store.rs");
    let then = between(&store, "fn delete_thread_marked_then(", "\n    }\n");
    assert!(
        then.contains("transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;")
            && then.contains("Self::delete_thread_rows(&tx, thread_id)?;\n        if with_group_work {\n            Self::delete_group_work(&tx, thread_id)?;\n        }\n        before_commit()?;\n        tx.commit()?;"),
        "history clear / leave group: every delete goes before the callback, in one transaction"
    );
    let body = between(&store, "pub fn delete_conversation_data_marked(", "\n    }\n");
    assert!(
        body.contains("transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;")
            && body.contains("before_commit()?;\n        tx.commit()?;")
    );
    assert!(body.contains("Self::delete_thread_rows(&tx, thread_id)?;\n        Self::delete_group_work(&tx, thread_id)?;"), "the conversation rows go in the same transaction");
    let rows = between(&store, "fn delete_thread_rows(", "\n    }\n");
    let pq = src("src/persist_queue.rs");
    let delete = between(&pq, "pub fn delete(job: &DeleteJob", "\n}\n");
    assert!(
        delete.contains("delete_and_clean_marked(&mut store, &root, uin, &job.thread_id, job.is_group, &job.held, || {")
            && delete.contains("write_thread_list(uin, &list)\n        })?;"),
        "the list is rewritten before the delete commits"
    );
    let model = src("src/app_core/model/removal.rs");
    assert!(model.contains("let order_before = self.order(&screen.data.threads);"), "a new delete records the order including pending ones");
    assert!(model.contains("recorder.cancel();"), "a recording for the deleted conversation is dropped");
    assert!(!body.contains("let _ =") && !rows.contains("let _ =") && !then.contains("let _ ="), "no ignored delete step");
    let work = between(&store, "fn delete_group_work(", "\n    }\n");
    for (rows, table) in [(rows, "messages"), (rows, "threads"), (work, "group_notes"), (work, "group_watch")] {
        assert!(rows.contains(&format!("DELETE FROM {table} WHERE thread_id = ?1")), "scope kept: {table}");
    }
}

/// What the taking out and putting back do is tested in `tests/removal.rs`.
#[test]
fn gui_deletes_locally_first_and_never_by_stale_index() {
    let ws = src("src/gui/workspace.rs");
    let confirm = between(&ws, "fn render_pending_delete_thread_confirm(", "\n    }\n");
    assert!(confirm.contains("removal::DELETE_TITLE") && confirm.contains("asked.about()"), "the confirmation counts the scheduled messages");
    assert!(confirm.contains("if agreed {\n            self.delete_thread(&asked);\n        }"));

    let removal = src("src/gui/removal.rs");
    let delete = between(&removal, "pub(super) fn delete_thread(", "\n    }\n");
    assert!(delete.contains("WorkerCmd::DeleteThreadLocal("));
    assert!(!delete.contains("WorkerCmd::DeleteThread {"), "the server is asked only after the local delete");
    assert!(!delete.contains("std::thread::spawn"), "the delete goes through the persistence queue");
    assert!(!delete.contains("show_toast("), "no success toast before the result");
    let restore = between(&removal, "fn restore_deleted_thread(", "\n    }\n");
    assert!(restore.contains("self.persist_threads_async();"), "the thread-list file is corrected after a rollback");
    let ended = between(&removal, "pub(super) fn finish_delete(", "\n    }\n");
    let failure = between(ended, "DeleteEnd::Failed { held, why }", "\n            }");
    assert!(failure.contains("self.restore_deleted_thread(*held);") && failure.contains("self.show_error_toast(why, None);"));
    let done = between(ended, "DeleteEnd::Done {", "DeleteEnd::Failed");
    assert!(
        done.contains("tx.send(*command).is_ok()") && done.contains("show_error_toast(crate::thread_delete::SERVER_FAIL_TEXT"),
        "a request that was never sent is not reported as success"
    );

    // P8: only the account reset drops pending deletes, by resetting the dialogs group.
    let gui = src("src/gui.rs");
    let reset = between(&gui, "pub(super) fn reset_account_scoped_state(", "\n    }\n");
    assert!(reset.contains("self.acct.dialogs = account_state::OpenDialogsState::default();"));
    let dialogs = src("src/gui/account_state.rs");
    assert!(between(&dialogs, "pub(crate) struct OpenDialogsState {", "\n}").contains(" removals: Removals,"));
    assert!(!between(&gui, "fn lock_now(", "\n    }\n").contains("removals"), "locking the app keeps in-flight deletes");
    let server_failed = between(&gui, "GuiEvent::ThreadServerDeleteFailed { .. } => {", "\n            }");
    assert!(server_failed.contains("show_error_toast(crate::thread_delete::SERVER_FAIL_TEXT"), "the server-failure event shows the warning");
    for event in ["LocalThreadDeleted", "ThreadServerDeleteFailed"] {
        assert!(
            gui.contains(&format!("GuiEvent::{event} {{ ref origin, .. }} if !crate::account_bind::result_applies(origin, &self.user_uin, self.active_account_epoch) => {{}}")),
            "{event} from another account is dropped"
        );
    }
    let hold = between(&gui, "fn admit_batch(", "\n    }\n");
    assert!(hold.contains("self.acct.dialogs.removals.hold(batch);"), "incoming copies of a deleting conversation are held");
}

#[test]
fn worker_reports_local_and_server_results() {
    let w = src("src/app_core/worker.rs");
    assert!(w.contains("std::sync::mpsc::channel::<crate::persist_queue::PersistJob>()"));
    let writer = between(&w, ".name(\"persist-threads\".into())", "while let Some(cmd) = cmd_rx.recv().await");
    assert!(writer.contains("crate::persist_queue::PersistJob::Delete(job)"));
    assert!(writer.contains("crate::persist_queue::delete(&job, summaries)"));
    assert!(writer.contains("GuiEvent::LocalThreadDeleted {"));
    assert!(writer.contains("crate::persist_queue::serve(&persist_rx,"), "the worker runs the tested queue loop");
    let queue = src("src/persist_queue.rs");
    let serve = between(&queue, "pub fn serve(", "\n}\n");
    assert!(serve.contains("drain(\n            first,"), "the queue loop drains in order");
    assert!(!writer.contains("log_error(\"persist_threads::delete\", &e"), "log lines carry fixed English text, not error strings");
    let pq = src("src/persist_queue.rs");
    assert!(!pq.contains("{e:#}"), "no localized error text in delete logs");
    assert!(writer.contains("\"không ghi được dữ liệu trên máy\".to_string()"), "the local error shown to the user is Vietnamese");
    let fallback = between(&pq, "None => {", "\n            }");
    assert!(fallback.contains("stored.retain(|t| t.id != job.thread_id);"), "a cold cache keeps every other listed conversation");
    let gate = between(&w, "fn dropped_send_failure(cmd: &WorkerCmd)", "\n}\n");
    let rejected = between(gate, "WorkerCmd::DeleteThread {", "_ => return None,");
    assert!(rejected.contains("GuiEvent::ThreadServerDeleteFailed {"), "a rejected server delete is reported");
    let arm = between(&w, "WorkerCmd::DeleteThread {\n            origin,", "WorkerCmd::LeaveGroup {");
    assert!(arm.contains("crate::thread_delete::server_outcome("));
    assert_eq!(arm.matches("GuiEvent::ThreadServerDeleteFailed {").count(), 2, "stale account and server failure both report");
    assert!(!arm.contains("SendProgress"));
    assert!(!arm.contains("let _ = crate::chat::delete_conversation("), "the server result is not ignored");
}
