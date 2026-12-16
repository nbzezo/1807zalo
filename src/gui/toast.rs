//! Toast lifetime and privacy rules (UI/UX plan, wave 3, PR-8). Pure logic, no egui
//! dependency, so `tests/toast_regressions.rs` can check it directly.

/// What a toast reports; errors stay on screen until the user dismisses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastKind {
    #[default]
    Info,
    Success,
    Error,
}

/// Label of the retry button on an error toast.
pub const TOAST_RETRY_LABEL: &str = "Thử lại";
/// Tooltip of the dismiss button.
pub const TOAST_DISMISS_TOOLTIP: &str = "Đóng thông báo";
/// Text shown instead of the message while the app is locked with notification hiding on.
pub const TOAST_MASKED_TEXT: &str = "Thông báo mới";

/// Auto-dismiss delay in milliseconds, or `None` when the toast must stay until dismissed.
/// Errors never time out; other toasts keep the previous timings: 6 s with an action button,
/// 4.8 s for long text (> 70 characters), 3.2 s otherwise.
pub fn toast_lifetime_ms(kind: ToastKind, text_chars: usize, has_action: bool) -> Option<u64> {
    match kind {
        ToastKind::Error => None,
        ToastKind::Info | ToastKind::Success => Some(if has_action {
            6000
        } else if text_chars > 70 {
            4800
        } else {
            3200
        }),
    }
}

/// Whether the lock screen currently hides toast content (and every action attached to it).
pub fn toast_content_hidden(app_locked: bool, hide_notifications_when_locked: bool) -> bool {
    app_locked && hide_notifications_when_locked
}

/// Mask toast text and drop its action payload (file reveal path, retry) while lock-screen
/// notification hiding is active.
pub fn prepare_toast_payload<A>(
    app_locked: bool,
    hide_notifications_when_locked: bool,
    raw: String,
    action: Option<A>,
) -> (String, Option<A>) {
    if toast_content_hidden(app_locked, hide_notifications_when_locked) {
        (TOAST_MASKED_TEXT.to_string(), None)
    } else {
        (raw, action)
    }
}
