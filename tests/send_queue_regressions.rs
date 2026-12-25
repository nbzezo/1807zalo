//! E5 (A3): text sends of one conversation leave in the order they were typed; every send is
//! on disk before it waits in its lane, and one whose fate was never seen is reconciled and
//! never resent by itself. Paused clock, `:memory:` SQLite, no network.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::outbox::{self, RowState};
use zalo_rust::send_queue::{LaneKey, SendLanes};

fn key(uin: &str, epoch: u64, thread: &str) -> LaneKey {
    LaneKey::new(&AccountStamp::new(uin.to_string(), epoch), thread)
}

#[tokio::test(start_paused = true)]
async fn one_lane_runs_jobs_in_submission_order_even_when_the_first_is_slow() {
    let lanes = SendLanes::new(Duration::from_secs(60));
    let log = Arc::new(Mutex::new(Vec::new()));
    for (i, delay) in [(1, 500u64), (2, 10), (3, 0)] {
        let log = log.clone();
        lanes.submit(
            key("A", 1, "t"),
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                log.lock().unwrap().push(i);
            }),
        );
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*log.lock().unwrap(), vec![1, 2, 3]);
}

#[tokio::test(start_paused = true)]
async fn other_threads_and_accounts_do_not_wait() {
    let lanes = SendLanes::new(Duration::from_secs(60));
    let log = Arc::new(Mutex::new(Vec::new()));
    let push = |name: &'static str, delay: u64| {
        let log = log.clone();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            log.lock().unwrap().push(name);
        })
    };
    lanes.submit(key("A", 1, "t1"), push("A/t1 slow", 1000));
    lanes.submit(key("A", 1, "t2"), push("A/t2", 10));
    lanes.submit(key("B", 2, "t1"), push("B/t1", 20));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(*log.lock().unwrap(), vec!["A/t2", "B/t1", "A/t1 slow"]);
}

