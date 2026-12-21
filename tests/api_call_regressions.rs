//! P7: one place builds encoded API requests and opens the response envelope; a failed
//! decrypt or a non-zero `error_code` is a typed error. No network.

use serde_json::json;
use zalo_rust::api_call::{encoded_get_url, encoded_post_url, open_envelope, ApiError};

const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

#[test]
fn urls_match_the_hand_built_ones_byte_for_byte() {
    let (base, common, enc) = ("https://p.example", "zpw_ver=1&zpw_type=30", "AbC%2B%3D");
    assert_eq!(
        encoded_get_url(base, "/api/social/friend/getprofiles", common, enc, "&os=8"),
        format!("{base}/api/social/friend/getprofiles?{common}&params={enc}&os=8")
    );
    assert_eq!(
        encoded_post_url(base, "/api/social/friend/getprofiles/v2", common),
        format!("{base}/api/social/friend/getprofiles/v2?{common}")
    );
}

#[test]
fn an_encrypted_envelope_is_opened() {
    let inner = json!({"error_code": 0, "data": {"x": 1}}).to_string();
    let b64 = zalo_rust::crypto::encode_aes(KEY, &inner).unwrap_or_default();
    let v = open_envelope(json!({"error_code": 0, "data": b64}), KEY).ok();
    assert_eq!(v, Some(json!({"error_code": 0, "data": {"x": 1}})));
}

#[test]
fn plain_envelopes_pass_through() {
    let plain = json!({"error_code": 0, "data": {"x": 1}});
    assert_eq!(open_envelope(plain.clone(), KEY).ok(), Some(plain.clone()));
    assert_eq!(open_envelope(plain.clone(), b"").ok(), Some(plain));
    let json_text = json!({"error_code": 0, "data": "{\"x\":1}"});
    assert_eq!(open_envelope(json_text.clone(), KEY).ok(), Some(json_text), "JSON text is not decrypted");
    let empty = json!({"error_code": 0, "data": ""});
    assert_eq!(open_envelope(empty.clone(), KEY).ok(), Some(empty));
    let no_data = json!({"error_code": 0});
    assert_eq!(open_envelope(no_data.clone(), KEY).ok(), Some(no_data));
}

#[test]
fn a_failed_decrypt_is_an_error_not_an_empty_result() {
    let err = open_envelope(json!({"error_code": 0, "data": "bm90LWFlcw=="}), KEY);
    assert!(matches!(err, Err(ApiError::Decrypt(_))), "{err:?}");
    let not_json = zalo_rust::crypto::encode_aes(KEY, "không phải json").unwrap_or_default();
    let err = open_envelope(json!({"error_code": 0, "data": not_json}), KEY);
    assert!(matches!(err, Err(ApiError::Decrypt(_))), "{err:?}");
}

#[test]
fn a_non_zero_code_is_typed_even_inside_the_encrypted_payload() {
    let inner = json!({"error_code": -1357, "error_message": "x"}).to_string();
    let b64 = zalo_rust::crypto::encode_aes(KEY, &inner).unwrap_or_default();
    match open_envelope(json!({"error_code": 0, "data": b64}), KEY) {
        Err(ApiError::Api { code, .. }) => assert_eq!(code, -1357),
        other => panic!("{other:?}"),
    }
    let outer = open_envelope(json!({"error_code": 102, "error_message": "y"}), KEY);
    assert!(matches!(outer, Err(ApiError::Api { code: 102, .. })));
}

#[test]
fn auth_codes_are_recognised() {
    assert!(ApiError::Api { code: 600, message: String::new() }.is_auth());
    for code in [0_i64, 1, 102, 600, -102, -1357] {
        let api = ApiError::Api { code, message: String::new() };
        assert_eq!(api.is_auth(), zalo_rust::session::SessionError::new(code, "").is_auth());
    }
    assert!(!ApiError::Transport("x".into()).is_auth());
    assert!(ApiError::Rejected { code: -102, message: String::new() }.is_auth());
}

#[test]
fn a_refused_plain_response_stays_distinct_from_an_inner_code() {
    use zalo_rust::api_call::classify_send_error;
    let sent: anyhow::Error = zalo_rust::session::SessionError::new(600, "hết phiên").into();
    assert_eq!(classify_send_error(sent), ApiError::Rejected { code: 600, message: "hết phiên".into() });
    let net = anyhow::anyhow!("HTTP 502 from p.example/api (0 bytes)");
    assert!(matches!(classify_send_error(net), ApiError::Transport(_)));
}

#[test]
fn the_social_profile_group_uses_the_shared_call() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/feed.rs")).unwrap_or_default().replace("\r\n", "\n");
    let start = src.find("pub async fn get_my_social_profile").unwrap_or(0);
    let end = src.find("pub async fn fetch_timeline_feed").unwrap_or(0);
    assert!(start > 0 && end > start, "functions not found");
    let group = &src[start..end];
    assert!(!group.contains("maybe_decrypt("), "decrypt goes through open_envelope");
    assert!(!group.contains("encoded_params("), "requests go through call_get / call_post");
    assert_eq!(group.matches(".call_get(").count() + group.matches(".call_post(").count(), 4);
    assert!(!group.contains(": {dec}"), "the decrypted response is not put in an error string");
    assert_eq!(group.matches("ApiError::Rejected { .. }").count(), 3, "a refused call still fails as before");
}

#[test]
fn a_refused_call_keeps_its_session_status() {
    use zalo_rust::session::SessionStatus;
    let expired = ApiError::Rejected { code: 600, message: "x".into() }.into_anyhow();
    assert_eq!(SessionStatus::from_error(&expired), SessionStatus::from_error_code(600));
    let inner = ApiError::Api { code: -102, message: "x".into() }.into_anyhow();
    assert_eq!(SessionStatus::from_error(&inner), SessionStatus::from_error_code(-102));
    let net = ApiError::Transport("timed out".into()).into_anyhow();
    assert_eq!(net.to_string(), "timed out", "the original send error comes back unchanged");
}

#[test]
fn profile_calls_still_require_a_zero_code() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/feed.rs")).unwrap_or_default().replace("\r\n", "\n");
    let start = src.find("pub async fn get_my_social_profile").unwrap_or(0);
    let end = src.find("pub async fn get_my_social_avatar_list").unwrap_or(0);
    let group = &src[start..end];
    assert_eq!(group.matches("has_zero_code(&dec)").count(), 2, "me-v2 and getprofiles as before");
    assert!(!group.contains("return Err(e.into())"), "errors keep their SessionError");
}
