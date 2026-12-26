//! Passcode entry: input rules, live hints and wording.

use crate::app_lock::{validate_passcode, AppLockConfig, PasscodeMode, VerifyOutcome};

/// Visual tone for live field validation pills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationTone {
    Muted,
    Pending,
    Ok,
    Warn,
}

/// Live validation indicator rendered beside a persistent field label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldStatus {
    pub text: String,
    pub tone: ValidationTone,
}

/// Human-readable Vietnamese label for an idle auto-lock timeout preset in seconds.
pub fn idle_timeout_label(secs: u64) -> &'static str {
    match secs {
        0 => "Tắt",
        300 => "5 phút",
        900 => "15 phút",
        1800 => "30 phút",
        _ => "Tuỳ chỉnh",
    }
}

/// Filter a 4-digit PIN input string to ASCII digits only, capped at 4 digits.
pub fn sanitize_pin4_input(raw: &str) -> String {
    raw.chars().filter(char::is_ascii_digit).take(4).collect()
}

/// Sanitize a passcode draft according to [`PasscodeMode`].
pub fn sanitize_passcode_draft(mode: PasscodeMode, raw: &str) -> String {
    match mode {
        PasscodeMode::Pin4 => sanitize_pin4_input(raw),
        PasscodeMode::Custom => raw.chars().take(32).collect(),
    }
}

pub const CORRUPTED_NOTICE: &str = "Tệp cấu hình app_lock.json không đọc được hoặc đã bị hỏng. Vui lòng chọn \"Quên mã khoá? Đăng xuất\" bên dưới để đặt lại phiên đăng nhập.";
pub const FORGOT_WARNING: &str = "Thao tác này sẽ đăng xuất toàn bộ tài khoản đang lưu trên thiết bị để gỡ khoá. Lịch sử tin nhắn SQLite (accounts/*_history.db) vẫn được giữ nguyên.";
pub const PIN_INCOMPLETE: &str = "Vui lòng nhập đủ 4 chữ số PIN";

pub const DISABLE_NOTICE: &str = "Nhập mã khoá hiện tại để tắt Khoá bảo mật.";
pub const CURRENT_FIELD: &str = "Mã khoá hiện tại";

/// Hint of the field for the passcode in use.
pub fn current_field_hint(mode: PasscodeMode) -> &'static str {
    match mode {
        PasscodeMode::Pin4 => "Nhập 4 chữ số PIN hiện tại",
        PasscodeMode::Custom => "Nhập mật khẩu hiện tại",
    }
}

/// Label and hint of the field for a new passcode, then of the one that repeats it.
pub fn new_passcode_texts(mode: PasscodeMode) -> (&'static str, &'static str, &'static str, &'static str) {
    match mode {
        PasscodeMode::Pin4 => ("Mã PIN mới", "Nhập 4 chữ số (0-9)", "Xác nhận mã PIN", "Nhập lại 4 chữ số PIN"),
        PasscodeMode::Custom => ("Mật khẩu mới", "Nhập 4–32 ký tự", "Xác nhận mật khẩu", "Nhập lại mật khẩu mới"),
    }
}

/// Shown while wrong passcodes keep the lock from being tried again.
pub fn lockout_notice(secs: i64) -> String {
    format!("Quá nhiều lần nhập sai — thử lại sau {secs} giây")
}

/// Line under the PIN boxes of the lock screen.
pub fn pin_helper(focused: bool) -> &'static str {
    if focused {
        "Gõ trực tiếp 4 chữ số PIN"
    } else {
        "Nhấn vào ô PIN để nhập"
    }
}

/// Submission decision for a 4-digit PIN entry frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin4SubmitAction {
    None,
    Incomplete,
    Submit,
}

/// Classify a `PasscodeMode::Pin4` unlock field frame without calling `verify_attempt` on short input.
pub fn classify_pin4_submit(input: &str, enter_pressed: bool) -> Pin4SubmitAction {
    if input.len() == 4 {
        Pin4SubmitAction::Submit
    } else if enter_pressed && !input.is_empty() {
        Pin4SubmitAction::Incomplete
    } else {
        Pin4SubmitAction::None
    }
}

/// Return which of the 4 PIN boxes is the active next digit slot while focused (`0..=3`).
pub fn active_pin4_box_index(entered_len: usize, has_focus: bool) -> Option<usize> {
    if has_focus && entered_len < 4 {
        Some(entered_len)
    } else {
        None
    }
}

/// Return `true` only when a `Pin4` draft just reached 4 digits on this edit frame.
pub fn should_auto_advance_pin4(mode: PasscodeMode, prev_chars: usize, current_val: &str) -> bool {
    mode == PasscodeMode::Pin4 && prev_chars < 4 && current_val.chars().count() == 4
}

