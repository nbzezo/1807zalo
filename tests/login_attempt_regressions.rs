//! E10: one login-attempt generation shared by QR and password sign-in. Only the newest attempt
//! may install its session; a switch, logout or wipe supersedes every pending one; the check,
//! the installation and the generation replacement share one critical section. No network.

use std::sync::Arc;
use std::time::Duration;

use zalo_rust::generation_cell::GenerationCell;
use zalo_rust::login_attempt::{publish_if_current, LoginAttempts};

/// Stand-in for a session: the account and which attempt produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FakeSession {
    uin: &'static str,
    token: &'static str,
}

const SIGNED_OUT: FakeSession = FakeSession { uin: "", token: "" };

#[tokio::test]
async fn newer_attempt_wins_even_when_the_older_finishes_last() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let qr = attempts.begin();
    let password = attempts.begin();
    let fresh = FakeSession { uin: "200", token: "password" };
    assert_eq!(publish_if_current(&shared, &attempts, password, fresh.clone(), |s| s.uin).await, Some("200"));
    let stale = FakeSession { uin: "100", token: "qr" };
    assert_eq!(publish_if_current(&shared, &attempts, qr, stale, |s| s.uin).await, None);
    assert_eq!(*shared.lock().await, fresh, "the superseded QR login did not overwrite the newer account");
}

#[tokio::test]
async fn an_older_attempt_cannot_publish_before_the_newer_one_either() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let old = attempts.begin();
    let _new = attempts.begin();
    let mut ran = false;
    let out = publish_if_current(&shared, &attempts, old, FakeSession { uin: "1", token: "old" }, |_| ran = true).await;
    assert_eq!(out, None);
    assert!(!ran, "nothing (generation replacement, activation) runs for a superseded attempt");
    assert_eq!(*shared.lock().await, SIGNED_OUT);
}

#[tokio::test]
async fn switch_logout_or_wipe_supersedes_a_pending_attempt() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(FakeSession { uin: "300", token: "switched-to" });
    let pending = attempts.begin();
    attempts.invalidate();
    let out = publish_if_current(&shared, &attempts, pending, FakeSession { uin: "100", token: "late" }, |_| ()).await;
    assert_eq!(out, None);
    assert_eq!(shared.lock().await.token, "switched-to", "the account switched to stays active");
    let next = attempts.begin();
    assert!(attempts.is_current(next), "a new attempt after the switch may publish");
}

#[tokio::test]
async fn same_uin_relogin_is_decided_by_attempt_not_by_account() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let first = attempts.begin();
    let second = attempts.begin();
    let newer = FakeSession { uin: "42", token: "second" };
    assert!(publish_if_current(&shared, &attempts, second, newer.clone(), |_| ()).await.is_some());
    let older = FakeSession { uin: "42", token: "first" };
    assert!(publish_if_current(&shared, &attempts, first, older, |_| ()).await.is_none());
    assert_eq!(*shared.lock().await, newer, "same account, but the older credentials lost");
}

#[tokio::test]
async fn install_runs_while_the_session_guard_is_held() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let ticket = attempts.begin();
    let held = publish_if_current(&shared, &attempts, ticket, FakeSession { uin: "7", token: "t" }, |s| {
        (s.uin, shared.try_lock().is_err())
    })
    .await;
    assert_eq!(held, Some(("7", true)), "install sees the new session and nobody else can take the lock");
}

#[tokio::test]
async fn install_and_generation_capture_are_atomic_for_each_attempt() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let cell = GenerationCell::new(0u32);
    let install = |s: &FakeSession| {
        cell.replace(0);
        (s.token, cell.current())
    };
    let a = attempts.begin();
    let (_, gen_a) = publish_if_current(&shared, &attempts, a, FakeSession { uin: "42", token: "a" }, install)
        .await
        .expect("a is current");
    assert!(cell.is_current(&gen_a), "the generation captured at installation is the live one");
    let b = attempts.begin();
    let (_, gen_b) = publish_if_current(&shared, &attempts, b, FakeSession { uin: "42", token: "b" }, install)
        .await
        .expect("b is current");
    assert!(!cell.is_current(&gen_a), "a same-UIN relogin retires the older login's cursor");
    assert!(cell.is_current(&gen_b));
}

