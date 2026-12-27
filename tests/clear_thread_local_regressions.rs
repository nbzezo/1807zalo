//! F-T10a-4: clearing a conversation's history and leaving a group delete local data through
//! the thread-persistence queue and report the real result. SQLite `:memory:`; GUI and worker
//! wiring by source scans; no network.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::persist_queue::{apply_to_store, clear, drain, ClearJob, ClearKind, PersistBatch, PersistJob};
use zalo_rust::store::{MessageStore, StoredMessage};
use zalo_rust::thread_delete::{clear_fail_text, leave_local_fail_text, restore_cleared_messages};

fn stored(id: &str, thread: &str) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: "s".into(),
        sender_name: "S".into(),
        text: format!("tin {id}"),
        msg_type: "webchat".into(),
        ts: 1,
        is_outgoing: false,
        raw_json: "{}".into(),
    }
}

fn count(db: &MessageStore, thread: &str) -> i64 {
    db.conn
        .query_row("SELECT COUNT(*) FROM messages WHERE thread_id = ?1", [thread], |r| r.get(0))
        .unwrap()
}

fn clear_job(thread_id: &str, kind: ClearKind) -> PersistJob {
    PersistJob::Clear(ClearJob { origin: AccountStamp::new("111", 1), op_id: 3, thread_id: thread_id.into(), kind, is_group: false, held: Default::default() })
}

fn msg(id: &str) -> ChatMessage {
    ChatMessage { id: id.into(), text: format!("tin {id}"), ts: 1_700_000_000_000, ..Default::default() }
}

fn thread(id: &str) -> Thread {
    Thread { id: id.into(), name: format!("Tên {id}"), messages: vec![msg(&format!("{id}-m1"))], ..Default::default() }
}

fn write(ids: &[&str]) -> PersistJob {
    PersistJob::Write(PersistBatch::changed("111".into(), 1, ids.iter().map(|id| thread(id)).collect(), Vec::new()))
}

fn label(job: &PersistJob) -> String {
    match job {
        PersistJob::Write(b) => format!("write:{}", b.threads.iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join("+")),
        PersistJob::Delete(d) => format!("delete:{}", d.thread_id),
        PersistJob::Clear(c) => format!("clear:{}", c.thread_id),
    }
}

#[test]
fn a_clear_runs_after_the_writes_queued_before_it_and_before_later_ones() {
    let mut rest = vec![write(&["U"]), clear_job("T", ClearKind::History), write(&["T"])].into_iter();
    let mut ran = Vec::new();
    drain(write(&["T"]), || rest.next(), |j| ran.push(label(&j)));
    assert_eq!(ran, ["write:T+U", "clear:T", "write:T"]);
}

#[test]
fn a_queued_write_cannot_bring_cleared_messages_back() {
    let mut db = MessageStore::open(":memory:").unwrap();
    for j in [write(&["T", "U"]), clear_job("T", ClearKind::LeftGroup)] {
        apply_to_store(&mut db, &j).unwrap();
    }
    assert_eq!(count(&db, "T"), 0);
    assert_eq!(count(&db, "U"), 1, "other conversation untouched");
}

#[test]
fn a_failing_clear_is_reported_and_rolled_back() {
    let mut db = MessageStore::open(":memory:").unwrap();
    db.upsert_message(&stored("1", "T")).unwrap();
    db.add_group_watch("T", "khẩn").unwrap();
    db.conn
        .execute_batch("CREATE TRIGGER fail_watch BEFORE DELETE ON group_watch BEGIN SELECT RAISE(ABORT, 'injected'); END;")
        .unwrap();
    assert!(apply_to_store(&mut db, &clear_job("T", ClearKind::LeftGroup)).is_err());
    assert_eq!(count(&db, "T"), 1);
}

#[test]
fn clearing_the_history_keeps_the_group_note_and_the_watched_words() {
    let mut db = MessageStore::open(":memory:").unwrap();
    db.upsert_message(&stored("1", "T")).unwrap();
    db.add_group_watch("T", "khẩn").unwrap();
    db.set_group_note("T", "họp thứ hai", 1).unwrap();
    apply_to_store(&mut db, &clear_job("T", ClearKind::History)).unwrap();
    assert_eq!(count(&db, "T"), 0);
    assert_eq!((db.get_group_note("T"), db.list_group_watch("T")), ("họp thứ hai".into(), vec!["khẩn".into()]));
    apply_to_store(&mut db, &clear_job("T", ClearKind::LeftGroup)).unwrap();
    assert!(db.get_group_note("T").is_empty() && db.list_group_watch("T").is_empty());
}