#[tokio::test(start_paused = true)]
async fn a_panicking_job_does_not_stall_its_lane_and_idle_lanes_end() {
    let lanes = SendLanes::new(Duration::from_secs(5));
    let log = Arc::new(Mutex::new(Vec::new()));
    lanes.submit(key("A", 1, "t"), Box::pin(async { panic!("boom") }));
    let l = log.clone();
    lanes.submit(key("A", 1, "t"), Box::pin(async move { l.lock().unwrap().push("after") }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(*log.lock().unwrap(), vec!["after"]);
    assert_eq!(lanes.lane_count(), 1);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(lanes.lane_count(), 0, "an idle lane ends");
    let l = log.clone();
    lanes.submit(key("A", 1, "t"), Box::pin(async move { l.lock().unwrap().push("new lane") }));
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert_eq!(*log.lock().unwrap(), vec!["after", "new lane"]);
}

fn store() -> zalo_rust::store::MessageStore {
    zalo_rust::store::MessageStore::open(":memory:").expect("memory store")
}

fn outbox_rows(s: &zalo_rust::store::MessageStore) -> Vec<(String, String)> {
    let mut stmt = s
        .conn
        .prepare("SELECT client_id, state FROM outbox ORDER BY client_id")
        .expect("prepare");
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .expect("query");
    rows.collect::<Result<Vec<_>, _>>().expect("rows")
}

fn row(id: &str, state: &str) -> (String, String) {
    (id.to_string(), state.to_string())
}

fn stored_message(s: &zalo_rust::store::MessageStore, msg_id: &str, thread: &str, outgoing: bool, cli: &str) {
    s.conn
        .execute(
            "INSERT INTO messages(msg_id, thread_id, text, ts, is_outgoing, cli_msg_id) VALUES(?1, ?2, 'x', 10, ?3, ?4)",
            rusqlite::params![msg_id, thread, outgoing, cli],
        )
        .expect("stored copy");
}

#[test]
fn the_outbox_table_is_versioned_and_an_up_to_date_open_writes_nothing() {
    let s = store();
    let v: i64 = s
        .conn
        .query_row("SELECT version FROM outbox_meta WHERE key = 'schema'", [], |r| r.get(0))
        .expect("version");
    assert_eq!(v, outbox::OUTBOX_SCHEMA_VERSION);
    let before = s.conn.total_changes();
    outbox::ensure_schema(&s.conn).expect("again");
    assert_eq!(s.conn.total_changes(), before, "a current outbox is only read");
    s.conn
        .execute("UPDATE outbox_meta SET version = 99 WHERE key = 'schema'", [])
        .expect("bump");
    assert!(outbox::ensure_schema(&s.conn).is_err(), "a newer outbox is refused");
}

#[test]
fn a_version_one_outbox_is_migrated_and_keeps_its_rows() {
    let conn = rusqlite::Connection::open_in_memory().expect("db");
    conn.execute_batch(
        "CREATE TABLE outbox_meta (key TEXT PRIMARY KEY, version INTEGER NOT NULL);
         INSERT INTO outbox_meta VALUES('schema', 1);
         CREATE TABLE outbox (client_id TEXT PRIMARY KEY, thread_id TEXT NOT NULL,
             is_group INTEGER NOT NULL, text TEXT NOT NULL, created_at INTEGER NOT NULL);
         INSERT INTO outbox VALUES('7', 't', 0, 'cũ', 1);",
    )
    .expect("v1");
    outbox::ensure_schema(&conn).expect("migrate");
    let (version, state): (i64, String) = conn
        .query_row(
            "SELECT (SELECT version FROM outbox_meta), (SELECT state FROM outbox WHERE client_id = '7')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("read");
    assert_eq!((version, state.as_str()), (2, "pending"));
}

#[test]
fn only_a_stored_outgoing_copy_in_the_same_thread_confirms_a_send() {
    let s = store();
    for (cid, thread, group) in [("201", "t1", false), ("202", "t1", false), ("203", "g777", true), ("204", "t1", false)] {
        outbox::record_pending(&s.conn, cid, thread, group, "nội dung", 10).expect("rec");
    }
    stored_message(&s, "m1", "t2", true, "201");
    stored_message(&s, "m2", "t1", false, "202");
    stored_message(&s, "m3", "777", true, "203");
    stored_message(&s, "m4", "t1", true, "204");
    let unresolved = outbox::reconcile(&s.conn, "U-match").expect("reconcile");
    let ids: Vec<&str> = unresolved.iter().map(|u| u.client_id.as_str()).collect();
    assert_eq!(ids, vec!["201", "202"], "another thread or an incoming copy proves nothing");
    assert!(unresolved.iter().all(|u| u.state == RowState::Unknown && u.interrupted));
    assert_eq!(outbox_rows(&s), vec![row("201", "unknown"), row("202", "unknown")]);
}

#[test]
fn unresolved_rows_stay_until_the_gui_acknowledges_them() {
    let s = store();
    outbox::record_pending(&s.conn, "301", "t1", false, "đang gửi", 10).expect("rec");
    let first = outbox::reconcile(&s.conn, "U-ack").expect("first");
    assert_eq!(first.len(), 1);
    assert!(first[0].interrupted);
    let again = outbox::reconcile(&s.conn, "U-ack").expect("again");
    assert_eq!(again.len(), 1, "a report the GUI dropped is offered again");
    assert_eq!(again[0].text, "đang gửi");
    assert!(!again[0].interrupted);
    assert!(outbox::acknowledge(&s.conn, "U-ack", "301").expect("ack"));
    assert!(outbox::reconcile(&s.conn, "U-ack").expect("after ack").is_empty());
}

#[test]
fn a_failed_send_is_kept_as_failed_until_acknowledged() {
    let s = store();
    let live = outbox::begin(&s.conn, "U-fail", "401", "t1", false, "lỗi", 10).expect("begin");
    assert!(outbox::is_live("U-fail", "401"));
    live.report(&s.conn, RowState::Failed).expect("report");
    assert!(!outbox::is_live("U-fail", "401"));
    let rows = outbox::reconcile(&s.conn, "U-fail").expect("reconcile");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, RowState::Failed);
    assert!(!rows[0].interrupted);
    let accepted = outbox::begin(&s.conn, "U-fail", "402", "t1", false, "xong", 11).expect("begin");
    accepted.settle(&s.conn).expect("settle");
    assert_eq!(outbox_rows(&s), vec![row("401", "failed")]);
}

#[test]
fn a_running_send_is_never_judged_and_cannot_be_acknowledged() {
    let s = store();
    let live = outbox::begin(&s.conn, "U-live", "501", "t1", false, "chạy", 10).expect("begin");
    assert!(outbox::reconcile(&s.conn, "U-live").expect("reconcile").is_empty());
    assert!(!outbox::acknowledge(&s.conn, "U-live", "501").expect("ack"));
    assert_eq!(outbox_rows(&s), vec![row("501", "pending")]);
    drop(live);
    let rows = outbox::reconcile(&s.conn, "U-live").expect("after the send ended");
    assert_eq!(rows.len(), 1);
    assert!(rows[0].interrupted);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_or_panicking_send_leaves_its_row_pending() {
    let s = store();
    let cancelled = outbox::begin(&s.conn, "U-cancel", "601", "t1", false, "hủy", 10).expect("begin");
    let task = tokio::spawn(async move {
        let _held = cancelled;
        tokio::time::sleep(Duration::from_secs(3600)).await;
    });
    tokio::time::sleep(Duration::from_millis(1)).await;
    task.abort();
    assert!(task.await.is_err());
    let lanes = SendLanes::new(Duration::from_secs(5));
    let panicking = outbox::begin(&s.conn, "U-cancel", "602", "t1", false, "panic", 11).expect("begin");
    lanes.submit(
        key("U-cancel", 1, "t1"),
        Box::pin(async move {
            let _held = panicking;
            panic!("send panicked");
        }),
    );
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(!outbox::is_live("U-cancel", "601") && !outbox::is_live("U-cancel", "602"));
    assert_eq!(
        outbox_rows(&s),
        vec![row("601", "pending"), row("602", "pending")],
        "nothing is deleted without a known outcome"
    );
    let rows = outbox::reconcile(&s.conn, "U-cancel").expect("reconcile");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.interrupted && r.state == RowState::Unknown));
}

#[test]
fn a_failed_recording_leaves_nothing_live() {
    let conn = rusqlite::Connection::open_in_memory().expect("db");
    assert!(outbox::begin(&conn, "U-norec", "701", "t1", false, "x", 10).is_err());
    assert!(!outbox::is_live("U-norec", "701"));
}

#[test]
fn reconcile_is_all_or_nothing() {
    let s = store();
    outbox::record_pending(&s.conn, "801", "t1", false, "đã tới", 10).expect("rec");
    outbox::record_pending(&s.conn, "802", "t1", false, "không rõ", 11).expect("rec");
    stored_message(&s, "m1", "t1", true, "801");
    s.conn
        .execute_batch(
            "CREATE TRIGGER fail_802 BEFORE UPDATE ON outbox WHEN NEW.client_id = '802'
             BEGIN SELECT RAISE(ABORT, 'disk'); END;",
        )
        .expect("trigger");
    assert!(outbox::reconcile(&s.conn, "U-tx").is_err());
    assert_eq!(
        outbox_rows(&s),
        vec![row("801", "pending"), row("802", "pending")],
        "a failure midway deletes nothing"
    );
}

#[test]
fn an_unresolved_row_does_not_print_its_text() {
    let s = store();
    outbox::record_pending(&s.conn, "901", "t1", false, "mật khẩu https://riêng.tư/x", 10).expect("rec");
    let rows = outbox::reconcile(&s.conn, "U-debug").expect("reconcile");
    let shown = format!("{rows:?}");
    assert!(!shown.contains("mật khẩu") && !shown.contains("riêng.tư"), "{shown}");
    assert!(shown.contains("901"));
}

#[test]
fn a_link_send_falls_back_to_text_only_after_a_certain_refusal() {
    use zalo_rust::outgoing::link_fallback_allowed;
    let refused = anyhow::Error::from(zalo_rust::session::SessionError::new(114, "refused"));
    assert!(link_fallback_allowed(&refused));
    assert!(link_fallback_allowed(&anyhow::anyhow!("sendlink error 114")));
    let never_built = reqwest::Client::new().get("not a url").build().expect_err("bad url");
    assert!(link_fallback_allowed(&never_built.into()), "never left this machine");
    assert!(
        !link_fallback_allowed(&anyhow::anyhow!("HTTP 500 from synthetic (10 bytes)")),
        "a server fault may have delivered the link"
    );
}

#[test]
fn a_quote_falls_back_to_text_only_after_a_certain_failure() {
    let c = src("src/chat.rs");
    let quote = between(&c, "pub(crate) async fn send_quote_message_with_client_id(", "\n}\n");
    let tail = quote.split_once("match quote_res {").map(|(_, t)| t).expect("match quote_res");
    let guard = tail.find("Err(err) if !crate::outgoing::link_fallback_allowed(&err) =>").expect("guard");
    let unknown = &tail[guard..];
    let unknown = &unknown[..unknown.find("\n        }\n").expect("guard arm end")];
    assert!(unknown.contains("Err(err)") && !unknown.contains("_with_client_id("), "unknown outcome: no text resend");
    let resend = tail.find("send_message_with_client_id(").expect("text fallback");
    assert!(guard < resend, "the guard comes before the text fallback");
}

fn src(path: &str) -> String {
    std::fs::read_to_string(path).expect("source").replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, from: &str, to: &str) -> &'a str {
    let rest = s.split_once(from).map(|(_, r)| r).expect(from);
    rest.split_once(to).map(|(a, _)| a).expect(to)
}

