//! T7: an account switch, logout or expiry must not wait for the lock an in-flight long poll
//! holds, and a poll batch of a superseded generation must be dropped before side effects.
//! Container behaviour is tested directly; worker wiring by source scans (no network).

use std::sync::Arc;
use std::time::Duration;

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::generation_cell::{batch_applies, GenerationCell};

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

#[tokio::test(start_paused = true)]
async fn replace_does_not_wait_for_a_poll_holding_the_old_generation() {
    let cell = Arc::new(GenerationCell::new(1u32));
    let old = cell.current();
    let (held_tx, held_rx) = tokio::sync::oneshot::channel::<()>();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let holder = tokio::spawn({
        let old = Arc::clone(&old);
        async move {
            let mut g = old.lock().await;
            held_tx.send(()).unwrap();
            release_rx.await.unwrap();
            *g = 99;
        }
    });
    held_rx.await.unwrap();

    cell.replace(0);
    let fresh = cell.current();
    let got = tokio::time::timeout(Duration::from_millis(1), fresh.lock()).await;
    assert!(got.is_ok(), "the new generation must be lockable while the old one is held");
    drop(got);

    release_tx.send(()).unwrap();
    holder.await.unwrap();
    assert_eq!(*old.lock().await, 99, "the old poll writes only into its orphaned state");
    assert_eq!(*cell.current().lock().await, 0, "the new generation is untouched");
    assert!(!cell.is_current(&old));
    assert!(cell.is_current(&fresh));
}

#[tokio::test(start_paused = true)]
async fn writers_of_one_generation_are_serialized_without_lost_updates() {
    let cell = Arc::new(GenerationCell::new(Vec::<u8>::new()));
    let (first_tx, first_rx) = tokio::sync::oneshot::channel::<()>();
    let a = tokio::spawn({
        let c = cell.current();
        async move {
            let mut g = c.lock().await;
            first_tx.send(()).unwrap();
            tokio::time::sleep(Duration::from_millis(5)).await;
            g.push(1);
        }
    });
    first_rx.await.unwrap();
    let b = tokio::spawn({
        let c = cell.current();
        async move {
            c.lock().await.push(2);
        }
    });
    a.await.unwrap();
    b.await.unwrap();
    assert_eq!(*cell.current().lock().await, vec![1, 2]);
}

#[test]
fn batch_applies_only_to_the_current_generation_of_the_active_account() {
    let cell = GenerationCell::new(0u8);
    let captured = cell.current();
    let a = AccountStamp::new("111", 4);
    assert!(batch_applies(&cell, &captured, &a, &AccountStamp::new("111", 4)));
    assert!(!batch_applies(&cell, &captured, &a, &AccountStamp::new("222", 5)), "switched");
    assert!(!batch_applies(&cell, &captured, &a, &AccountStamp::new("111", 5)), "re-activated");
    assert!(!batch_applies(&cell, &captured, &a, &AccountStamp::new("", 4)), "signed out");
    assert!(
        !batch_applies(&cell, &captured, &AccountStamp::new("", 4), &AccountStamp::new("", 4)),
        "a batch captured while signed out never applies"
    );
    cell.replace(0);
    assert!(
        !batch_applies(&cell, &captured, &a, &AccountStamp::new("111", 4)),
        "same account and epoch, but the generation was replaced (expiry, same-UIN login)"
    );
    assert!(batch_applies(&cell, &cell.current(), &a, &AccountStamp::new("111", 4)));
}

/// Worker source with the generation statics and helper.
fn worker() -> String {
    src("src/gui/worker.rs")
}

#[test]
fn poll_states_are_generation_cells_replaced_by_one_helper() {
    let w = worker();
    assert!(w.contains("static POLL_STATE: std::sync::LazyLock<crate::generation_cell::GenerationCell<crate::chat::PollState>>"));
    assert!(w.contains("static CTRL_POLL_STATE: std::sync::LazyLock<crate::generation_cell::GenerationCell<crate::call::CtrlPollState>>"));
    let helper = between(&w, "fn replace_poll_generation()", "\n}\n");
    assert!(helper.contains("POLL_STATE.replace(crate::chat::PollState::default())"));
    assert!(helper.contains("CTRL_POLL_STATE.replace(crate::call::CtrlPollState::default())"));
    assert!(!w.contains("let poll_state ="), "no worker-local poll mutex left");
    assert!(!w.contains("let ctrl_poll_state ="), "no worker-local control mutex left");
    assert!(!w.contains("POLL_RESET_EPOCH"), "the generation cell replaces the reset epoch");
    assert!(!w.contains("try_lock"), "forget no longer needs the try_lock dance");
}

