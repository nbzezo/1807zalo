//! Incoming Zalo voice notes (`f1-voice-talk` AMR + `f2-voice-aac-dl` AAC) must parse as voice,
//! play the AAC copy, and open in the OS player with an audio file extension.
use serde_json::json;
use zalo_rust::chat::{
    is_zalo_voice_cdn_url, merge_group_history, voice_duration_secs_from_value,
    voice_playback_file_name, ChatMessage, Thread,
};
use zalo_rust::message_model::MessageKind;

const AMR: &str = "https://f1-voice-talk.zdn.vn/1199765638478242634/edd3d72884836edd3792.amr";
const AAC: &str = "https://f2-voice-aac-dl.zdn.vn/1199765638478242634/edd3d72884836edd3792.aac";
const AAC_2: &str = "https://f2-voice-aac-dl.zdn.vn/3910832277430553325/cb1c29b21c49fe17a758.aac";

fn parse_one(raw: serde_json::Value) -> ChatMessage {
    let mut thread = Thread {
        id: "3910832277430553325".into(),
        name: "Partner".into(),
        is_group: false,
        ..Default::default()
    };
    merge_group_history(&mut thread, &json!({ "data": [raw] }));
    assert_eq!(thread.messages.len(), 1);
    thread.messages.remove(0)
}

fn raw(msg_id: &str, msg_type: serde_json::Value, content: serde_json::Value) -> serde_json::Value {
    json!({
        "msgId": msg_id,
        "cliMsgId": format!("c{msg_id}"),
        "msgType": msg_type,
        "uidFrom": "3910832277430553325",
        "dName": "Partner",
        "ts": "1797357844091",
        "content": content
    })
}

fn assert_voice(m: &ChatMessage, url: &str) {
    assert_eq!(m.kind, MessageKind::Voice);
    assert_eq!(m.text, "[Tin nhắn thoại]");
    assert_eq!(m.link_src.as_deref(), Some("Thoại Zalo"));
    assert_eq!(m.link_title.as_deref(), Some("Tin nhắn thoại (00:03)"));
    assert_eq!(m.link_url.as_deref(), Some(url));
    assert!(m.link_thumb.is_none());
}

#[test]
fn numeric_voice_type_plays_aac_copy_instead_of_amr() {
    let m = parse_one(raw(
        "8602726040986",
        json!(3),
        json!({
            "title": "",
            "description": "",
            "href": AMR,
            "thumb": "",
            "params": format!("{{\"m4a\":\"{AAC}\",\"duration\":3000}}")
        }),
    ));
    assert_voice(&m, AAC);
    assert_eq!(m.voice_playback_url().as_deref(), Some(AAC));
}

/// Some sources deliver `content` itself as a JSON string.
#[test]
fn voice_content_as_json_string_still_plays_aac_copy() {
    let content = json!({
        "title": "",
        "href": AMR,
        "params": format!("{{\"m4a\":\"{AAC}\",\"duration\":3000}}")
    });
    let m = parse_one(raw("8602726040990", json!(3), json!(content.to_string())));
    assert_voice(&m, AAC);
}

#[test]
fn chat_voice_with_object_params_reads_duration() {
    let m = parse_one(raw(
        "8602726040987",
        json!("chat.voice"),
        json!({ "title": "", "href": AAC_2, "params": { "m4a": AAC_2, "duration": 3000 } }),
    ));
    assert_voice(&m, AAC_2);
}

#[test]
fn voice_cdn_link_under_other_type_is_voice() {
    let m = parse_one(raw(
        "8602726040989",
        json!("chat.recommended"),
        json!({ "title": "", "href": AAC_2, "params": { "m4a": AAC_2, "duration": 3000 } }),
    ));
    assert_voice(&m, AAC_2);
}

#[test]
fn plain_audio_link_text_stays_text() {
    let m = parse_one(raw(
        "8602726040988",
        json!("webchat"),
        json!("https://example.com/audio.m4a"),
    ));
    assert_ne!(m.kind, MessageKind::Voice);
    assert_eq!(m.text, "https://example.com/audio.m4a");
}