#[test]
fn text_sends_are_recorded_before_they_queue_and_checked_before_they_leave() {
    let w = src("src/app_core/worker.rs");
    let arm = between(&w, "        WorkerCmd::SendMessage {\n", "WorkerCmd::ReconcileOutbox { origin } =>");
    let record = arm.find("let recording = begin_outbox(").expect("record");
    let submit = arm.find("crate::send_queue::lanes().submit(lane,").expect("submit");
    assert!(record < submit, "the row is started before the job waits in its lane");
    let refused = between(arm, "let entry = match recording.await {", "let Some(s) = session_for_send(");
    assert!(refused.contains("OUTBOX_RECORD_FAILED_TEXT") && refused.contains("return;"), "no row, no send");
    let link_send = arm.find("let may_fall_back = || async {").expect("link send");
    let last_check = arm[..link_send].rfind("session_for_send(&session_clone, &origin, &gen)").expect("check");
    let preview = arm.find("LINK_PREVIEW_SEND_BUDGET").expect("budget");
    assert!(preview < last_check, "the account is checked again after the preview wait");
    assert!(arm.contains("expire_if_current_gen(&session_clone, &origin, &gen)"));
    assert!(!arm.contains("expire_if_current(&session_clone, &origin)"));
    assert!(!w.contains("impl Drop for OutboxEntry"), "no deletion on drop");
    let sfs = between(&w, "async fn session_for_send(", "\n}\n");
    assert!(sfs.contains("POLL_STATE.is_current(gen)") && sfs.contains("stale_origin(&s, origin,"));
    assert!(arm.contains("crate::chat::composed_link_metadata(&origin.uin, &found_url)"));
    let preview_arm = between(&w, "WorkerCmd::ParseLinkPreview { origin, url } =>", "WorkerCmd::TranslateMessage");
    assert!(preview_arm.contains("remember_composed_link_metadata(&origin.uin, &meta)"));
    let reconcile = between(&w, "WorkerCmd::ReconcileOutbox { origin } =>", "\n        WorkerCmd::");
    assert!(reconcile.contains("stale_origin(&s, &origin, \"outbox report\")"));
    assert!(!reconcile.contains("send_message_with_client_id"), "never resent by itself");
    let gui = src("src/gui.rs");
    assert_eq!(gui.matches("WorkerCmd::ReconcileOutbox { origin: self.stamp() }").count(), 2, "on login and on switch");
    assert!(
        gui.contains("let _ = wtx.send(WorkerCmd::ReconcileOutbox { origin: app.stamp() });\n                let _ = wtx.send(WorkerCmd::RefreshThreads);"),
        "and on a normal start with a saved session"
    );
    let failed = between(&gui, "GuiEvent::SendFailed {\n                origin,", "GuiEvent::OutboxDraftRecovered");
    assert!(failed.contains("FailureOutcome::Marked => {}"), "an echo lives only in memory: the row stays");
    assert!(failed.contains("FailureOutcome::AlreadyConfirmed => sending::ack_outbox("));
    let sending = src("src/app_core/model/sending.rs");
    let recover = between(&sending, "pub fn recover(\n        self,", "\n    }\n");
    assert!(recover.contains("store.recover_outbox_draft(&uin, &client_id, &thread, &body, now)"), "draft and ack in one store job");
    assert!(!recover.contains("ack_outbox("), "no separate acknowledgement");
    let filter = between(&w, "if let Some(origin) = send_origin(&cmd) {", "handle_worker_cmd(&mut cx, cmd).await;");
    let keep = filter.find("keep_dropped_send(origin, *id, to_id, *is_group, text).await;").expect("kept");
    assert!(keep < filter.find("dropped_send_failure(&cmd)").expect("failure event"), "kept before the GUI hears of it");
    let link = between(arm, "let may_fall_back = || async {", "match crate::chat::send_link_message_guarded(");
    assert!(link.contains("session_for_send(&session_clone, &origin, &gen).await.is_some()"));
}