#[test]
fn generation_changes_never_await_a_poll_lock() {
    let w = worker();
    let bodies = [
        between(&w, "async fn reset_worker_session_state(", "\n}\n"),
        between(&w, "async fn forget_lock_and_sign_out_all_in(", "\n}\n"),
        between(&w, "pub(super) async fn expire_if_current_gen(", "\n}\n"),
        between(&w, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "WorkerCmd::WipeLocalData => {"),
        between(&w, "WorkerCmd::Logout => {", "WorkerCmd::ForgetLockAndSignOutAll => {"),
        between(between(&w, "async fn request_qr_login(", "\n}\n"), "\n    let handle = tokio::spawn(async move {\n", "crate::qr::request_qr("),
        between(&w, "match crate::qr::confirm(&s_snap, &q).await {", "install_login(&session_clone, ticket, s.clone(), &gui_tx_clone, &ctx_clone)"),
        between(&w, "WorkerCmd::LoginPassword { phone, pass } => {", "install_login(&session_clone, ticket, s.clone(), &gui_tx_clone, &ctx_clone)"),
    ];
    for body in bodies {
        assert!(!body.contains("GENERATION_CELL") && !body.contains("POLL_STATE.current()"), "a generation change touches a poll generation");
        for (i, _) in body.match_indices(".lock().await") {
            let receiver = body[..i].rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("");
            assert!(
                receiver == "session" || receiver == "session_clone",
                "a generation change awaits a lock other than the session: `{receiver}.lock().await`"
            );
        }
    }
}

/// Body of a `session.lock()` critical section: from `lock_at` to the first line that releases
/// the guard by closing the block it was taken in (good enough for the straight-line blocks
/// these transitions use).
fn assert_replaced_under_session_lock(body: &str, guard: &str, before: &str, what: &str) {
    let lock = body.find(guard).unwrap_or_else(|| panic!("{what}: no session lock `{guard}`"));
    let replace = body[lock..]
        .find("replace_poll_generation();")
        .map(|i| lock + i)
        .unwrap_or_else(|| panic!("{what}: generation not replaced after taking the session lock"));
    assert!(!body[lock..replace].contains("drop("), "{what}: the session guard is released before replace");
    if !before.is_empty() {
        let publish = body[lock..]
            .find(before)
            .map(|i| lock + i)
            .unwrap_or_else(|| panic!("{what}: missing `{before}`"));
        assert!(replace < publish, "{what}: replace must happen before `{before}`");
    }
}

#[test]
fn every_generation_change_replaces_both_states_inside_the_session_lock() {
    let w = worker();
    let switch = between(&w, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "match committed {");
    assert_replaced_under_session_lock(switch, "*s = fresh;", "set_active_uin(&login.uin)", "switch");
    let logout = between(&w, "async fn reset_worker_session_state(", "\n}\n");
    assert_replaced_under_session_lock(logout, "let mut s = session.lock().await;", "", "logout");
    let logout_block = between(logout, "let mut s = session.lock().await;", "}");
    assert!(logout_block.contains("replace_poll_generation();"), "logout: replace in the same block as s.logout()");
    assert!(!logout_block.contains("drop("), "logout: the session guard is held while replacing");
    let forget = between(&w, "async fn forget_lock_and_sign_out_all_in(", "\n}\n");
    let forget_block = between(forget, "let mut s = session.lock().await;", "}");
    assert!(forget_block.contains("s.logout();") && forget_block.contains("replace_poll_generation();") && !forget_block.contains("drop("), "forget");
    let expire = between(&w, "pub(super) async fn expire_if_current_gen(", "\n}\n");
    assert_replaced_under_session_lock(expire, "let mut sl = session.lock().await;", "", "expiry");
    assert!(
        expire.contains("\n    let mut sl = session.lock().await;\n")
            && expire.contains("\n    sl.logout();\n    replace_poll_generation();\n    true"),
        "expiry replaces at function scope, where the session guard is still held"
    );
    assert!(!expire.contains("drop(sl)"), "expiry keeps the session guard while replacing");
    let qr = between(between(&w, "async fn request_qr_login(", "\n}\n"), "\n    let handle = tokio::spawn(async move {\n", "crate::qr::request_qr(");
    let qr_block = between(qr, "let mut s = session_clone.lock().await;", "}");
    assert!(qr_block.contains("s.logout();") && qr_block.contains("replace_poll_generation();") && !qr_block.contains("drop("), "RequestQr logout");
    // Logins install, replace and activate in one critical section: `publish_if_current` runs
    // the closure under the session guard (tests/login_attempt_regressions.rs proves that).
    let install = between(&w, "async fn install_login(", "\n}\n");
    let section = between(install, "crate::login_attempt::publish_if_current(session, &LOGIN_ATTEMPTS, ticket, fresh, |s| {", "\n    })\n    .await");
    assert!(!section.contains(".await") && !section.contains("drop("), "install section never yields or releases the guard");
    let save = section.find("s.save_to_file(\"session.json\")").expect("credentials saved inside the section");
    let replace = section.find("replace_poll_generation();").expect("generation replaced inside the section");
    let capture = section.find("let gen = POLL_STATE.current();").expect("new generation captured inside the section");
    let activate = section.find("crate::account_manager::set_active_uin(&uin);").expect("account activated inside the section");
    let success = section.find("GuiEvent::LoginSuccess {").expect("success published inside the section");
    assert!(save < replace && replace < capture && capture < activate && activate < success, "install order");
    for reset in ["crate::history_sync::reset_for_account_switch();", "KNOWN_THREADS.lock()", "VANISH_THREADS.lock()", "save_current_account_snapshot(&uin)", "crate::background_accounts::request_reconcile();"] {
        let at = section.find(reset).unwrap_or_else(|| panic!("`{reset}` inside the section"));
        assert!(activate < at && at < success, "`{reset}` ordered with installation");
    }
    for (start, what) in [("match crate::qr::confirm(&s_snap, &q).await {", "QR login"), ("WorkerCmd::LoginPassword { phone, pass } => {", "password login")] {
        let login = between(&w, start, "let mut list: Vec<Thread> = Vec::new();");
        assert!(login.contains("install_login(&session_clone, ticket, s.clone(), &gui_tx_clone, &ctx_clone).await"), "{what}: publishes through install_login");
        for outside in ["replace_poll_generation", "set_active_uin", "save_to_file", "*session_clone.lock().await =", "GuiEvent::LoginSuccess", "save_current_account_snapshot", "reset_for_account_switch"] {
            assert!(!login.contains(outside), "{what}: `{outside}` outside the install section");
        }
    }
}

