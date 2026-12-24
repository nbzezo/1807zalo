//! Tray bubble settings and notification masking.

use std::collections::{HashMap, HashSet};

use zalo_rust::chat::Thread;
use zalo_rust::gui::test_api::{
    format_simple_tray_notification, push_thread_chat_notification, AppSettings, TrayBubbleMode,
};

#[test]
fn tray_bubble_mode_serde_roundtrip() {
    for (mode, expected) in [
        (TrayBubbleMode::Full, "\"full\""),
        (TrayBubbleMode::Simple, "\"simple\""),
        (TrayBubbleMode::Off, "\"off\""),
    ] {
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, expected);
        let parsed: TrayBubbleMode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, mode);
    }
}

#[test]
fn simple_tray_notification_formats_unread_count() {
    assert_eq!(format_simple_tray_notification(0), "Có 1 tin nhắn mới");
    assert_eq!(format_simple_tray_notification(1), "Có 1 tin nhắn mới");
    assert_eq!(format_simple_tray_notification(5), "Có 5 tin nhắn mới");
}

#[test]
fn app_settings_tray_defaults_and_roundtrip() {
    let legacy: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(legacy.close_to_tray);
    assert_eq!(legacy.tray_bubble_mode, TrayBubbleMode::Full);

    let custom: AppSettings =
        serde_json::from_str(r#"{"close_to_tray":false,"tray_bubble_mode":"simple"}"#).unwrap();
    let raw = serde_json::to_string(&custom).unwrap();
    let parsed: AppSettings = serde_json::from_str(&raw).unwrap();
    assert!(!parsed.close_to_tray);
    assert_eq!(parsed.tray_bubble_mode, TrayBubbleMode::Simple);
}

#[test]
fn push_thread_chat_notification_respects_tray_bubble_mode() {
    let thread = Thread {
        id: "thread-1".into(),
        name: "Alice".into(),
        ..Default::default()
    };
    let textures = HashMap::new();
    let mut loading = HashSet::new();
    let failed = HashMap::new();

    // Off mode suppresses popup and banner.
    let mut popup = None;
    let mut banners = Vec::new();
    push_thread_chat_notification(
        &thread,
        "Alice",
        "Secret text",
        3,
        false,
        TrayBubbleMode::Off,
        &textures,
        &mut loading,
        &failed,
        &mut popup,
        &mut banners,
    );
    assert!(popup.is_none());
    assert!(banners.is_empty());

    // Simple mode hides sender/content and reports only the count.
    let mut popup = None;
    let mut banners = Vec::new();
    push_thread_chat_notification(
        &thread,
        "Alice",
        "Secret text",
        3,
        false,
        TrayBubbleMode::Simple,
        &textures,
        &mut loading,
        &failed,
        &mut popup,
        &mut banners,
    );
    let p = popup.expect("simple mode should populate popup");
    assert_eq!(p.title, "1807zalo");
    assert_eq!(p.text, "Có 3 tin nhắn mới");
    assert_eq!(
        banners,
        vec![("1807zalo".to_string(), "Có 3 tin nhắn mới".to_string())]
    );

    // Full mode preserves sender and preview text.
    let mut popup = None;
    let mut banners = Vec::new();
    push_thread_chat_notification(
        &thread,
        "Alice",
        "Xin chào",
        2,
        false,
        TrayBubbleMode::Full,
        &textures,
        &mut loading,
        &failed,
        &mut popup,
        &mut banners,
    );
    let p = popup.expect("full mode should populate popup");
    assert_eq!(p.title, "Alice");
    assert!(p.text.contains("Xin chào"));
    assert_eq!(banners.len(), 1);
}