fn recovery_store() -> zalo_rust::store::MessageStore {
    let mut s = store();
    s.set_draft("warm", "x", "", 1).expect("drafts table");
    s
}

fn draft(s: &zalo_rust::store::MessageStore, thread: &str) -> Option<String> {
    use rusqlite::OptionalExtension;
    s.conn
        .query_row("SELECT text FROM drafts WHERE thread_id = ?1", [thread], |r| r.get(0))
        .optional()
        .expect("draft")
}

#[test]
fn recovery_saves_the_draft_and_drops_the_row_together() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1001", "t1", false, "khôi phục", 10).expect("rec");
    let r = s.recover_outbox_draft("U-rec", "1001", "t1", "khôi phục", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Restored);
    assert_eq!(draft(&s, "t1").as_deref(), Some("khôi phục"));
    assert!(outbox_rows(&s).is_empty());
}

#[test]
fn recovery_never_overwrites_a_saved_draft_and_keeps_the_row() {
    let mut s = recovery_store();
    s.set_draft("t1", "nháp cũ", "", 5).expect("draft");
    outbox::record_pending(&s.conn, "1002", "t1", false, "khôi phục", 10).expect("rec");
    let r = s.recover_outbox_draft("U-occ", "1002", "t1", "khôi phục", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Occupied);
    assert_eq!(draft(&s, "t1").as_deref(), Some("nháp cũ"));
    assert_eq!(outbox_rows(&s), vec![row("1002", "pending")]);
}