#[tokio::test(start_paused = true)]
async fn the_lock_is_free_while_authentication_is_suspended() {
    let attempts = Arc::new(LoginAttempts::new());
    let shared = Arc::new(tokio::sync::Mutex::new(SIGNED_OUT));
    let (auth_started_tx, auth_started_rx) = tokio::sync::oneshot::channel::<()>();
    let (auth_done_tx, auth_done_rx) = tokio::sync::oneshot::channel::<()>();
    let slow = attempts.begin();
    let task = tokio::spawn({
        let attempts = Arc::clone(&attempts);
        let shared = Arc::clone(&shared);
        async move {
            let mut copy = shared.lock().await.clone();
            let _ = auth_started_tx.send(());
            let _ = auth_done_rx.await;
            copy.uin = "100";
            copy.token = "slow";
            publish_if_current(&shared, &attempts, slow, copy, |_| ()).await
        }
    });
    auth_started_rx.await.expect("auth started");
    let guard = tokio::time::timeout(Duration::from_millis(1), shared.lock()).await;
    assert!(guard.is_ok(), "other commands get the session while a login waits on the network");
    drop(guard);
    let fast = attempts.begin();
    let winner = FakeSession { uin: "200", token: "fast" };
    assert!(publish_if_current(&shared, &attempts, fast, winner.clone(), |_| ()).await.is_some());
    let _ = auth_done_tx.send(());
    assert_eq!(task.await.expect("join"), None, "the slow attempt finished last and lost");
    assert_eq!(*shared.lock().await, winner);
}

#[tokio::test]
async fn success_is_published_inside_the_guarded_section_in_installation_order() {
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(&'static str, bool)>();
    let publish = |s: &FakeSession| {
        let _ = tx.send((s.token, shared.try_lock().is_err()));
    };
    let older = attempts.begin();
    let newer = attempts.begin();
    assert!(publish_if_current(&shared, &attempts, newer, FakeSession { uin: "42", token: "newer" }, publish).await.is_some());
    assert!(publish_if_current(&shared, &attempts, older, FakeSession { uin: "42", token: "older" }, publish).await.is_none());
    let third = attempts.begin();
    assert!(publish_if_current(&shared, &attempts, third, FakeSession { uin: "7", token: "third" }, publish).await.is_some());
    drop(tx);
    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }
    assert_eq!(events, vec![("newer", true), ("third", true)], "only installed logins announce success, under the guard, in order");
}

#[test]
fn login_info_config_must_be_an_object() {
    use serde_json::json;
    use zalo_rust::login::login_info_data;
    assert!(login_info_data(&json!({"error_code": 0, "data": {"uid": "1"}})).is_some());
    assert!(login_info_data(&json!({"error_code": 0, "data": null})).is_none());
    assert!(login_info_data(&json!({"error_code": 0, "data": "x"})).is_none());
    assert!(login_info_data(&json!({"error_code": 0, "data": [1]})).is_none());
    assert!(login_info_data(&json!({"error_code": 0})).is_none());
    assert!(login_info_data(&json!(null)).is_none());
}

/// Wraps `event` as the worker does.
fn tagged(attempt: zalo_rust::login_attempt::LoginTicket, event: zalo_rust::app_core::events::GuiEvent) -> zalo_rust::app_core::events::GuiEvent {
    zalo_rust::app_core::events::GuiEvent::ForLoginAttempt { attempt, event: Box::new(event) }
}

fn success(uin: &str) -> zalo_rust::app_core::events::GuiEvent {
    zalo_rust::app_core::events::GuiEvent::LoginSuccess { name: "N".into(), uin: uin.into(), avatar: None }
}

fn delivered_uin(event: Option<zalo_rust::app_core::events::GuiEvent>) -> Option<String> {
    match event {
        Some(zalo_rust::app_core::events::GuiEvent::LoginSuccess { uin, .. }) => Some(uin),
        _ => None,
    }
}

/// Mirrors the worker's clearing steps (logout, new-QR clear, switch install, expiry, forget):
/// the marker is cleared under the same guard that changes the session.
async fn clear_session(shared: &tokio::sync::Mutex<FakeSession>, attempts: &LoginAttempts, next: FakeSession) {
    let mut guard = shared.lock().await;
    attempts.clear_installed(&mut guard);
    *guard = next;
}

#[test]
fn progress_and_failures_of_a_replaced_attempt_are_dropped_when_consumed() {
    use zalo_rust::app_core::events::GuiEvent;
    use zalo_rust::app_core::events::accept_login_attempt_event;
    let attempts = LoginAttempts::new();
    let qr = attempts.begin();
    let queued_failure = tagged(qr, GuiEvent::QrFailed("hết hạn".into()));
    attempts.invalidate();
    let password = attempts.begin();
    assert!(accept_login_attempt_event(&attempts, queued_failure).is_none(), "a QR failure cannot clear the newer attempt's progress");
    let sai = zalo_rust::login_error::LoginFailure {
        kind: zalo_rust::login_error::LoginFailureKind::Rejected { code: 1 },
        detail: "sai".into(),
    };
    match accept_login_attempt_event(&attempts, tagged(password, GuiEvent::LoginFailed(sai.clone()))) {
        Some(GuiEvent::LoginFailed(failure)) => assert_eq!(failure, sai),
        _ => panic!("the current attempt's event is delivered unwrapped"),
    }
    assert!(
        matches!(accept_login_attempt_event(&attempts, GuiEvent::StatusUpdate("x".into())), Some(GuiEvent::StatusUpdate(_))),
        "events of no attempt pass through"
    );
}

