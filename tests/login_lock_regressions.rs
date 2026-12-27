//! E10: QR and password login no longer hold the shared session lock across network calls;
//! they work on a copy and publish it through `install_login`, which installs, replaces the
//! poll generation and activates the account in one critical section, only for the newest
//! attempt. Behaviour of the publish decision is in tests/login_attempt_regressions.rs.

fn src(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path))
        .expect("source")
        .replace("\r\n", "\n")
}

fn arm<'a>(w: &'a str, start: &str, end: &str) -> &'a str {
    let i = w.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &w[i..];
    &rest[..rest.find(end).unwrap_or_else(|| panic!("missing {end}"))]
}

fn check(body: &str, what: &str) {
    assert!(!body.contains("session_clone.lock().await;"), "{what}: a guard held across the login");
    assert!(body.contains("let mut s = session_clone.lock().await.clone();"), "{what}: works on a copy");
    assert!(
        body.contains("install_login(&session_clone, ticket, s.clone(), &gui_tx_clone).await"),
        "{what}: publish"
    );
    assert!(!body.contains("GuiEvent::LoginSuccess"), "{what}: success is sent only inside install_login");
    assert!(!body.contains("set_active_uin("), "{what}: activation happens only inside install_login");
    assert!(!body.contains("session_matches_activation(&s,"), "{what}: checks look at the shared session");
    assert!(!body.contains("// Work on a copy"), "{what}: no ratchet-breaking comments");
}

#[test]
fn qr_login_works_on_a_copy() {
    let w = src("src/app_core/worker.rs");
    let qr = arm(&w, "async fn request_qr_login(", "current_qr_task = Some(handle);");
    let ticket = qr.find("let ticket = LOGIN_ATTEMPTS.begin();").expect("QR starts an attempt");
    let spawn = qr.find("tokio::spawn(async move {").expect("spawn");
    assert!(ticket < spawn, "the attempt starts before the task can run");
    let after_confirm = qr.split("match crate::qr::confirm(&s_snap, &q).await {").nth(1).expect("confirm");
    check(after_confirm, "QR");
    let before_install = after_confirm.split("install_login(").next().unwrap_or_default();
    assert!(!before_install.contains("save_to_file"), "QR: no credentials on disk before ownership is checked");
}

#[test]
fn password_login_works_on_a_copy() {
    let w = src("src/app_core/worker.rs");
    let pw = arm(&w, "WorkerCmd::LoginPassword { phone, pass } => {", "            }));");
    check(pw, "password");
    let ticket = pw.find("let ticket = LOGIN_ATTEMPTS.begin();").expect("password starts an attempt");
    let spawn = pw.find("tokio::spawn(async move {").expect("spawn");
    assert!(ticket < spawn, "the attempt starts before the task can run");
    let copy = pw.find(".lock().await.clone();").expect("copy");
    let login = pw.find("crate::login::login_by_password(&mut s,").expect("login");
    assert!(copy < login, "the password login itself runs on the copy");
}

#[test]
fn switch_logout_forget_and_wipe_supersede_pending_logins() {
    let w = src("src/app_core/worker.rs");
    let abort = arm(&w, "fn abort_pending_login_tasks(", "\n}\n");
    let invalidate = abort.find("LOGIN_ATTEMPTS.invalidate();").expect("aborting invalidates");
    assert!(invalidate < abort.find(".abort()").expect("abort"), "invalidated before the (asynchronous) abort");
    let switch = arm(&w, "WorkerCmd::SwitchAccount { target_uin, seq } => {", "match committed {");
    assert!(switch.contains("abort_pending_login_tasks("), "switch supersedes logins");
    let logout = arm(&w, "WorkerCmd::Logout => {", "WorkerCmd::ForgetLockAndSignOutAll => {");
    assert!(logout.contains("abort_pending_login_tasks("), "logout supersedes logins");
    let forget = arm(&w, "async fn forget_lock_and_sign_out_all_in(", "\n}\n");
    assert!(forget.contains("abort_pending_login_tasks("), "credential wipe supersedes logins");
    let wipe = arm(&w, "WorkerCmd::WipeLocalData => {", "GuiEvent::LocalDataWiped");
    assert!(wipe.contains("LOGIN_ATTEMPTS.invalidate();"), "local-data wipe supersedes logins");
    let account = wipe.find("let cur_uin = session.lock().await").expect("the account to wipe is read");
    assert!(account < wipe.find("flush(").expect("waits"), "before waiting, during which the login may end");
    assert_eq!(wipe.matches("let cur_uin").count(), 1);
}