#[test]
fn a_failed_draft_write_keeps_the_row() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1003", "t1", false, "khôi phục", 10).expect("rec");
    s.conn
        .execute_batch(
            "CREATE TRIGGER no_draft BEFORE INSERT ON drafts BEGIN SELECT RAISE(ABORT, 'disk'); END;",
        )
        .expect("trigger");
    assert!(s.recover_outbox_draft("U-dfail", "1003", "t1", "khôi phục", 20).is_err());
    assert_eq!(outbox_rows(&s), vec![row("1003", "pending")]);
    assert_eq!(draft(&s, "t1"), None);
}

#[test]
fn a_failed_row_delete_keeps_the_draft_unwritten() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1004", "t1", false, "khôi phục", 10).expect("rec");
    s.conn
        .execute_batch(
            "CREATE TRIGGER no_delete BEFORE DELETE ON outbox BEGIN SELECT RAISE(ABORT, 'disk'); END;",
        )
        .expect("trigger");
    assert!(s.recover_outbox_draft("U-delfail", "1004", "t1", "khôi phục", 20).is_err());
    assert_eq!(draft(&s, "t1"), None, "one transaction");
}

#[test]
fn a_running_send_is_not_recovered() {
    let mut s = recovery_store();
    let live = outbox::begin(&s.conn, "U-rlive", "1005", "t1", false, "đang gửi", 10).expect("begin");
    let r = s.recover_outbox_draft("U-rlive", "1005", "t1", "đang gửi", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Live);
    assert_eq!(draft(&s, "t1"), None);
    drop(live);
}