#[test]
fn logout_aborts_pending_logins_before_locking_the_session() {
    let w = worker();
    let logout = between(&w, "WorkerCmd::Logout => {", "WorkerCmd::ForgetLockAndSignOutAll => {");
    let abort = logout.find("abort_pending_login_tasks(").expect("logout aborts logins");
    let reset = logout.find("reset_worker_session_state(").expect("logout resets");
    assert!(abort < reset);
    let first_lock = logout.find("session.lock()").unwrap_or(usize::MAX);
    assert!(abort < first_lock, "logout must not wait for a login holding the session lock");
}

#[test]
fn control_poll_is_a_consumer_and_drops_superseded_batches_before_side_effects() {
    let w = worker();
    let ctrl = between(&w, "// 2) Background HTTP long-poll fallback", "// 3) Periodic GitHub Releases");
    assert!(!ctrl.contains("replace_poll_generation"), "the control loop never replaces state");
    assert!(!ctrl.contains("CtrlPollState::default()"), "the control loop never resets state");
    let capture = between(ctrl, "let (s_snap, poll_stamp, gen, ctrl_turn) = {", "};");
    assert!(capture.contains("s_ctrl.lock().await"));
    assert!(capture.contains("live_link_generation()"), "the turn is read with the stamp, under the session lock");
    assert!(capture.contains("crate::account_manager::active_stamp()"));
    assert!(capture.contains("CTRL_POLL_STATE.current()"));
    assert!(ctrl.contains("crate::call::poll_control_events_raw(&s_snap, &mut st)"));
    assert!(!ctrl.contains("poll_control_events_full"));
    let guard = "if !crate::generation_cell::batch_applies(&CTRL_POLL_STATE, &gen, &poll_stamp, &crate::account_manager::active_stamp()) {\n";
    let check = ctrl.find(guard).expect("a control batch that does not apply is rejected");
    let fetch = ctrl.find("crate::call::poll_control_events_raw(&s_snap, &mut st)").expect("fetch");
    assert!(fetch < check, "the generation is checked after the network request returns");
    let skipped = ctrl[check + guard.len()..].trim_start();
    assert!(skipped.starts_with("continue;\n"), "a rejected control batch is skipped entirely");
    let applied = ctrl.find("let batch = raw.apply(&poll_stamp);").expect("decode only after the check");
    assert!(check < applied);
    assert_eq!(ctrl.matches("raw.").count(), 1, "nothing of the raw batch is used before apply");
    for effect in [
        "cb.handle_control_event(",
        "GuiEvent::MuteEventsReceived",
        "GuiEvent::TypingEventsReceived",
        "GuiEvent::SeenEventsReceived",
        "dispatch_archived_control_events(",
        "handle_mobile_sync_controls(",
    ] {
        let at = ctrl.find(effect).unwrap_or_else(|| panic!("missing {effect}"));
        assert!(check < at, "{effect} runs before the generation check");
    }
}