/// A (QR) installs and queues its success; password B is submitted before the GUI reads it;
/// B fails. A really is installed, so the GUI shows A, matching the worker.
#[tokio::test]
async fn installed_success_is_delivered_even_when_a_password_attempt_starts_and_fails() {
    use zalo_rust::app_core::events::GuiEvent;
    use zalo_rust::app_core::events::accept_login_attempt_event;
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let a = attempts.begin();
    let queued = publish_if_current(&shared, &attempts, a, FakeSession { uin: "100", token: "qr" }, |s| tagged(a, success(s.uin)))
        .await
        .expect("A installs");
    attempts.invalidate();
    let b = attempts.begin();
    assert_eq!(delivered_uin(accept_login_attempt_event(&attempts, queued)).as_deref(), Some("100"), "GUI signs in as the installed A");
    let failed = accept_login_attempt_event(&attempts, tagged(b, GuiEvent::LoginFailed(zalo_rust::login_error::LoginFailure::account_info_missing())));
    assert!(matches!(failed, Some(GuiEvent::LoginFailed(_))), "B's failure is shown (it only clears progress)");
    assert_eq!(shared.lock().await.uin, "100", "the worker is still A, like the GUI");
}

/// A installs and queues its success, then the user asks for another QR: the GUI discards A at
/// once, and the worker's new-QR step clears the session and the marker under the lock.
#[tokio::test]
async fn a_new_qr_request_discards_a_queued_success_before_and_after_the_clear() {
    use zalo_rust::app_core::events::accept_login_attempt_event;
    let attempts = LoginAttempts::new();
    let shared = tokio::sync::Mutex::new(SIGNED_OUT);
    let a = attempts.begin();
    let queued = publish_if_current(&shared, &attempts, a, FakeSession { uin: "100", token: "qr" }, |s| tagged(a, success(s.uin)))
        .await
        .expect("A installs");
    let queued_late = tagged(a, success("100"));
    attempts.invalidate_discarding_installed();
    assert!(accept_login_attempt_event(&attempts, queued).is_none(), "consumed before the worker cleared: still dropped");
    let _b = attempts.begin();
    clear_session(&shared, &attempts, SIGNED_OUT).await;
    assert!(accept_login_attempt_event(&attempts, queued_late).is_none(), "consumed after the clear: dropped");
    assert_eq!(*shared.lock().await, SIGNED_OUT);
}

/// A switch installs another account while a login is about to publish. Whatever the order,
/// the marker never names an attempt whose session is not the shared one.
#[tokio::test]
async fn switch_interleaving_never_leaves_the_marker_on_the_wrong_session() {
    use zalo_rust::app_core::events::accept_login_attempt_event;
    let attempts = std::sync::Arc::new(LoginAttempts::new());
    let shared = std::sync::Arc::new(tokio::sync::Mutex::new(SIGNED_OUT));
    let switched = FakeSession { uin: "300", token: "switched" };

    // Login publishes first, then the switch replaces it.
    let a = attempts.begin();
    let queued = publish_if_current(&shared, &attempts, a, FakeSession { uin: "100", token: "a" }, |s| tagged(a, success(s.uin)))
        .await
        .expect("A installs");
    attempts.invalidate();
    clear_session(&shared, &attempts, switched.clone()).await;
    assert!(accept_login_attempt_event(&attempts, queued).is_none(), "A's success cannot sign the GUI into A over the switch");

    // The switch holds the lock while a login waits to publish: the login is refused.
    let b = attempts.begin();
    let (locked_tx, locked_rx) = tokio::sync::oneshot::channel::<()>();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let switch = tokio::spawn({
        let attempts = std::sync::Arc::clone(&attempts);
        let shared = std::sync::Arc::clone(&shared);
        let switched = switched.clone();
        async move {
            let mut guard = shared.lock().await;
            attempts.invalidate();
            let _ = locked_tx.send(());
            let _ = release_rx.await;
            attempts.clear_installed(&mut guard);
            *guard = switched;
        }
    });
    locked_rx.await.expect("switch holds the lock");
    let login = tokio::spawn({
        let attempts = std::sync::Arc::clone(&attempts);
        let shared = std::sync::Arc::clone(&shared);
        async move { publish_if_current(&shared, &attempts, b, FakeSession { uin: "200", token: "b" }, |s| tagged(b, success(s.uin))).await }
    });
    tokio::task::yield_now().await;
    let _ = release_tx.send(());
    switch.await.expect("switch");
    assert!(login.await.expect("login").is_none(), "B was superseded while waiting for the lock");
    assert_eq!(*shared.lock().await, switched);
    assert!(!attempts.is_installed(a) && !attempts.is_installed(b), "no marker names a session that is not installed");
}
