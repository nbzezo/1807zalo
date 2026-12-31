//! T1 increment 1a: account-bound side effects — decision helpers, staged account switch,
//! expiry marker on the saved snapshot, scheduler claim release.

use std::path::Path;

use rusqlite::{params, Connection};
use zalo_rust::account_bind::{may_act, result_applies, send_allowed, Step, StepGate};
use zalo_rust::account_manager::{
    commit_switch_in, mark_saved_snapshot_expired_in, stage_switch_in, validate_staged, AccountStamp,
};
use zalo_rust::session::{LoginInfo, Session};

const A: &str = "111000111";
const B: &str = "222000222";

fn stamp(uin: &str, epoch: u64) -> AccountStamp {
    AccountStamp::new(uin, epoch)
}

// ---------- pure decisions ----------

#[test]
fn may_act_requires_same_activation_and_session_owner() {
    let active_a = stamp(A, 3);
    assert!(may_act(&stamp(A, 3), Some(A), &active_a), "match");
    assert!(!may_act(&stamp(A, 3), Some(B), &active_a), "session holds another account");
    assert!(!may_act(&stamp(B, 3), Some(B), &active_a), "other uin");
    assert!(!may_act(&stamp(A, 2), Some(A), &active_a), "other epoch");
    assert!(!may_act(&stamp(A, 3), None, &active_a), "not logged in");
    assert!(!may_act(&stamp("", 3), Some(""), &stamp("", 3)), "empty identity");
    // A -> B -> A: the same uin with a newer activation does not accept the old stamp.
    assert!(!may_act(&stamp(A, 3), Some(A), &stamp(A, 5)), "A->B->A");
}

#[test]
fn results_apply_by_stamp_only() {
    assert!(result_applies(&stamp(A, 4), A, 4));
    assert!(!result_applies(&stamp(A, 4), A, 5));
    assert!(!result_applies(&stamp(A, 4), B, 4));
    assert!(!result_applies(&stamp("", 0), "", 0), "signed out never matches");
}

#[test]
fn sends_are_refused_while_switching() {
    assert!(send_allowed(false));
    assert!(!send_allowed(true));
}

#[test]
fn step_gate_stops_at_the_first_stale_step_and_reports_the_rest() {
    let n = 5;
    for k in 0..=n {
        // The epoch changes after step k has run.
        let mut gate = StepGate::new(n);
        let mut ran = Vec::new();
        for i in 0..n {
            match gate.before_step(i < k) {
                Step::Run => ran.push(i),
                Step::Stale => break,
            }
        }
        assert_eq!(ran, (0..k).collect::<Vec<_>>(), "k={k}");
        assert_eq!(gate.remaining(), (k..n).collect::<Vec<_>>(), "k={k}");
    }
    let mut gate = StepGate::new(3);
    assert_eq!(gate.before_step(false), Step::Stale);
    assert_eq!(gate.before_step(true), Step::Stale, "once stale, always stale");
}

// ---------- staged switch ----------

fn write_session(dir: &Path, rel: &str, uin: &str, expired: bool) {
    let mut s = Session::new(false, false, false).unwrap();
    s.login = Some(LoginInfo {
        uin: uin.into(),
        zpw_enk: "a2V5".into(),
        zpw_sek: format!("sek-{uin}"),
        display_name: format!("Tài khoản {uin}"),
        send2me_id: String::new(),
        ..Default::default()
    });
    s.set_zpw_sek(format!("sek-{uin}"));
    if expired {
        s.mark_expired();
    }
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    s.save_to_file(path.to_str().unwrap()).unwrap();
}

fn live_owner(dir: &Path) -> String {
    let v = zalo_rust::session_vault::read_session_value(&dir.join("session.json")).unwrap();
    v["login"]["uin"].as_str().unwrap_or_default().to_string()
}

fn load_staged(raw: &str) -> Session {
    let mut s = Session::new(false, false, false).unwrap();
    s.load_from_str(raw, None).unwrap();
    s
}

#[test]
fn staging_changes_nothing_until_commit() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), "session.json", A, false);
    write_session(dir.path(), &format!("accounts/{B}.json"), B, false);
    let staged = stage_switch_in(dir.path(), A, B).unwrap();
    assert_eq!(live_owner(dir.path()), A, "staging must not touch session.json");
    assert!(dir.path().join(format!("accounts/{A}.json")).exists(), "A's snapshot saved");
    let fresh = load_staged(staged.raw());
    validate_staged(&fresh, B).unwrap();
    commit_switch_in(dir.path(), &staged).unwrap();
    assert_eq!(live_owner(dir.path()), B);
}