#[test]
fn raw_control_poll_does_not_dispatch_file_done() {
    let call = src("src/call.rs");
    let raw = between(&call, "pub async fn poll_control_events_raw(", "\n}\n");
    for deferred in ["dispatch_file_done_controls", "trace_line(", "decode_polled_control_events", "extract_"] {
        assert!(!raw.contains(deferred), "raw poll must not run `{deferred}` before the generation check");
    }
    let apply = between(&call, "pub fn apply(self, owner: &crate::account_manager::AccountStamp) -> PolledControlEvents {", "\n    }\n");
    assert!(apply.contains("decode_polled_control_events(") && apply.contains("trace_line(") && apply.contains("crate::chat::dispatch_file_done_controls(owner, &self.data_node)"));
    let full = between(&call, "pub async fn poll_control_events_full(", "\n}\n");
    assert!(full.contains("poll_control_events_raw(s, state).await?.apply(&owner)"));
}

#[test]
fn message_poll_and_refresh_drop_results_of_a_superseded_generation() {
    let w = worker();
    let poll = between(&w, "WorkerCmd::PollMessages {\n            account_uin,", "WorkerCmd::SyncHistory { threads } => {");
    assert!(poll.find("let (gen_id, gen) = POLL_STATE.current_with_id();").expect("gen") < poll.find("let s = {").expect("capture"));
    let capture = between(poll, "let s = {", "};");
    assert!(capture.contains("session_clone.lock().await") && capture.contains("if !POLL_STATE.is_current(&gen) {"), "the generation is still current where the session is cloned");
    assert!(poll.contains("let mut ps = gen.lock().await;"));
    let ok = poll.find("Ok(lp_resp) => {").expect("poll ok arm");
    let merge = poll.find("crate::chat::merge_previews_for_account(").expect("merge");
    let pre_merge: String = poll[ok..merge].split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        pre_merge.contains("if !POLL_STATE.is_current(&gen) || !session_matches_activation( &s, &account_uin, poll_epoch, ) { break; }"),
        "a superseded or foreign batch is dropped before it is merged: {pre_merge}"
    );
    let arms = between(poll, "match poll_err {", "temp_threads.retain(");
    let tail = arms.rsplit("None => {").next().expect("None arm");
    let tail: String = tail.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        tail.contains("|| !POLL_STATE.is_current(&gen) { return; }") && poll.contains("let _poll_turn = poll_turn;"),
        "a rejected batch returns before delivery, releasing the turn's poll slot: {tail}"
    );

    let refresh = between(&w, "ref cmd @ (WorkerCmd::RefreshThreads | WorkerCmd::RefreshThreadsManual) => {", "WorkerCmd::PollMessages {");
    let capture = between(refresh, "let (mut s, gen) = {", "};");
    assert!(capture.contains("session_clone.lock().await") && capture.contains("POLL_STATE.current()"));
    let install = between(refresh, "let mut ps = gen.lock().await;", "ps.install_refreshed(poll_snapshot.as_ref(), fresh_ps)");
    let install: String = install.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(install.contains("|| !POLL_STATE.is_current(&gen) { return; }"), "refresh installs cursors only into its own generation");
}

#[test]
fn logins_and_phone_sync_use_the_current_generation() {
    let w = worker();
    assert!(!w.contains("let poll_clone = "), "no stale per-task clone of a fixed poll mutex");
    for (start, what) in [("WorkerCmd::LoginPassword { phone, pass } => {", "password"), ("match crate::qr::confirm(&s_snap, &q).await {", "QR")] {
        let login = between(&w, start, "sync_mute_snapshot_for_session(");
        assert!(!login.contains("POLL_STATE.current()"), "{what}: the initial poll uses the generation captured at installation");
        let poll = between(login, "if login_still_current(&session_clone, &poll_gen, &uin, login_epoch).await {", "crate::chat::poll_new_messages_without_saving(");
        assert!(poll.contains("let mut ps = poll_gen.lock().await;"), "{what}: initial poll locks the installed generation");
        assert!(login.contains("&s, &mut ps, &mut list,") && !login.contains("PollState"), "{what}: initial poll uses no private cursor");
        let rest = between(&w, start, "WorkerCmd::SyncPhoneMessages {");
        assert!(rest.contains("Some(&poll_gen),") && rest.contains("Some(poll_gen.clone()),"), "{what}: mute and archived sync are bound to the installed generation");
        assert!(!rest.contains("session_matches_activation("), "{what}: publication checks the generation too");
    }
    let sync = between(&w, "let _run_guard = PhoneSyncRunGuard(Some(run_token));", "send_phone_prompt,");
    let capture = between(sync, "let (s, gen) = {", "};");
    assert!(capture.contains("session_clone.lock().await") && capture.contains("POLL_STATE.current()"));
    assert!(sync.contains("&gen,"));
}