#[test]
fn voice_cdn_host_check_rejects_lookalikes() {
    assert!(is_zalo_voice_cdn_url(AAC));
    assert!(is_zalo_voice_cdn_url(AMR));
    assert!(is_zalo_voice_cdn_url("https://F2-VOICE-AAC-DL.ZDN.VN:443/a/b.aac?x=1"));
    assert!(!is_zalo_voice_cdn_url("https://f2-voice-aac-dl.zdn.vn.evil.com/a.aac"));
    assert!(!is_zalo_voice_cdn_url("https://evil.com/f2-voice-aac-dl.zdn.vn/a.aac"));
    assert!(!is_zalo_voice_cdn_url("https://voice.example.com/a.aac"));
    assert!(!is_zalo_voice_cdn_url("https://f2-voice-aac-dl.zdn.vn:pw@evil.com/a.aac"));
    assert!(!is_zalo_voice_cdn_url("https://f2-voice-aac-dl.zdn.vn@evil.com/a.aac"));
    assert!(is_zalo_voice_cdn_url("https://user@f2-voice-aac-dl.zdn.vn/a.aac"));
    assert!(!is_zalo_voice_cdn_url("https://f2-photo.zdn.vn/a.jpg"));
    assert!(!is_zalo_voice_cdn_url("f2-voice-aac-dl.zdn.vn/a.aac"));
}

/// Rows cached before this fix keep the AMR `link_url`; playback still picks the AAC copy
/// recorded in `history_source`.
#[test]
fn cached_amr_row_plays_aac_from_history_source() {
    let cached = ChatMessage {
        kind: MessageKind::Voice,
        link_url: Some(AMR.into()),
        history_source: Some(json!({ "m4a": AAC, "duration": 3000, "href": AMR })),
        ..Default::default()
    };
    assert_eq!(cached.voice_playback_url().as_deref(), Some(AAC));

    let no_copy = ChatMessage {
        kind: MessageKind::Voice,
        link_url: Some(AMR.into()),
        history_source: Some(json!({ "duration": 3000 })),
        ..Default::default()
    };
    assert_eq!(no_copy.voice_playback_url().as_deref(), Some(AMR));

    let aac_row = ChatMessage {
        kind: MessageKind::Voice,
        link_url: Some(AAC_2.into()),
        history_source: Some(json!({ "m4a": AAC })),
        ..Default::default()
    };
    assert_eq!(aac_row.voice_playback_url().as_deref(), Some(AAC_2));

    let untrusted = ChatMessage {
        kind: MessageKind::Voice,
        link_url: Some(AMR.into()),
        history_source: Some(json!({ "m4a": "file:///C:/Windows/notepad.exe" })),
        ..Default::default()
    };
    assert_eq!(untrusted.voice_playback_url().as_deref(), Some(AMR));
}

#[test]
fn voice_duration_reads_milliseconds_and_embedded_params() {
    assert_eq!(voice_duration_secs_from_value(&json!({ "duration": 3000 })), Some(3));
    assert_eq!(voice_duration_secs_from_value(&json!({ "duration": 1610 })), Some(2));
    assert_eq!(voice_duration_secs_from_value(&json!({ "duration": "42" })), Some(42));
    assert_eq!(
        voice_duration_secs_from_value(&json!({ "params": "{\"duration\":65000}" })),
        Some(65)
    );
    assert_eq!(
        voice_duration_secs_from_value(&json!({ "params": { "duration": 3000 } })),
        Some(3)
    );
    assert_eq!(voice_duration_secs_from_value(&json!({ "duration": 0 })), None);
    assert_eq!(voice_duration_secs_from_value(&json!({})), None);
}

#[test]
fn voice_playback_file_keeps_an_audio_extension() {
    assert_eq!(
        voice_playback_file_name("123", "Tin nhắn thoại (00_03)", AAC),
        "voice_123_Tin nhắn thoại (00_03).aac"
    );
    assert_eq!(
        voice_playback_file_name("123", "edd3d72884836edd3792.aac", AAC),
        "voice_123_edd3d72884836edd3792.aac"
    );
    assert_eq!(
        voice_playback_file_name("123", "Video", "https://f2-voice-aac-dl.zdn.vn/1/abc"),
        "voice_123_Video.m4a"
    );
    assert_eq!(voice_playback_file_name("123", "", AMR), "voice_123.amr");
    assert_eq!(voice_playback_file_name("1/../2", "", AAC), "voice_1____2.aac");
    // A name taken from the old AMR link must not label AAC bytes as `.amr`.
    assert_eq!(
        voice_playback_file_name("123", "edd3d72884836edd3792.amr", AAC),
        "voice_123_edd3d72884836edd3792.aac"
    );
}