#[test]
fn invalid_targets_are_rejected_before_anything_changes() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), "session.json", A, false);
    // Missing B.
    assert!(stage_switch_in(dir.path(), A, B).is_err());
    // Corrupt B.
    std::fs::write(dir.path().join(format!("accounts/{B}.json")), b"{not json").unwrap();
    assert!(stage_switch_in(dir.path(), A, B).is_err());
    // B's file holds another account.
    write_session(dir.path(), &format!("accounts/{B}.json"), "333000333", false);
    let staged = stage_switch_in(dir.path(), A, B).unwrap();
    assert!(validate_staged(&load_staged(staged.raw()), B).is_err(), "mismatched uin");
    // B already expired.
    write_session(dir.path(), &format!("accounts/{B}.json"), B, true);
    let staged = stage_switch_in(dir.path(), A, B).unwrap();
    assert!(validate_staged(&load_staged(staged.raw()), B).is_err(), "expired snapshot");
    assert_eq!(live_owner(dir.path()), A);
}

#[test]
fn current_account_must_be_saved_strictly() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), &format!("accounts/{B}.json"), B, false);
    // Missing live session for a signed-in A.
    assert!(stage_switch_in(dir.path(), A, B).is_err(), "missing A");
    // Corrupt live session.
    std::fs::write(dir.path().join("session.json"), b"garbage").unwrap();
    assert!(stage_switch_in(dir.path(), A, B).is_err(), "corrupt A");
    // Live session owned by someone else.
    write_session(dir.path(), "session.json", "333000333", false);
    assert!(stage_switch_in(dir.path(), A, B).is_err(), "wrong-owner A");
    // Signed out (add-account return): nothing to save.
    assert!(stage_switch_in(dir.path(), "", B).is_ok());
}

#[test]
fn expiry_marks_the_saved_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    write_session(dir.path(), &format!("accounts/{A}.json"), A, false);
    mark_saved_snapshot_expired_in(dir.path(), A, 1_800_000_000).unwrap();
    let v = zalo_rust::session_vault::read_session_value(&dir.path().join(format!("accounts/{A}.json"))).unwrap();
    assert_eq!(v["expired_at"], 1_800_000_000);
    assert_eq!(v["login"]["uin"], A, "the rest of the snapshot is kept");
    // Switching back to the expired A is refused.
    write_session(dir.path(), "session.json", B, false);
    let staged = stage_switch_in(dir.path(), B, A).unwrap();
    assert!(validate_staged(&load_staged(staged.raw()), A).is_err());
}

// ---------- scheduler ----------

fn sched_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    zalo_rust::scheduler::init_scheduler_schema(&conn).unwrap();
    for (id, status) in [(1, "pending"), (2, "pending"), (3, "pending"), (4, "pending"), (5, "failed")] {
        conn.execute(
            "INSERT INTO scheduled_messages (id, thread_id, thread_name, is_group, text, deliver_at, created_at, status)
             VALUES (?1, 't', 'T', 0, 'x', ?2, 0, ?3)",
            params![id, if id == 4 { 9_999 } else { 10 }, status],
        )
        .unwrap();
    }
    conn
}

fn status(conn: &Connection, id: i64) -> String {
    conn.query_row("SELECT status FROM scheduled_messages WHERE id = ?1", params![id], |r| r.get(0)).unwrap()
}

