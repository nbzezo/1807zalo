//! A deleted message with no content must not render as an empty chat bubble.

use zalo_rust::chat::ChatMessage;
use zalo_rust::message_model::MessageKind;

fn msg(kind: MessageKind, text: &str) -> ChatMessage {
    ChatMessage {
        id: "123".into(),
        kind,
        text: text.into(),
        is_outgoing: true,
        ts: 1_000,
        ..Default::default()
    }
}

#[test]
fn delete_marker_without_text_is_blank() {
    assert!(msg(MessageKind::Delete, "").is_blank_placeholder());
    assert!(msg(MessageKind::Delete, "   ").is_blank_placeholder());
}

#[test]
fn delete_marker_with_text_is_kept() {
    assert!(!msg(MessageKind::Delete, "[Tin nhắn đã bị xóa]").is_blank_placeholder());
}

#[test]
fn empty_text_without_payload_is_blank() {
    assert!(msg(MessageKind::Text, "").is_blank_placeholder());
    assert!(msg(MessageKind::Unknown, "").is_blank_placeholder());
}

#[test]
fn text_message_is_kept() {
    assert!(!msg(MessageKind::Text, "chào").is_blank_placeholder());
}

#[test]
fn empty_text_with_media_or_card_is_kept() {
    let mut sticker = msg(MessageKind::Sticker, "");
    sticker.sticker_id = Some(42);
    assert!(!sticker.is_blank_placeholder());

    let mut photo = msg(MessageKind::Photo, "");
    photo.link_thumb = Some("https://example.invalid/a.jpg".into());
    assert!(!photo.is_blank_placeholder());

    let mut call = msg(MessageKind::Unknown, "");
    call.id = "call_1".into();
    assert!(!call.is_blank_placeholder());

    let mut raw = msg(MessageKind::Unknown, "");
    raw.history_source = Some(serde_json::json!({"msgType": "chat.webcontent"}));
    assert!(!raw.is_blank_placeholder());

    assert!(!msg(MessageKind::System, "").is_blank_placeholder());
}
