//! P7 round 2: the friend group (`reqstatus`, `lastOnline`, `sendreq`, `accept`, `undo`,
//! `reject`, `profile/get`) builds requests and opens responses through the shared call, and a
//! transport error keeps its original cause. No network.

use serde_json::json;
use zalo_rust::api_call::{api_host, classify_send_error, open_payload, ApiError};

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

#[derive(Debug)]
struct Net;
impl std::fmt::Display for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("connection reset")
    }
}
impl std::error::Error for Net {}

#[test]
fn a_transport_error_keeps_its_cause() {
    let err = classify_send_error(anyhow::Error::new(Net).context("GET p.example/api"));
    assert!(matches!(err, ApiError::Transport(_)), "{err:?}");
    let back = err.into_anyhow();
    assert!(back.chain().any(|c| c.downcast_ref::<Net>().is_some()), "cause lost: {back:#}");
}

#[test]
fn the_host_falls_back_and_drops_trailing_slashes() {
    assert_eq!(api_host("", "https://tt-friend-wpa.chat.zalo.me"), "https://tt-friend-wpa.chat.zalo.me");
    assert_eq!(api_host("https://f.example/", "https://x"), "https://f.example");
    assert_eq!(api_host("https://f.example", "https://x"), "https://f.example");
}

#[test]
fn the_payload_keeps_a_non_zero_code_for_the_caller() {
    let inner = json!({"error_code": 216, "error_message": "x"}).to_string();
    let b64 = zalo_rust::crypto::encode_aes(KEY, &inner).unwrap_or_default();
    assert_eq!(open_payload(json!({"error_code": 0, "data": b64}), KEY).ok(), Some(json!({"error_code": 216, "error_message": "x"})));
    let plain = json!({"error_code": 216, "error_message": "y"});
    assert_eq!(open_payload(plain.clone(), KEY).ok(), Some(plain), "a plain non-zero code is the caller's to read");
    let bad = open_payload(json!({"error_code": 0, "data": "bm90LWFlcw=="}), KEY);
    assert!(matches!(bad, Err(ApiError::Decrypt(_))), "{bad:?}");
}

#[test]
fn the_friend_group_uses_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    for name in [
        "pub async fn get_friend_request_status",
        "pub async fn get_user_online_status",
        "pub async fn send_friend_request",
        "pub async fn accept_friend_request",
        "pub async fn undo_friend_request",
        "pub async fn reject_friend_request",
        "pub async fn find_user_by_phone",
    ] {
        let at = src.find(name).unwrap_or_else(|| panic!("{name}"));
        let rest = &src[at..];
        let body = &rest[..rest.find("\n}\n").unwrap_or(rest.len())];
        assert!(!body.contains("maybe_decrypt(") && !body.contains("encoded_params("), "{name}");
        assert!(body.contains(".call_get_payload(") || body.contains(".call_post_payload("), "{name}");
    }
}
