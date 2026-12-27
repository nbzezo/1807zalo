//! Toast lifetime and lock-screen privacy rules (UI/UX plan, wave 3, PR-8). Pure functions only.

use zalo_rust::ui_core::toast::{toast_lifetime_ms, ToastKind, TOAST_RETRY_LABEL};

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
fn retry_label_is_vietnamese() {
    assert_eq!(TOAST_RETRY_LABEL, "Thử lại");
}
