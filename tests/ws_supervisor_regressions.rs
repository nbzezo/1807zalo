//! E2 (A4): decisions of the GUI's `zpw_ws` supervisor and of background listeners after the
//! server refuses a session over the socket. Pure functions only; no network.

use std::time::Duration;

use zalo_rust::background_accounts::should_listen;
use zalo_rust::session::{LoginInfo, Session, SessionStatus};
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::ws_supervisor::{
    cooldown_after, next_cooldown, rejection_action, should_spawn, wanted_identity, LinkIdentity,
    RejectionAction, MAX_REJECTION_COOLDOWN, REJECTION_COOLDOWN,
};

fn id(uin: &str, epoch: u64, sek: &str) -> LinkIdentity {
    LinkIdentity::new(uin, epoch, 0, sek)
}

#[test]
fn identity_changes_with_account_activation_or_cookie() {
    let a = id("111", 1, "sek-a");
    assert_eq!(a, id("111", 1, "sek-a"));
    assert_ne!(a, id("222", 1, "sek-a"), "other account");
    assert_ne!(a, id("111", 3, "sek-a"), "A -> B -> A is a new activation");
    assert_ne!(a, id("111", 1, "sek-b"), "same account, new credentials");
    assert_ne!(a, LinkIdentity::new("111", 1, 1, "sek-a"), "same cookie, new sign-in generation");
    assert_eq!(a.stamp().uin, "111");
    assert_eq!(a.stamp().epoch, 1);
}

#[test]
fn identity_debug_never_shows_the_cookie_or_the_uin() {
    let shown = format!("{:?}", id("84901234567", 7, "very-secret-zpw-sek"));
    assert!(!shown.contains("very-secret"), "{shown}");
    assert!(!shown.contains("84901234567"), "{shown}");
}

#[test]
fn a_socket_only_runs_for_the_active_account() {
    let active = AccountStamp::new("111", 4);
    assert_eq!(
        wanted_identity(Some("111"), "sek", &active, 2),
        Some(LinkIdentity::new("111", 4, 2, "sek"))
    );
    // The add-account screen cleared the active account; A's session is still loaded.
    assert_eq!(wanted_identity(Some("111"), "sek", &AccountStamp::new("", 5), 2), None);
    assert_eq!(wanted_identity(Some("111"), "sek", &AccountStamp::new("222", 5), 2), None);
    assert_eq!(wanted_identity(None, "sek", &active, 2), None);
    assert_eq!(wanted_identity(Some(""), "sek", &AccountStamp::new("", 4), 2), None);
    assert_eq!(wanted_identity(Some("111"), "", &active, 2), None);
}

#[test]
fn cooldown_doubles_and_is_capped() {
    assert_eq!(cooldown_after(1), REJECTION_COOLDOWN);
    assert_eq!(cooldown_after(2), REJECTION_COOLDOWN * 2);
    assert_eq!(cooldown_after(3), REJECTION_COOLDOWN * 4);
    assert_eq!(cooldown_after(50), MAX_REJECTION_COOLDOWN);
    assert_eq!(cooldown_after(u32::MAX), MAX_REJECTION_COOLDOWN);
    assert_eq!(cooldown_after(0), REJECTION_COOLDOWN);
}

#[tokio::test(start_paused = true)]
async fn strikes_accumulate_only_for_the_same_identity() {
    let now = tokio::time::Instant::now();
    let a = id("111", 1, "s");
    let first = next_cooldown(None, &a, now);
    assert_eq!(first.strikes, 1);
    assert_eq!(first.until, now + REJECTION_COOLDOWN);
    let second = next_cooldown(Some(&first), &a, now);
    assert_eq!(second.strikes, 2);
    assert_eq!(second.until, now + REJECTION_COOLDOWN * 2);
    let other = next_cooldown(Some(&second), &id("111", 1, "fresh"), now);
    assert_eq!(other.strikes, 1, "new credentials start over");
    let regen = next_cooldown(Some(&second), &LinkIdentity::new("111", 1, 9, "s"), now);
    assert_eq!(regen.strikes, 1, "a new generation starts over");
}

#[tokio::test(start_paused = true)]
async fn only_the_rejected_identity_waits() {
    let now = tokio::time::Instant::now();
    let a = id("111", 1, "s");
    let b = id("222", 2, "t");
    let cd = next_cooldown(None, &a, now);

    // Nothing running: A waits out its cooldown, B starts at once.
    assert!(!should_spawn(None, &a, Some(&cd), now));
    assert!(should_spawn(None, &b, Some(&cd), now));
    assert!(should_spawn(None, &a, Some(&cd), now + REJECTION_COOLDOWN));
    // A switch back to A during the cooldown is a new activation: it starts at once.
    assert!(should_spawn(None, &id("111", 3, "s"), Some(&cd), now));
    // A fresh sign-in of A (same cookie, new generation) is not held by A's cooldown.
    assert!(should_spawn(None, &LinkIdentity::new("111", 1, 5, "s"), Some(&cd), now));

    // A socket already running for the wanted identity is kept.
    assert!(!should_spawn(Some(&b), &b, None, now));
    // Same account but the generation was replaced (fresh login): replace it.
    assert!(should_spawn(Some(&b), &LinkIdentity::new("222", 2, 1, "t"), None, now));
    // A socket of another identity is replaced.
    assert!(should_spawn(Some(&a), &b, None, now));
}