#[test]
fn a_send_refused_before_queuing_is_kept_as_failed() {
    let s = store();
    outbox::record_failed(&s.conn, "1101", "t1", false, "bị chặn khi chuyển", 10).expect("keep");
    let rows = outbox::reconcile(&s.conn, "U-early").expect("reconcile");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, RowState::Failed);
    assert_eq!(rows[0].text, "bị chặn khi chuyển");
    assert!(!rows[0].interrupted);
}

fn refusing_session() -> zalo_rust::session::Session {
    let mut s = zalo_rust::session::Session::new(false, false, false).expect("session");
    s.login = Some(zalo_rust::session::LoginInfo {
        uin: "owner".into(),
        display_name: "Owner".into(),
        avatar: String::new(),
        zpw_enk: String::new(),
        zpw_sek: "1111222233334444".into(),
        send2me_id: String::new(),
        phone: String::new(),
    });
    s.imei = "test-imei".into();
    s.secret_key = Some(b"1111222233334444".to_vec());
    s.domains.chat = "not a host".into();
    s.domains.group = "not a host".into();
    s
}

#[tokio::test]
async fn the_link_fallback_asks_again_before_sending_text() {
    let s = refusing_session();
    let meta = zalo_rust::chat::LinkMetadata {
        url: "https://example.com/a".into(),
        title: "A".into(),
        desc: String::new(),
        thumb: String::new(),
        src: "example.com".into(),
    };
    for (allow, expected_asks) in [(false, 1), (true, 1)] {
        let asks = Arc::new(Mutex::new(0));
        let a = asks.clone();
        let result = zalo_rust::chat::send_link_message_guarded(&s, "123", "xem https://example.com/a", &meta, None, 42, || async move {
            *a.lock().unwrap() += 1;
            allow
        })
        .await;
        assert!(result.is_err(), "no server here");
        assert_eq!(*asks.lock().unwrap(), expected_asks, "asked once before the text request (allow={allow})");
    }
}

#[test]
fn composed_previews_are_per_account() {
    let meta = zalo_rust::chat::LinkMetadata {
        url: "https://example.com/a".into(),
        title: "A".into(),
        desc: String::new(),
        thumb: String::new(),
        src: "example.com".into(),
    };
    zalo_rust::chat::remember_composed_link_metadata("A", &meta);
    assert_eq!(
        zalo_rust::chat::composed_link_metadata("A", "https://example.com/a").map(|m| m.title),
        Some("A".to_string())
    );
    assert!(zalo_rust::chat::composed_link_metadata("B", "https://example.com/a").is_none());
}

#[test]
fn an_acknowledged_row_is_not_restored_by_a_late_report() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1201", "t1", false, "đã bỏ", 10).expect("rec");
    let reported = outbox::reconcile(&s.conn, "U-late").expect("reconcile");
    assert_eq!(reported.len(), 1);
    assert!(outbox::acknowledge(&s.conn, "U-late", "1201").expect("discarded"));
    let r = s.recover_outbox_draft("U-late", "1201", "t1", "đã bỏ", 20).expect("late recover");
    assert_eq!(r, outbox::Recovery::Missing);
    assert_eq!(draft(&s, "t1"), None);
    assert!(outbox::reconcile(&s.conn, "U-late").expect("again").is_empty());
    let kept: String = s
        .conn
        .query_row("SELECT text FROM outbox WHERE client_id = '1201'", [], |r| r.get(0))
        .expect("marker");
    assert!(kept.is_empty(), "the marker keeps no text");
}

