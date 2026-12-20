//! A call signal retried on the next host must still belong to the account that sent it: the
//! failover loop asks a guard before every host after the first. No network: the request is a
//! closure that records the hosts it was given.

use std::cell::{Cell, RefCell};
use zalo_rust::account_manager::AccountStamp;
use zalo_rust::call::signal_failover_allowed;
use zalo_rust::session::Session;

fn refused() -> anyhow::Error {
    anyhow::anyhow!("connection refused")
}

#[tokio::test]
async fn a_refused_guard_stops_before_the_next_host() {
    let s = Session::new(false, false, false).unwrap();
    assert!(s.candidates("voice_call").len() >= 2, "voice_call has a fallback host");
    let hosts = RefCell::new(Vec::new());
    let guard_calls = Cell::new(0);
    let res = s
        .request_with_candidates_guarded(
            "voice_call",
            "/api/voicecall/request",
            || {
                guard_calls.set(guard_calls.get() + 1);
                false
            },
            |url| {
                hosts.borrow_mut().push(url);
                async { Err::<serde_json::Value, _>(refused()) }
            },
        )
        .await;
    let err = res.unwrap_err();
    assert!(format!("{err:#}").contains("Tài khoản đã đổi, không thử máy chủ dự phòng"), "{err:#}");
    assert!(format!("{err:#}").contains("connection refused"), "root cause kept: {err:#}");
    assert_eq!(hosts.borrow().len(), 1, "only the first host was tried");
    assert_eq!(guard_calls.get(), 1, "asked once, before the second host");
}

#[tokio::test]
async fn the_guard_is_asked_before_every_later_host() {
    let s = Session::new(false, false, false).unwrap();
    s.domains.remember_winner("auth", "https://wpa-test.zalo.me");
    let all = s.candidates("auth");
    assert!(all.len() >= 3, "auth has at least three hosts: {all:?}");
    let hosts = RefCell::new(Vec::new());
    let guard_calls = Cell::new(0);
    let res = s
        .request_with_candidates_guarded(
            "auth",
            "/x",
            || {
                guard_calls.set(guard_calls.get() + 1);
                guard_calls.get() == 1
            },
            |url| {
                hosts.borrow_mut().push(url);
                async { Err::<serde_json::Value, _>(refused()) }
            },
        )
        .await;
    assert!(res.is_err());
    assert_eq!(hosts.borrow().len(), 2, "second host allowed, third refused");
}

#[tokio::test]
async fn an_allowed_second_host_answers_and_stops_the_loop() {
    let s = Session::new(false, false, false).unwrap();
    let hosts = RefCell::new(Vec::new());
    let res = s
        .request_with_candidates_guarded("voice_call", "/x", || true, |url| {
            let n = {
                let mut h = hosts.borrow_mut();
                h.push(url);
                h.len()
            };
            async move {
                if n == 1 {
                    Err(refused())
                } else {
                    Ok(serde_json::json!({"error_code": 0}))
                }
            }
        })
        .await
        .unwrap();
    assert_eq!(res["error_code"], 0);
    assert_eq!(hosts.borrow().len(), 2);
}

#[tokio::test]
async fn an_unguarded_request_still_tries_every_host() {
    let s = Session::new(false, false, false).unwrap();
    let all = s.candidates("voice_call");
    let hosts = RefCell::new(Vec::new());
    let _ = s
        .request_with_candidates("voice_call", "/x", |url| {
            hosts.borrow_mut().push(url);
            async { Err::<serde_json::Value, _>(refused()) }
        })
        .await;
    assert_eq!(hosts.borrow().len(), all.len());
}

#[test]
fn failover_needs_the_same_activation_and_the_same_session_account() {
    let a1 = AccountStamp::new("111", 1);
    assert!(signal_failover_allowed(&a1, Some("111"), &a1, false));
    assert!(!signal_failover_allowed(&a1, Some("111"), &a1, true), "switch in flight");
    assert!(!signal_failover_allowed(&a1, Some("111"), &AccountStamp::new("222", 2), false), "switched to B");
    assert!(!signal_failover_allowed(&a1, Some("111"), &AccountStamp::new("111", 3), false), "A again, new epoch");
    let b2 = AccountStamp::new("222", 2);
    assert!(!signal_failover_allowed(&b2, Some("111"), &b2, false), "session of A while B is active");
    assert!(!signal_failover_allowed(&a1, None, &a1, false), "logged out session");
    let none = AccountStamp::new("", 1);
    assert!(!signal_failover_allowed(&none, Some("111"), &none, false), "no active account");
}

#[test]
fn voicecall_requests_go_through_the_guarded_failover() {
    let call = std::fs::read_to_string("src/call.rs").unwrap().replace("\r\n", "\n");
    let start = call.find("async fn voicecall_get(").expect("voicecall_get");
    let body = &call[start..start + call[start..].find("\n}\n").expect("end")];
    assert!(body.contains("crate::account_manager::active_stamp()"), "entry stamp taken");
    assert!(body.contains("get_endpoint_guarded(\"voice_call\""), "guarded failover");
    let guard = &body[body.find("get_endpoint_guarded(\"voice_call\"").unwrap()..];
    assert!(guard.contains("signal_failover_allowed(") && guard.contains("&crate::account_manager::active_stamp(),"), "active account read again per host");
    assert!(guard.contains("SWITCH_IN_PROGRESS.load("), "switch flag read again per host");
    assert!(!call.contains("get_endpoint(\"voice_call\""), "no unguarded voice_call request left");
}