#[test]
fn http_verdict_policy() {
    assert_eq!(rejection_action(SessionStatus::Expired, true, false), RejectionAction::Expire);
    assert_eq!(rejection_action(SessionStatus::Valid, true, false), RejectionAction::Cooldown);
    assert_eq!(
        rejection_action(SessionStatus::Unreachable, true, false),
        RejectionAction::Cooldown
    );
    for v in [SessionStatus::Expired, SessionStatus::Valid, SessionStatus::Unreachable] {
        assert_eq!(rejection_action(v, false, false), RejectionAction::Discard, "{v:?}");
        assert_eq!(rejection_action(v, false, true), RejectionAction::Discard, "{v:?}");
        // While the GUI is still applying a switch, nothing may expire yet.
        assert_eq!(rejection_action(v, true, true), RejectionAction::Defer, "{v:?}");
    }
}

#[test]
fn every_generation_replacement_gets_a_new_id() {
    let cell = zalo_rust::generation_cell::GenerationCell::<u8>::default();
    let (id0, s0) = cell.current_with_id();
    assert!(std::sync::Arc::ptr_eq(&s0, &cell.current()));
    cell.replace(1);
    let (id1, s1) = cell.current_with_id();
    cell.replace(2);
    let (id2, _) = cell.current_with_id();
    assert!(id0 < id1 && id1 < id2);
    assert!(!cell.is_current(&s0) && !cell.is_current(&s1));
}

fn worker_src() -> String {
    std::fs::read_to_string("src/gui/worker.rs")
        .expect("worker source")
        .replace("\r\n", "\n")
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let i = s.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &s[i..];
    let j = rest[start.len()..].find(end).unwrap_or_else(|| panic!("missing {end}")) + start.len();
    &rest[..j]
}

#[test]
fn worker_wiring_keeps_the_generation_guards() {
    let w = worker_src();
    let replace = between(&w, "fn replace_poll_generation() {", "\n}\n");
    assert!(
        replace.contains("crate::socket::revoke_active_owner();"),
        "a generation change must revoke the old account's outbound socket at once"
    );
    let snapshot = between(&w, "let (s_snap, wanted, wanted_gen, spawn_owner) = {", "\n                            };");
    assert!(snapshot.contains("let g = s_ws.lock().await;"), "{snapshot}");
    assert!(
        snapshot.contains("crate::socket::reserve_active_owner()"),
        "the owner is reserved under the session lock, so a stale snapshot cannot claim it"
    );
    let recv = between(&w, "Ok(Some(ev)) => {", "crate::reactions::trace_ws_payload(");
    assert!(recv.contains("!POLL_STATE.is_current(&l.gen)"), "{recv}");
    assert!(recv.contains("ev.cmd == crate::socket::CMD_AUTHEN"), "{recv}");
    let expire = between(&w, "async fn expire_if_current_gen(", "\n}\n");
    let guard = expire.find("!POLL_STATE.is_current(gen)").expect("generation guard");
    let switch = expire.find("SWITCH_IN_PROGRESS.load").expect("switch guard");
    let mark = expire.find("sl.mark_expired();").expect("mark");
    assert!(guard < mark && switch < mark, "{expire}");
    assert!(
        snapshot.contains("crate::ws_supervisor::wanted_identity("),
        "the identity requires the session's account to be the active one"
    );
    let gui = std::fs::read_to_string("src/gui.rs").expect("gui source").replace("\r\n", "\n");
    let applied = between(&gui, "                    self.switch_reconcile_tried = false;\n                    self.active_call = None;", "let switch_now");
    let install = applied.find("set_active_uin(&self.user_uin)").expect("install");
    let release = applied.find("crate::account_bind::finish_switch(seq);").expect("release");
    assert!(install < release, "the switch guard drops only after the identity is installed");
    let confirm = between(&w, "async fn confirm_ws_rejection(", "\n}\n");
    assert!(confirm.contains("RejectionAction::Defer"), "{confirm}");
    assert!(confirm.contains("SWITCH_IN_PROGRESS.load"), "{confirm}");
    let reserve = snapshot.find("reserve_active_owner()").expect("reserve");
    let recheck = snapshot[reserve..]
        .find("active_stamp() == stamp")
        .expect("the identity is checked again after reserving");
    assert!(snapshot[reserve + recheck..].contains("revoke_active_owner()"), "{snapshot}");
    for start in ["fn begin_add_account(&mut self) {", "fn reset_session_ui_after_logout(&mut self) {"] {
        let body = between(&gui, start, "\n    }\n");
        let clear = body.find("set_active_uin(\"\")").expect("identity cleared");
        assert!(
            body[clear..].contains("crate::socket::revoke_active_owner();"),
            "clearing the identity in {start} must revoke the socket at once"
        );
    }
}

fn signed_in() -> Session {
    let mut s = Session::new(false, false, false).expect("session");
    s.login = Some(LoginInfo { uin: "111".into(), ..Default::default() });
    s.zpw_sek = Some("cookie".into());
    s
}

#[test]
fn background_listener_skips_refused_sessions() {
    let s = signed_in();
    assert!(should_listen(&s));

    let mut no_cookie = signed_in();
    no_cookie.zpw_sek = Some(String::new());
    assert!(!should_listen(&no_cookie));

    let mut logged_out = signed_in();
    logged_out.login = None;
    assert!(!should_listen(&logged_out));

    let mut expired = signed_in();
    expired.mark_expired();
    assert!(!should_listen(&expired), "a refused snapshot is not retried in the background");
}

#[test]
fn cooldown_constants() {
    assert_eq!(REJECTION_COOLDOWN, Duration::from_secs(30));
    assert_eq!(MAX_REJECTION_COOLDOWN, Duration::from_secs(300));
}