#[test]
fn a_failure_the_outbox_never_tracked_is_still_restored() {
    let mut s = recovery_store();
    let r = s.recover_outbox_draft("U-untracked", "1301", "t1", "trích dẫn", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Restored);
    assert_eq!(draft(&s, "t1").as_deref(), Some("trích dẫn"));
}

#[test]
fn a_reply_only_draft_counts_as_occupied() {
    let mut s = recovery_store();
    s.set_draft("t1", "", "msg-9", 5).expect("reply draft");
    outbox::record_pending(&s.conn, "1401", "t1", false, "khôi phục", 10).expect("rec");
    let r = s.recover_outbox_draft("U-reply", "1401", "t1", "khôi phục", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Occupied);
    let (text, reply): (String, String) = s
        .conn
        .query_row("SELECT text, reply_ref FROM drafts WHERE thread_id = 't1'", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("draft");
    assert_eq!((text.as_str(), reply.as_str()), ("", "msg-9"));
    assert_eq!(outbox_rows(&s), vec![row("1401", "pending")]);
}

#[test]
fn a_thread_switch_during_recovery_cannot_erase_the_restored_draft() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1501", "t1", false, "khôi phục", 10).expect("rec");
    s.recover_outbox_draft("U-switch", "1501", "t1", "khôi phục", 20).expect("recover");
    s.merge_draft("t1", "", "", 21).expect("empty composer saved on switch");
    assert_eq!(draft(&s, "t1").as_deref(), Some("khôi phục"), "an empty composer deletes nothing");
    s.merge_draft("t1", "vừa gõ", "", 22).expect("typed meanwhile");
    assert_eq!(draft(&s, "t1").as_deref(), Some("khôi phục\nvừa gõ"), "both texts kept");
}

#[test]
fn merging_texts_never_loses_either() {
    use zalo_rust::thread_draft::merge_text;
    assert_eq!(merge_text("", "a"), "a");
    assert_eq!(merge_text("  ", "a"), "a");
    assert_eq!(merge_text("x", "a"), "x\na");
    assert_eq!(merge_text("x\na", "a"), "x\na");
    assert_eq!(merge_text("x", ""), "x");
}

#[test]
fn recovery_bookkeeping_ends_with_every_reply() {
    let mut book = outbox::RecoveryBook::default();
    assert!(book.try_start("1", "t1"));
    assert!(book.pending_for("t1") && !book.pending_for("t2"));
    assert!(!book.try_start("1", "t1"), "one recovery at a time");
    book.finish("1", false);
    assert!(!book.pending_for("t1"));
    assert!(book.try_start("1", "t1"), "an occupied or stale reply lets a later report try again");
    book.finish("1", true);
    assert!(book.was_restored("1"));
    assert!(!book.try_start("1", "t1"), "restored once per run");
}

#[test]
fn sending_other_text_during_recovery_keeps_the_restored_draft() {
    let mut s = recovery_store();
    outbox::record_pending(&s.conn, "1601", "t1", false, "khôi phục", 10).expect("rec");
    let r = s.recover_outbox_draft("U-sendnew", "1601", "t1", "khôi phục", 20).expect("recover");
    assert_eq!(r, outbox::Recovery::Restored);
    assert!(!s.delete_draft_if_text("t1", "tin mới").expect("clear after send"));
    assert_eq!(draft(&s, "t1").as_deref(), Some("khôi phục"), "a send clears only its own text");
    s.set_draft("t1", "khôi phục", "", 21).expect("reply shown and saved again");
    assert_eq!(draft(&s, "t1").as_deref(), Some("khôi phục"));
    assert!(s.delete_draft_if_text("t1", " khôi phục ").expect("sending that text clears it"));
    assert_eq!(draft(&s, "t1"), None);
}
