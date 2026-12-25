//! Toast lifetime and lock-screen privacy rules (UI/UX plan, wave 3, PR-8). Pure functions only.

use zalo_rust::ui_core::toast::{
    prepare_toast_payload, toast_content_hidden, toast_lifetime_ms, ToastKind, TOAST_MASKED_TEXT,
    TOAST_RETRY_LABEL,
};

#[test]
fn error_toasts_never_auto_dismiss() {
    assert_eq!(toast_lifetime_ms(ToastKind::Error, 10, false), None);
    assert_eq!(toast_lifetime_ms(ToastKind::Error, 200, true), None);
}

#[test]
fn info_and_success_keep_the_previous_timings() {
    for kind in [ToastKind::Info, ToastKind::Success] {
        assert_eq!(toast_lifetime_ms(kind, 20, false), Some(4000));
        assert_eq!(toast_lifetime_ms(kind, 70, false), Some(4000));
        assert_eq!(toast_lifetime_ms(kind, 71, false), Some(4800));
        assert_eq!(toast_lifetime_ms(kind, 20, true), Some(6000));
        assert_eq!(toast_lifetime_ms(kind, 200, true), Some(6000));
    }
    assert_eq!(ToastKind::default(), ToastKind::Info);
}

#[test]
fn locked_app_masks_text_and_drops_actions() {
    let (text, action) =
        prepare_toast_payload(true, true, "Lỗi tải về: hết dung lượng".to_string(), Some("retry"));
    assert_eq!(text, TOAST_MASKED_TEXT);
    assert_eq!(action, None);
    assert!(toast_content_hidden(true, true));
}

#[test]
fn unlocked_or_unmasked_app_shows_everything() {
    for (locked, hide) in [(false, true), (true, false), (false, false)] {
        let (text, action) =
            prepare_toast_payload(locked, hide, "Lỗi in ảnh".to_string(), Some(7_u8));
        assert_eq!(text, "Lỗi in ảnh");
        assert_eq!(action, Some(7));
        assert!(!toast_content_hidden(locked, hide));
    }
}

#[test]
fn retry_label_is_vietnamese() {
    assert_eq!(TOAST_RETRY_LABEL, "Thử lại");
    assert_eq!(TOAST_MASKED_TEXT, "Thông báo mới");
}