#[test]
fn clear_refuses_an_unsafe_account() {
    let job = ClearJob { origin: AccountStamp::new("../x", 1), op_id: 1, thread_id: "T".into(), kind: ClearKind::History, is_group: false, held: Default::default() };
    assert!(clear(&job).is_err());
    let empty = ClearJob { origin: AccountStamp::new("", 1), ..job };
    assert!(clear(&empty).is_err());
}

#[test]
fn a_failed_clear_puts_old_messages_back_with_new_ones_after() {
    let mut now = vec![msg("new"), msg("b")];
    let arrived = restore_cleared_messages(&mut now, vec![msg("a"), msg("b")]);
    let ids: Vec<&str> = now.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "new"], "old first, no duplicate, new kept");
    assert!(arrived);
    let mut empty = Vec::new();
    assert!(!restore_cleared_messages(&mut empty, vec![msg("a")]));
    assert_eq!(empty.len(), 1);
}

#[test]
fn failure_texts_are_vietnamese_and_name_the_cause() {
    assert_eq!(clear_fail_text("ổ đĩa đầy"), "Không xoá được lịch sử trò chuyện trên máy: ổ đĩa đầy");
    assert_eq!(leave_local_fail_text("ổ đĩa đầy"), "Không xoá được dữ liệu nhóm trên máy: ổ đĩa đầy");
}

// ── wiring (source scans) ──────────────────────────────────────────────

fn src(path: &str) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

fn after<'a>(s: &'a str, start: &str, len: usize) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    &s[i..(i + len).min(s.len())]
}

#[test]
fn the_gui_no_longer_deletes_in_a_detached_thread() {
    let ws = src("src/gui/workspace.rs");
    assert!(!ws.contains("store.delete_thread("), "no direct delete_thread from the GUI");
    assert!(ws.contains("self.clear_history(&asked.thread_id);") && ws.contains("self.leave_group(&asked);"));
    let removal = src("src/gui/removal.rs");
    assert_eq!(removal.matches("self.send_clear_job(").count(), 2, "history clear and leave group");
    let ask = after(&removal, "pub(super) fn leave_group(", 5000);
    let ask = &ask[..ask.find("\n    }\n").expect("end of fn")];
    assert!(ask.contains("WorkerCmd::LeaveGroup {") && !ask.contains("drop_left_group"));
    let answer = after(&removal, "pub(super) fn group_left(", 300);
    assert!(answer.contains("if success {\n            self.drop_left_group(group_id);"), "deleted once the server agreed");
}

#[test]
fn results_are_filtered_reported_and_restored() {
    let gui = src("src/gui.rs");
    assert!(gui.contains("GuiEvent::LocalThreadCleared { ref origin, .. } if !crate::account_bind::result_applies("));
    let event = after(&gui, "GuiEvent::LocalThreadCleared { origin: _, op_id, kind: _, result, tombstone } => {", 250);
    assert!(event.contains("self.finish_clear(op_id, result)"));
    let removal = src("src/gui/removal.rs");
    let send = after(&removal, "fn send_clear_job(", 600);
    assert!(send.contains("WorkerCmd::ClearThreadLocal("));
    assert!(send.contains("is_some_and(|tx| tx.send("), "a job that cannot reach the worker fails at once");
    let reset = after(&gui, "fn reset_account_scoped_state(", 12000);
    let reset = &reset[..reset.find("\n    }\n").expect("end of fn")];
    // P8: pending clears belong to the dialogs group, reset as a whole by its Default.
    assert!(reset.contains("self.acct.dialogs = account_state::OpenDialogsState::default();"));
    let state = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui/account_state.rs")).expect("account_state.rs");
    let dialogs = &state[state.find("pub(crate) struct OpenDialogsState {").expect("dialogs group")..];
    assert!(dialogs[..dialogs.find("\n}").expect("end")].contains(" removals: Removals,"));
}

#[test]
fn the_persist_thread_checks_the_account_and_reports_every_clear() {
    let w = src("src/app_core/worker.rs");
    let arm = after(&w, "crate::persist_queue::PersistJob::Clear(job) => {", 1700);
    assert!(arm.contains("job.origin == crate::account_manager::active_stamp()"));
    assert!(arm.contains("crate::persist_queue::clear(&job)"));
    assert!(arm.contains("GuiEvent::LocalThreadCleared {"));
    let cmd = after(&w, "WorkerCmd::ClearThreadLocal(job) => {", 900);
    assert!(cmd.contains("PersistJob::Clear(job)") && cmd.contains("GuiEvent::LocalThreadCleared {"));
}