#[test]
fn password_login_without_login_info_reports_failure() {
    let w = src("src/app_core/worker.rs");
    let pw = arm(&w, "WorkerCmd::LoginPassword { phone, pass } => {", "            }));");
    let missing = pw.find("let Some(cfg) = cfg else {\n").expect("missing login info handled");
    let report = pw[missing..]
        .find("report_login_info_missing(ticket, &gui_tx_clone);")
        .expect("reported");
    let install = pw.find("install_login(").expect("install");
    assert!(missing + report < install, "the failure path leaves the session and generation untouched");
    let helper = arm(&w, "fn report_login_info_missing(", "\n}\n");
    assert!(helper.contains("send_login_event("), "a superseded attempt stays silent");
    assert!(helper.contains("GuiEvent::LoginFailed("), "LoginFailed sent");
    let send = arm(&w, "fn send_login_event(", "\n}\n");
    let gate = send.find("if LOGIN_ATTEMPTS.is_current(ticket) {").expect("events gated by the attempt");
    assert!(gate < send.find("gui_tx.send(GuiEvent::ForLoginAttempt").expect("send"), "gated send");
    assert!(pw.contains("crate::login::login_info_data(&info)"), "only an object `data` is applied");
    assert!(helper.contains("LoginFailure::account_info_missing()"), "fixed Vietnamese message (see login_error)");
    assert!(!helper.contains("{e}") && !helper.contains("to_string()"), "no server text reaches the GUI");
    assert!(!helper.contains("replace_poll_generation") && !helper.contains("session"), "session untouched");
}

#[test]
fn stale_attempts_cannot_send_progress_or_failure() {
    let w = src("src/app_core/worker.rs");
    let qr = arm(&w, "async fn request_qr_login(", "current_qr_task = Some(handle);");
    let task = qr.split_once("tokio::spawn(async move {").expect("task").1;
    for ungated in [".send(GuiEvent::Qr", ".send(GuiEvent::StatusUpdate", ".send(GuiEvent::LoginSuccess"] {
        assert!(!task.contains(ungated), "`{ungated}` must go through send_login_event or install_login");
    }
    for ev in ["GuiEvent::StatusUpdate(", "GuiEvent::QrReady {", "GuiEvent::QrScanned {"] {
        let at = task.find(ev).unwrap_or_else(|| panic!("{ev}"));
        assert!(task[..at].rfind("send_login_event(").is_some_and(|s| at - s < 400), "{ev} gated by the attempt");
    }
    assert_eq!(task.matches("GuiEvent::QrFailed(").count(), task.matches("send_login_event(").count() - 3, "every QrFailed gated");
    let pw = arm(&w, "WorkerCmd::LoginPassword { phone, pass } => {", "            }));");
    let abort = pw.find("abort_pending_login_tasks(").expect("password login aborts the QR task");
    assert!(abort < pw.find("LOGIN_ATTEMPTS.begin()").expect("begin"));
    assert!(pw.contains("let failure = crate::login_error::LoginFailure::classify(&e);"), "auth failure classified");
    let failed = pw.find("GuiEvent::LoginFailed(failure)").expect("auth failure");
    assert!(pw[..failed].rfind("send_login_event(").is_some_and(|s| failed - s < 400), "password failure gated");
}

#[test]
fn a_retired_code_leaves_the_screen() {
    let gui = src("src/gui.rs");
    for retire in ["self.login.submit_password();", "self.login.switch_failed();"] {
        let after = gui.split_once(retire).unwrap_or_else(|| panic!("{retire}")).1;
        assert!(after.trim_start().starts_with("self.drop_retired_qr();"), "{retire} frees the picture");
    }
    assert!(arm(&gui, "fn drop_retired_qr(", "\n    }\n").contains("self.qr_texture = None;"));
}

