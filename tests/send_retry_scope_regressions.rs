//! `Session::send` retries a failed GET on the same host after 150 ms. The retry is sent only
//! while the account context it started in is unchanged: same active account and epoch, no
//! credential wipe since, and no account switch under way.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::session::RetryScope;

fn scope(uin: &str, epoch: u64, wipe: u64, switching: bool) -> RetryScope {
    RetryScope::new(AccountStamp::new(uin, epoch), wipe, switching)
}

#[test]
fn an_unchanged_context_allows_the_retry() {
    assert!(scope("111", 4, 2, false).allows_retry(&scope("111", 4, 2, false)));
    assert!(scope("", 0, 0, false).allows_retry(&scope("", 0, 0, false)), "signed-out requests (QR) still retry");
}

#[test]
fn a_switch_or_sign_out_between_the_attempts_drops_the_retry() {
    let start = scope("111", 4, 2, false);
    assert!(!start.allows_retry(&scope("222", 5, 2, false)), "another account is active");
    assert!(!start.allows_retry(&scope("111", 5, 2, false)), "the same account was activated again");
    assert!(!start.allows_retry(&scope("", 5, 2, false)), "signed out");
    assert!(!start.allows_retry(&scope("111", 4, 3, false)), "saved credentials were wiped");
    assert!(!start.allows_retry(&scope("111", 4, 2, true)), "a switch is under way");
    assert!(!scope("111", 4, 2, true).allows_retry(&scope("111", 4, 2, true)), "started during a switch");
}

#[test]
fn the_same_host_retry_is_gated_by_the_scope_captured_before_the_first_attempt() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/session.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    let capture = src.find("let retry_scope = RetryScope::capture();").expect("scope captured");
    let first = src.find("let mut resp_result = build_request().send().await;").expect("first attempt");
    let sleep = src.find("tokio::time::sleep(std::time::Duration::from_millis(150)).await;").expect("retry");
    let gate = src.find("retry_scope.allows_retry(&RetryScope::capture())").expect("retry gated");
    assert!(capture < first && first < sleep && sleep < gate, "capture, first try, wait, then check before the retry");
}