/// Compute live validation pill text and tone for an existing-passcode input field.
pub fn evaluate_current_field_status(mode: PasscodeMode, current: &str) -> FieldStatus {
    let len = current.chars().count();
    match mode {
        PasscodeMode::Pin4 => {
            if len == 0 {
                FieldStatus { text: "0/4 chữ số".to_string(), tone: ValidationTone::Muted }
            } else if len < 4 {
                FieldStatus { text: format!("{len}/4 chữ số"), tone: ValidationTone::Pending }
            } else {
                FieldStatus { text: "✓ Đủ 4 số".to_string(), tone: ValidationTone::Ok }
            }
        }
        PasscodeMode::Custom => {
            if len == 0 {
                FieldStatus { text: "Bắt buộc".to_string(), tone: ValidationTone::Muted }
            } else if len < 4 {
                FieldStatus { text: format!("{len}/4+ ký tự"), tone: ValidationTone::Pending }
            } else {
                FieldStatus { text: "✓ Đủ độ dài".to_string(), tone: ValidationTone::Ok }
            }
        }
    }
}

/// Compute live validation pill text and tone for a new-passcode input field.
pub fn evaluate_new_field_status(mode: PasscodeMode, new_val: &str) -> FieldStatus {
    let len = new_val.chars().count();
    match mode {
        PasscodeMode::Pin4 => {
            if len == 0 {
                FieldStatus { text: "0/4 chữ số".to_string(), tone: ValidationTone::Muted }
            } else if len < 4 {
                FieldStatus { text: format!("{len}/4 chữ số"), tone: ValidationTone::Pending }
            } else {
                FieldStatus { text: "✓ Đủ 4 số".to_string(), tone: ValidationTone::Ok }
            }
        }
        PasscodeMode::Custom => {
            if len == 0 {
                FieldStatus { text: "4–32 ký tự".to_string(), tone: ValidationTone::Muted }
            } else if len < 4 {
                FieldStatus { text: format!("{len}/4+ ký tự"), tone: ValidationTone::Pending }
            } else {
                FieldStatus { text: format!("✓ Hợp lệ ({len}/32)"), tone: ValidationTone::Ok }
            }
        }
    }
}

/// Compute live confirmation status comparing `confirm_val` against `new_val`.
pub fn evaluate_confirm_field_status(mode: PasscodeMode, new_val: &str, confirm_val: &str) -> FieldStatus {
    let new_ok = validate_passcode(mode, new_val).is_ok();
    if confirm_val.is_empty() {
        return FieldStatus {
            text: if new_ok {
                "Đang chờ xác nhận…".to_string()
            } else {
                "Nhập mã mới trước".to_string()
            },
            tone: ValidationTone::Muted,
        };
    }
    if new_val.is_empty() {
        return FieldStatus { text: "Nhập mã mới trước".to_string(), tone: ValidationTone::Warn };
    }
    let confirm_len = confirm_val.chars().count();
    if mode == PasscodeMode::Pin4 && confirm_len < 4 {
        if new_val.starts_with(confirm_val) {
            FieldStatus { text: format!("{confirm_len}/4 chữ số"), tone: ValidationTone::Pending }
        } else {
            FieldStatus { text: "Chưa khớp mã PIN".to_string(), tone: ValidationTone::Warn }
        }
    } else if new_ok && new_val == confirm_val {
        FieldStatus { text: "✓ Khớp mã khoá".to_string(), tone: ValidationTone::Ok }
    } else if new_val == confirm_val {
        FieldStatus { text: "Mã mới chưa đủ hợp lệ".to_string(), tone: ValidationTone::Pending }
    } else {
        FieldStatus { text: "Chưa khớp mã khoá".to_string(), tone: ValidationTone::Warn }
    }
}

/// Localized prompt when the new passcode field is submitted empty.
fn empty_new_passcode_msg(mode: PasscodeMode) -> &'static str {
    match mode {
        PasscodeMode::Pin4 => "Vui lòng nhập mã PIN mới (4 chữ số)",
        PasscodeMode::Custom => "Vui lòng nhập mật khẩu mới (4-32 ký tự)",
    }
}

/// Validate Setup form inputs in field order, returning `(failing_step_index, message)`.
pub fn validate_setup_submit(mode: PasscodeMode, new_val: &str, confirm_val: &str) -> Result<(), (u8, &'static str)> {
    if new_val.is_empty() {
        return Err((0, empty_new_passcode_msg(mode)));
    }
    if let Err(msg) = validate_passcode(mode, new_val) {
        return Err((0, msg));
    }
    if confirm_val.is_empty() {
        return Err((1, "Vui lòng nhập lại mã khoá để xác nhận"));
    }
    if new_val != confirm_val {
        return Err((1, "Mã xác nhận không khớp"));
    }
    Ok(())
}

