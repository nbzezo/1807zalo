use serde_json::json;
use zalo_rust::call::{build_requestcall_401_body, format_call_init_error};
use zalo_rust::endpoints;
use zalo_rust::session::{redact_urls_in_text, Domains};

#[test]
fn requestcall_401_preserves_video_type_request() {
    let body = build_requestcall_401_body(
        &json!({
            "calleeId": "123456",
            "callId": 42,
            "codec": "[]",
            "typeRequest": 3
        }),
        "test-imei",
    );
    assert_eq!(body["typeRequest"], json!(3));
    assert_eq!(body["calleeId"], json!("123456"));
    assert_eq!(body["imei"], json!("test-imei"));
}

#[test]
fn requestcall_401_supports_legacy_type_key_and_default_voice() {
    let legacy = build_requestcall_401_body(&json!({ "calleeId": "123", "type": 3 }), "imei-a");
    assert_eq!(legacy["typeRequest"], json!(3));

    let fallback = build_requestcall_401_body(&json!({ "calleeId": "123" }), "imei-b");
    assert_eq!(fallback["typeRequest"], json!(1));
}

#[test]
fn requestcall_401_media_path_keeps_exact_seven_keys() {
    let body = build_requestcall_401_body(
        &json!({
            "callId": 99,
            "calleeId": "123",
            "codec": "[]",
            "extendData": "{\"callType\":1}",
            "rtpAddress": "1.2.3.4:4200",
            "rtcpAddress": "1.2.3.4:4200",
            "session": "sess",
            "typeRequest": 3
        }),
        "ignored-imei",
    );
    let obj = body.as_object().expect("401 body must be object");
    assert_eq!(obj.len(), 7);
    assert!(obj.get("typeRequest").is_none());
    assert!(obj.get("imei").is_none());
}

#[test]
fn voice_call_candidates_include_primary_and_fallback_trusted_hosts() {
    let domains = Domains::default();
    let list = domains.candidates("voice_call");
    assert_eq!(
        list.first().map(String::as_str),
        Some(endpoints::VOICE_CALL)
    );
    assert!(
        list.iter().any(|h| h == endpoints::VOICE_CALL_FALLBACK),
        "voice_call candidates missing fallback host: {list:?}"
    );
    assert!(list
        .iter()
        .all(|h| endpoints::is_trusted_zalo_cookie_host(h)));
}

#[test]
fn format_call_init_error_redacts_encrypted_params_and_summarizes_transport() {
    let raw_err = anyhow::anyhow!(
        "error sending request for url (https://voicecall-wpa.chat.zalo.me/api/voicecall/requestcall?zpw_ver=697&zpw_type=30&params=SECRET_ENCRYPTED_BLOB%3D)"
    );
    let msg = format_call_init_error(&raw_err);
    assert!(
        !msg.contains("SECRET_ENCRYPTED_BLOB"),
        "params leaked: {msg}"
    );
    assert!(
        msg.contains("params=<redacted>"),
        "missing redaction marker: {msg}"
    );
    assert!(
        msg.contains("Không thể kết nối máy chủ cuộc gọi"),
        "expected user-friendly Vietnamese summary: {msg}"
    );

    let redacted = redact_urls_in_text(
        "upstream failed at https://voicecall-wpa.chat.zalo.me/api/voicecall/requestcall?zpw_ver=697&params=ABC123&zpw_sek=ZZZ next step",
    );
    assert!(!redacted.contains("ABC123"));
    assert!(!redacted.contains("ZZZ"));
    assert!(redacted.contains("params=<redacted>"));
    assert!(redacted.contains("zpw_sek=<redacted>"));
}

/// `12006 /api/voicecall/conf` carries ZaloCall's `isMute` as `isOnMic` (`1` = muted,
/// `0` = mic active); group `12098` `audioState` is the opposite (`1` = mic active).
/// Evidence: `docs/re-notes/08_video_call.md` ("1-1 Mic Mute Polarity").
#[test]
fn conf_12006_is_on_mic_uses_mute_polarity() {
    use zalo_rust::call::{conf_is_on_mic_wire_value, group_audio_state_wire_value};
    assert_eq!(conf_is_on_mic_wire_value(true), 0);
    assert_eq!(conf_is_on_mic_wire_value(false), 1);
    assert_eq!(group_audio_state_wire_value(true), 1);
    assert_eq!(group_audio_state_wire_value(false), 0);
}

#[test]
fn conf_12006_media_state_request_reports_active_mic_as_zero() {
    use zalo_rust::call::conf_media_state_request;
    let live = conf_media_state_request("123456", 42, true, true);
    assert_eq!(live["calleeId"], json!("123456"));
    assert_eq!(live["callId"], json!(42));
    assert_eq!(live["isOnCam"], json!(1));
    assert_eq!(live["isOnMic"], json!(0));
    assert_eq!(live["data"], json!(""));

    let muted = conf_media_state_request("123456", 42, false, false);
    assert_eq!(muted["isOnCam"], json!(0));
    assert_eq!(muted["isOnMic"], json!(1));
}

#[test]
fn conf_12006_body_defaults_to_active_mic() {
    use zalo_rust::call::build_conf_12006_body;
    let body = build_conf_12006_body(&json!({ "calleeId": "123", "callId": 7, "isOnCam": 1 }));
    assert_eq!(body["isOnMic"], json!(0));
    assert_eq!(body["isOnCam"], json!(1));
    assert_eq!(body["calleeId"], json!("123"));
    assert_eq!(body["callId"], json!(7));
    assert_eq!(body["data"], json!(""));

    let explicit = build_conf_12006_body(&json!({ "calleeId": "123", "callId": 7, "isOnMic": 1 }));
    assert_eq!(explicit["isOnMic"], json!(1));
    assert_eq!(explicit["isOnCam"], json!(0));
}
