//! Settings that work outside the window are obeyed from the start.

use zalo_rust::app_core::settings::AppSettings;
use zalo_rust::session::{is_url_blocked_by_privacy, privacy_blocker_state};

#[test]
fn stored_privacy_choices_reach_the_network_code() {
    let stored = r#"{"block_typing": true, "block_delivered": false, "block_seen": true}"#;
    let settings: AppSettings = serde_json::from_str(stored).unwrap();
    let delivered = "https://example.test/api/message/delivered";
    assert_eq!(privacy_blocker_state(), (false, false));
    assert!(is_url_blocked_by_privacy(delivered), "nobody is told that a message was delivered");
    settings.apply_to_process();
    assert_eq!(privacy_blocker_state(), (true, true));
    assert!(is_url_blocked_by_privacy(delivered), "whatever an older version stored");
    AppSettings::default().apply_to_process();
    assert_eq!(privacy_blocker_state(), (false, false));
    assert!(is_url_blocked_by_privacy(delivered));
    assert!(!is_url_blocked_by_privacy("https://example.test/api/message/seen"));
}

#[test]
fn the_window_applies_them_before_the_worker_starts() {
    let source = std::fs::read_to_string("src/gpui_ui/launch.rs").unwrap();
    let applied = source.find(".apply_to_process();").expect("applied");
    assert!(source[applied..].contains("spawn_worker(session"));
}