#[test]
fn login_events_carry_their_attempt_and_the_gui_checks_it_first() {
    let w = src("src/app_core/worker.rs");
    let send = arm(&w, "fn send_login_event(", "\n}\n");
    assert!(send.contains("GuiEvent::ForLoginAttempt { attempt: ticket, event: Box::new(event) }"), "progress and failures are tagged");
    let install = arm(&w, "async fn install_login(", "\n}\n");
    let tagged = install.find("GuiEvent::ForLoginAttempt {").expect("success is tagged");
    assert!(install[tagged..].contains("attempt: ticket,") && install[tagged..].contains("GuiEvent::LoginSuccess {"));
    let gui = src("src/gui.rs");
    let recv = gui.find("let Ok(event) = self.event_rx.try_recv() else {").expect("event loop");
    let recv = recv + gui[recv..].find("break;").expect("break");
    let filter = gui[recv..]
        .find("let Some(event) = accept_login_attempt_event(&crate::login_attempt::ATTEMPTS, event) else {")
        .expect("the GUI checks the attempt");
    assert!(!gui[recv..recv + filter].contains("self."), "checked before any state changes");
    let model = "src/app_core/model/login.rs";
    let mut sends = 0;
    for path in ["src/gui.rs", "src/gui/modals.rs", model] {
        let text = src(path);
        for (at, _) in text.match_indices("send(WorkerCmd::RequestQr)").chain(text.match_indices("send(WorkerCmd::LoginPassword {")) {
            let before = &text[..at];
            let line_start = before.rfind('\n').unwrap_or(0);
            let prev = before[..line_start].rsplit('\n').next().unwrap_or_default();
            let want = if text[at..].starts_with("send(WorkerCmd::RequestQr)") {
                "ATTEMPTS.invalidate_discarding_installed();"
            } else {
                "ATTEMPTS.invalidate();"
            };
            assert_eq!(prev.trim(), want, "{path}: a new login retires queued events first");
            assert_eq!(path, model, "logins are requested in one place");
            sends += 1;
        }
    }
    assert_eq!(sends, 2, "one QR request and one password login");
}

#[test]
fn every_session_clear_forgets_the_installed_attempt_under_the_lock() {
    let w = src("src/app_core/worker.rs");
    assert!(!w.contains("RetireInstalledLogin") && !w.contains("retire_if_installed"), "no retirement path");
    let abort = arm(&w, "fn abort_pending_login_tasks(", "\n}\n");
    assert!(!abort.contains("clear_installed"), "the marker changes only under the session lock");
    let sites = [
        ("async fn reset_worker_session_state(", "let mut s = session.lock().await;", "LOGIN_ATTEMPTS.clear_installed(&mut s);\n        s.logout();"),
        ("async fn forget_lock_and_sign_out_all_in(", "let mut s = session.lock().await;", "LOGIN_ATTEMPTS.clear_installed(&mut s);\n        s.logout();"),
        ("WorkerCmd::SwitchAccount { target_uin, seq } => {", "let mut s = session.lock().await;", "LOGIN_ATTEMPTS.clear_installed(&mut s);\n                            *s = fresh;"),
        ("async fn request_qr_login(", "let mut s = session_clone.lock().await;", "LOGIN_ATTEMPTS.clear_installed(&mut s);\n            s.logout();"),
    ];
    for (start, lock, clear) in sites {
        let body = arm(&w, start, "\n}\n");
        let l = body.find(lock).unwrap_or_else(|| panic!("{start}: lock"));
        assert!(body[l..].contains(clear), "{start}: marker cleared under the guard that changes the session");
    }
    assert_eq!(w.matches("LOGIN_ATTEMPTS.clear_installed(&mut sl);\n    sl.logout();").count(), 1, "the one expiry path");
    let gui = src("src/gui.rs");
    assert!(!gui.contains("RetireInstalled"), "the GUI never asks to retire sessions");
}
