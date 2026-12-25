//! F-T7-7: every session expiry must check, inside the session lock, that the poll generation
//! the failing request was made with is still the live one. An account stamp alone is not
//! enough: a stale verdict about earlier credentials of the same UIN would sign out
//! credentials installed after the request started.

fn worker() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/app_core/worker.rs"))
        .unwrap_or_default()
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> &'a str {
    let Some(a) = s.find(start) else { return "" };
    let rest = &s[a..];
    let b = rest[start.len()..].find(end).map_or(rest.len(), |i| i + start.len());
    &rest[..b]
}

#[test]
fn the_account_only_expiry_no_longer_exists() {
    let w = worker();
    assert!(!w.is_empty());
    assert!(!w.contains("async fn expire_if_current("), "only the generation-checked expiry remains");
    assert!(!w.contains("expire_if_current(&"), "no caller expires on the account stamp alone");
}

#[test]
fn every_expiry_caller_passes_its_own_generation() {
    let w = worker();
    assert_eq!(w.matches("expire_if_current_gen(&session_clone, &origin, &gen).await").count(), 4);
    assert_eq!(w.matches("expire_if_current_gen(&session, &origin, &gen).await").count(), 1);
    assert_eq!(w.matches("expire_if_current_gen(").count(), 6, "one definition and five callers");
}

#[test]
fn the_generation_check_happens_inside_the_session_lock() {
    let w = worker();
    let body = between(&w, "async fn expire_if_current_gen(", "\n}\n");
    let lock = body.find("let mut sl = session.lock().await;").unwrap_or(usize::MAX);
    let check = body.find("POLL_STATE.is_current(gen)").unwrap_or(usize::MAX);
    let expire = body.find("sl.mark_expired();").unwrap_or(usize::MAX);
    assert!(lock < check && check < expire, "{body}");
}

#[test]
fn the_sticker_send_captures_its_generation_with_its_snapshot() {
    let w = worker();
    let arm = between(&w, "if stale_origin(&s, &origin, \"sticker send\")", "WorkerCmd::ReloginAfterExpiry");
    assert!(arm.contains("expire_if_current_gen(&session_clone, &origin, &gen).await"), "{arm}");
    let i = w.find("if stale_origin(&s, &origin, \"sticker send\")").unwrap_or(0);
    let head = &w[i.saturating_sub(320)..i];
    assert!(
        head.contains("let (s, gen) = {")
            && head.contains("let g = session_clone.lock().await;")
            && head.contains("(g.clone(), POLL_STATE.current())"),
        "snapshot and generation are read under one session lock: {head}"
    );
}