/// Validate Change form inputs in field order, returning `(failing_step_index, message)`.
pub fn validate_change_submit(
    current_mode: PasscodeMode,
    current_val: &str,
    new_mode: PasscodeMode,
    new_val: &str,
    confirm_val: &str,
) -> Result<(), (u8, &'static str)> {
    if current_val.is_empty() {
        return Err((0, "Vui lòng nhập mã khoá hiện tại"));
    }
    if validate_passcode(current_mode, current_val).is_err() {
        return Err((
            0,
            match current_mode {
                PasscodeMode::Pin4 => "Mã PIN hiện tại phải gồm đúng 4 chữ số",
                PasscodeMode::Custom => "Mật khẩu hiện tại phải có từ 4 đến 32 ký tự",
            },
        ));
    }
    if new_val.is_empty() {
        return Err((1, empty_new_passcode_msg(new_mode)));
    }
    if let Err(msg) = validate_passcode(new_mode, new_val) {
        return Err((1, msg));
    }
    if confirm_val.is_empty() {
        return Err((2, "Vui lòng nhập lại mã khoá mới để xác nhận"));
    }
    if new_val != confirm_val {
        return Err((2, "Mã xác nhận không khớp"));
    }
    Ok(())
}

/// Validate Disable form current-passcode input before verifying against stored hash.
pub fn validate_disable_submit(current_mode: PasscodeMode, current_val: &str) -> Result<(), &'static str> {
    if current_val.is_empty() {
        return Err("Vui lòng nhập mã khoá hiện tại");
    }
    if validate_passcode(current_mode, current_val).is_err() {
        return Err(match current_mode {
            PasscodeMode::Pin4 => "Mã PIN hiện tại phải gồm đúng 4 chữ số",
            PasscodeMode::Custom => "Mật khẩu hiện tại phải có từ 4 đến 32 ký tự",
        });
    }
    Ok(())
}

/// Return `None` when Setup submit is ready, or a concise Vietnamese tooltip hint when incomplete.
pub fn setup_readiness_hint(mode: PasscodeMode, new_val: &str, confirm_val: &str) -> Option<&'static str> {
    validate_setup_submit(mode, new_val, confirm_val).err().map(|(_, msg)| msg)
}

/// Return `None` when Change submit is ready, or a concise Vietnamese tooltip hint when incomplete.
pub fn change_readiness_hint(
    current_mode: PasscodeMode,
    current_val: &str,
    new_mode: PasscodeMode,
    new_val: &str,
    confirm_val: &str,
) -> Option<&'static str> {
    validate_change_submit(current_mode, current_val, new_mode, new_val, confirm_val).err().map(|(_, msg)| msg)
}

/// Return `None` when Disable submit is ready, or a concise Vietnamese tooltip hint when incomplete.
pub fn disable_readiness_hint(current_mode: PasscodeMode, current_val: &str) -> Option<&'static str> {
    validate_disable_submit(current_mode, current_val).err()
}

/// Summarize quick auto-lock preferences for the collapsible setup modal defaults bar.
pub fn quick_defaults_summary(lock_on_sleep: bool, idle_timeout_secs: u64, hide_notifications: bool) -> String {
    format!(
        "Ngủ: {} · Chờ: {} · Thông báo: {}",
        if lock_on_sleep { "Bật" } else { "Tắt" },
        idle_timeout_label(idle_timeout_secs),
        if hide_notifications { "Ẩn" } else { "Hiện" },
    )
}

/// Format a user-facing verification failure message for both lock screen and Settings prompts.
pub fn format_verify_error(outcome: VerifyOutcome) -> String {
    match outcome {
        VerifyOutcome::Unlocked => String::new(),
        VerifyOutcome::Wrong { remaining_attempts } => {
            format!("Mã khoá không đúng (còn {remaining_attempts} lần thử)")
        }
        VerifyOutcome::LockedOut { remaining_secs } => {
            lockout_notice(remaining_secs)
        }
    }
}

/// Resolve inline Settings error text while keeping lockout countdowns live and clearing
/// stale lockout notices once the cooldown expires.
pub fn resolve_settings_error_text(
    cfg: &AppLockConfig,
    settings_error: &mut Option<String>,
    now_unix: i64,
) -> Option<(String, bool)> {
    let lockout_rem = cfg.remaining_lockout_secs(now_unix);
    if lockout_rem > 0 {
        let msg = format_verify_error(VerifyOutcome::LockedOut { remaining_secs: lockout_rem });
        *settings_error = Some(msg.clone());
        Some((msg, true))
    } else {
        if settings_error.as_deref().is_some_and(|s| s.starts_with("Quá nhiều lần nhập sai")) {
            *settings_error = None;
        }
        settings_error.clone().map(|msg| (msg, false))
    }
}
