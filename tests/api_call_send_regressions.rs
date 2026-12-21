//! P7 round 4: message sends and status signals (typing, seen, reaction, delete for me, recall,
//! text, group text, quote, sticker, link) build requests through the shared call. Request text
//! stays byte for byte; message sends and reactions keep the old answer for a body that does not
//! decrypt (the raw envelope, not an error) because an error there reads as a certain failure and
//! the message (or a counted reaction) could be sent twice. No network.

use serde_json::json;
use zalo_rust::api_call::{encoded_post_path, encoded_post_url, open_sent_payload, ApiError};
use zalo_rust::message_model::DeliveryState;

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

#[test]
fn send_paths_match_the_hand_built_ones() {
    let common = "zpw_ver=1&zpw_type=30";
    let chat = "https://tt-chat3-wpa.api.zaloapp.com";
    let group = "https://g.example/";
    let reaction = "https://reaction.api.zaloapp.com";
    for (base, path) in [
        (chat, "/api/message/sms"),
        (group, "/api/group/sendmsg"),
        (chat, "/api/message/quote"),
        (group, "/api/group/quote"),
        (chat, "/api/message/sticker"),
        (group, "/api/group/sticker"),
        (chat, "/api/message/link"),
        (group, "/api/group/sendlink"),
        (chat, "/api/message/delete"),
        (group, "/api/group/deletemsg"),
        (chat, "/api/message/undo"),
        ("https://g.example", "/api/group/undomsg"),
        (chat, "/api/message/typing"),
        (chat, "/api/group/typing"),
    ] {
        assert_eq!(encoded_post_url(base, path, common), format!("{base}{path}?{common}"));
    }
    assert_eq!(
        encoded_post_url(reaction, "/api/group/reaction", common),
        format!("https://reaction.api.zaloapp.com/api/group/reaction?{}", common)
    );
    assert_eq!(
        encoded_post_url(reaction, "/api/message/reaction", common),
        format!("https://reaction.api.zaloapp.com/api/message/reaction?{}", common)
    );
    for path in ["/api/group/typing", "/api/message/typing", "/api/group/seenv2", "/api/message/seenv2"] {
        assert_eq!(encoded_post_path(path, common), format!("{path}?{}", common));
    }
}

#[test]
fn a_send_answer_that_does_not_decrypt_stays_the_raw_envelope() {
    let raw = json!({"error_code": 0, "error_message": "Successful.", "data": "bm90LWEtY2lwaGVy"});
    assert_eq!(open_sent_payload(raw.clone(), KEY), raw);
    let plain = json!({"error_code": 0, "data": {"msgId": 7}});
    assert_eq!(open_sent_payload(plain.clone(), KEY), plain);
    let inner = json!({"error_code": 0, "data": {"msgId": "42"}});
    let sealed = zalo_rust::crypto::encode_aes(KEY, &inner.to_string()).unwrap_or_default();
    assert_eq!(open_sent_payload(json!({"error_code": 0, "data": sealed}), KEY), inner);
    let refused = json!({"error_code": 0, "data": zalo_rust::crypto::encode_aes(KEY, r#"{"error_code":-1}"#).unwrap_or_default()});
    assert_eq!(open_sent_payload(refused, KEY), json!({"error_code": -1}));
}

#[test]
fn a_decrypt_error_would_read_as_a_certain_failure() {
    let err = ApiError::Decrypt("bad".into()).into_anyhow();
    assert_eq!(zalo_rust::outgoing::failure_state(&err), DeliveryState::Failed);
    assert!(zalo_rust::outgoing::link_fallback_allowed(&err));
}

fn body_of<'a>(src: &'a str, name: &str) -> &'a str {
    let at = src.find(name).unwrap_or_else(|| panic!("{name}"));
    let rest = &src[at..];
    &rest[..rest.find("\n}\n").unwrap_or(rest.len())]
}

#[test]
fn the_send_group_uses_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chat.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let groups: [(&str, &str, usize); 11] = [
        ("pub async fn send_typing(", ".call_post_payload(", 1),
        ("pub async fn send_typing_indicator(", ".call_post_payload_at(endpoint", 1),
        ("pub async fn send_seen_v2(", ".call_post_payload_at(endpoint", 1),
        ("pub async fn send_reaction(", ".call_post_sent(", 1),
        ("pub async fn delete_message_for_me(", ".call_post_payload(", 2),
        ("pub async fn recall_message(", ".call_post_payload(", 1),
        ("pub(crate) async fn send_message_with_client_id(", ".call_post_sent(", 1),
        ("pub(crate) async fn send_group_message_with_client_id(", ".call_post_sent(", 1),
        ("pub(crate) async fn send_quote_message_with_client_id(", ".call_post_sent(", 2),
        ("pub(crate) async fn send_sticker_with_client_id(", ".call_post_sent(", 2),
        ("pub async fn send_link_message_guarded<", ".call_post_sent(", 2),
    ];
    for (name, call, count) in groups {
        let body = body_of(&src, name);
        assert!(!body.contains("maybe_decrypt(") && !body.contains("encoded_params("), "{name}");
        assert!(!body.contains(".post_form(") && !body.contains(".post_endpoint_form("), "{name}");
        assert_eq!(body.matches(call).count(), count, "{name} must use {call} {count}x");
        if call == ".call_post_sent(" {
            assert!(!body.contains(".call_post_payload"), "{name}: a send must not fail on a bad decrypt");
        }
    }
}