#[test]
fn stale_tick_releases_unstarted_claims() {
    let conn = sched_db();
    let due = zalo_rust::scheduler::claim_due_on(&conn, 100).unwrap();
    assert_eq!(due.iter().map(|m| m.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    // Item 1 started sending, then the account went stale: 2 and 3 go back.
    let released = zalo_rust::scheduler::release_claimed(&conn, &[2, 3]).unwrap();
    assert_eq!(released, 2);
    assert_eq!(status(&conn, 1), "sending");
    assert_eq!(status(&conn, 2), "pending");
    assert_eq!(status(&conn, 3), "pending");
    // release_claimed never touches pending or failed rows.
    assert_eq!(zalo_rust::scheduler::release_claimed(&conn, &[4, 5]).unwrap(), 0);
    assert_eq!(status(&conn, 4), "pending");
    assert_eq!(status(&conn, 5), "failed");
}

// ---------- wiring guards (source scans) ----------

fn src(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap()
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let a = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let b = s[a..].find(end).map(|b| a + b).unwrap_or_else(|| panic!("missing {end}"));
    &s[a..b]
}

#[test]
fn switch_commits_disk_before_replacing_the_session_and_publishing() {
    let worker = src("src/app_core/worker.rs");
    let arm = between(&worker, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "WorkerCmd::WipeLocalData => {");
    assert!(!arm.contains("switch_to_account("), "worker uses the staged path");
    assert!(!arm.contains("load_from_file"), "no in-place reload of the live session");
    let stage = arm.find("stage_and_load_switch(").unwrap();
    let commit = arm.find("commit_switch_in(").unwrap();
    let replace = arm.find("*s = fresh;").unwrap();
    let publish = arm.find("set_active_uin(").unwrap();
    assert!(stage < commit && commit < replace && replace < publish, "{arm}");
    assert!(arm.contains("GuiEvent::AccountSwitchFailed {"));
    assert!(arm.matches("crate::account_bind::finish_switch(seq);").count() >= 1, "the worker clears it on failure; the GUI clears it once a success is applied");
}

#[test]
fn expiry_paths_only_sign_out_their_own_account() {
    let worker = src("src/app_core/worker.rs");
    assert!(!worker.contains("expire_if_current(&"), "every expiry also checks its poll generation");
    assert_eq!(worker.matches("expire_if_current_gen(&session_clone, &origin, &gen).await").count(), 4, "each caller passes its own credentials");
    assert_eq!(worker.matches("if expire_if_current_gen(&session_clone, &origin, &gen).await {").count(), 2);
    assert!(!worker.contains("let _ = tx.send(WorkerCmd::RequestQr);"), "expiry asks for ReloginAfterExpiry");
    assert!(!worker.contains("GuiEvent::SessionExpired("), "SessionExpired carries its origin");
    let gate = between(&worker, "WorkerCmd::ReloginAfterExpiry { origin } => {", "other => other,");
    assert!(gate.contains("active_stamp() == origin"), "{gate}");
}

#[test]
fn refresh_results_are_stamped_and_never_a_login() {
    let worker = src("src/app_core/worker.rs");
    let refresh = between(&worker, "ref cmd @ (WorkerCmd::RefreshThreads | WorkerCmd::RefreshThreadsManual) => {", "manual,\n                        });");
    assert!(!refresh.contains("GuiEvent::LoginSuccess"), "refresh must not emit LoginSuccess");
    assert!(refresh.contains("refresh_own_name(&session_clone, s, &refreshing, &gui_tx_clone).await else {\n                        return;"));
    let own = between(&worker, "async fn refresh_own_name(", "\n}\n");
    let (check, keep) = (own.find("if !is_same() || !session_matches_active(&s) {"), own.find("session.lock().await"));
    assert!(check.is_some() && check < keep, "{own}");
    assert!(own.contains("GuiEvent::SessionRefreshed {\n        origin: origin.clone(),"));
    assert!(refresh.contains("GuiEvent::RefreshFinished {\n                            origin:"));
}

#[test]
fn scheduler_checks_the_stamp_before_claiming() {
    let worker = src("src/app_core/worker.rs");
    let tick = between(&worker, "let mut unreleased: Vec<(String, Vec<i64>)> = Vec::new();", "GuiEvent::ScheduledListUpdated { origin: origin.clone() });\n                        }");
    let check = tick.find("stale_origin(&s, &origin, \"scheduled tick\")").unwrap();
    let claim = tick.find("claim_due_scheduled_messages(").unwrap();
    assert!(check < claim, "{tick}");
    assert!(tick.contains("release_claimed_in(&db_path, &rest)"));
    assert!(!tick.contains("Chưa đăng nhập phiên Zalo"), "nothing is claimed when signed out");
}

#[test]
fn every_send_entry_point_is_gated_while_switching() {
    assert!(src("src/app_core/model/thread_scripts.rs").contains("if !may_send(origin) {"));
}

#[test]
fn migration_runs_before_the_snapshot_is_overwritten() {
    let am = src("src/account_manager.rs");
    let stage = between(&am, "pub fn stage_switch_in(", "let target_session");
    assert!(stage.find("migrate_legacy_history_in").unwrap() < stage.find("save_current_account_snapshot_strict_unlocked").unwrap());
}

#[test]
fn unmarked_expiry_is_retried_before_switching_back() {
    let dir = tempfile::tempdir().unwrap();
    let a = "880000000000000077";
    write_session(dir.path(), &format!("accounts/{a}.json"), a, false);
    zalo_rust::account_manager::note_unmarked_expiry(a, 1_700_000_000);
    let staged = stage_switch_in(dir.path(), "", a).unwrap();
    assert!(validate_staged(&load_staged(staged.raw()), a).is_err(), "expired credentials must not be reused");
}

#[test]
fn switch_errors_shown_to_users_are_vietnamese() {
    let dir = tempfile::tempdir().unwrap();
    let missing = stage_switch_in(dir.path(), "", "880000000000000099").unwrap_err();
    assert!(zalo_rust::account_manager::switch_error_text(&missing).contains("Không tìm thấy"));
    let technical = anyhow::anyhow!("Cannot replace session");
    let text = zalo_rust::account_manager::switch_error_text(&technical);
    assert!(!text.contains("Cannot"), "{text}");
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("crate::account_manager::switch_error_text(&e)"));
}

#[test]
fn round_two_wiring() {
    let worker = src("src/app_core/worker.rs");
    let script = between(&worker, "for o in res.outbox {", "WorkerCmd::SendMessage {");
    assert!(script.contains("active_stamp() != origin"), "interval outbox rechecks the activation");
}
