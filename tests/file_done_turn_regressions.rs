//! F-T7-4: the file-done registry is keyed by the account activation that started the upload.
//! A control batch of another activation never resolves a waiter, and entries of a turn that is
//! no longer active are dropped. Pure registry logic plus a source scan; no network.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::chat::FileDoneRegistry;

fn ev(file_id: &str, url: &str) -> Vec<(String, String)> {
    vec![(file_id.to_string(), url.to_string())]
}

#[test]
fn same_turn_event_resolves_its_waiter() {
    let a = AccountStamp::new("111", 1);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let mut rx = reg.register(&a, "f1", &a, now);
    assert_eq!(reg.dispatch(&a, ev("f1", "https://x/1"), &a, now), 1);
    assert_eq!(rx.try_recv().ok().as_deref(), Some("https://x/1"));
    assert_eq!(reg.pending(), (0, 0));
}

#[test]
fn other_account_event_does_not_resolve_and_is_not_kept() {
    let a = AccountStamp::new("111", 1);
    let b = AccountStamp::new("222", 2);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let mut rx = reg.register(&a, "f1", &a, now);
    assert_eq!(reg.dispatch(&b, ev("f1", "https://evil/1"), &a, now), 0);
    assert!(rx.try_recv().is_err());
    assert_eq!(reg.pending(), (1, 0), "a foreign batch is neither delivered nor kept");
}

#[test]
fn stale_dispatcher_after_switch_delivers_nothing() {
    let a = AccountStamp::new("111", 1);
    let b = AccountStamp::new("222", 2);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let mut rx_b = reg.register(&b, "f1", &b, now);
    assert_eq!(reg.dispatch(&a, ev("f1", "https://old/1"), &b, now), 0);
    assert!(rx_b.try_recv().is_err());
    assert_eq!(reg.pending(), (1, 0));
}

#[test]
fn same_uin_new_epoch_drops_old_waiter_and_early_events() {
    let a1 = AccountStamp::new("111", 1);
    let a3 = AccountStamp::new("111", 3);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let mut rx_old = reg.register(&a1, "f1", &a1, now);
    assert_eq!(reg.dispatch(&a1, ev("f2", "https://x/2"), &a1, now), 0);
    assert_eq!(reg.pending(), (1, 1));
    let mut rx_new = reg.register(&a3, "f2", &a3, now);
    assert!(rx_old.try_recv().is_err(), "the old turn's waiter is dropped");
    assert!(rx_new.try_recv().is_err(), "an early event of the old turn is not claimed");
    assert_eq!(reg.pending(), (1, 0));
}

#[test]
fn early_event_is_claimed_by_a_late_waiter_of_the_same_turn() {
    let a = AccountStamp::new("111", 1);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    assert_eq!(reg.dispatch(&a, ev("f1", "https://x/1"), &a, now), 0);
    let mut rx = reg.register(&a, "f1", &a, now);
    assert_eq!(rx.try_recv().ok().as_deref(), Some("https://x/1"));
    assert_eq!(reg.pending(), (0, 0));
}

#[test]
fn early_event_expires() {
    let a = AccountStamp::new("111", 1);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    reg.dispatch(&a, ev("f1", "https://x/1"), &a, now);
    let later = now + std::time::Duration::from_secs(121);
    let mut rx = reg.register(&a, "f1", &a, later);
    assert!(rx.try_recv().is_err());
}

#[test]
fn waiter_of_an_inactive_turn_resolves_with_error_at_once() {
    let a = AccountStamp::new("111", 1);
    let b = AccountStamp::new("222", 2);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let mut rx = reg.register(&a, "f1", &b, now);
    assert!(matches!(rx.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Closed)));
    assert_eq!(reg.pending(), (0, 0));
}

#[test]
fn forget_removes_only_the_owner_waiter() {
    let a = AccountStamp::new("111", 1);
    let now = std::time::Instant::now();
    let mut reg = FileDoneRegistry::default();
    let _rx = reg.register(&a, "f1", &a, now);
    reg.forget(&AccountStamp::new("111", 2), "f1");
    assert_eq!(reg.pending(), (1, 0));
    reg.forget(&a, "f1");
    assert_eq!(reg.pending(), (0, 0));
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

#[test]
fn every_dispatcher_passes_the_turn_that_received_the_batch() {
    let worker = src("src/app_core/worker.rs");
    assert!(worker.contains("crate::chat::dispatch_file_done_controls(\n"));
    assert!(worker.contains("&crate::account_manager::AccountStamp::new(ws_uin.clone(), ws_gen),\n                                                data_node,"));
    assert!(worker.contains("let batch = raw.apply(&poll_stamp);"));
    let chat = src("src/chat.rs");
    assert!(!chat.contains("wait_for_file_done(fid,"), "uploads wait with their session's turn");
    assert_eq!(chat.matches("wait_for_file_done(s, ").count(), 2);
}
