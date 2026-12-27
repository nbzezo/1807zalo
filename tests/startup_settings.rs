//! Settings that work outside the window are obeyed from the start, in every frontend.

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
fn both_frontends_apply_them_before_the_worker_starts() {
    for (file, worker) in
        [("src/gui.rs", "spawn_session_worker("), ("src/gpui_ui/launch.rs", "spawn_list_worker(session")]
    {
        let source = std::fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        let applied = source.find(".apply_to_process();").unwrap_or_else(|| panic!("{file} does not apply them"));
        assert!(source[applied..].contains(worker), "{file}: {worker}");
    }
}
