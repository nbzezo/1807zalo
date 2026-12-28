//! Screen-reader labels (UI/UX plan, wave 4, PR-11). Pure string builders, no UI framework dependency,
//! so `tests/a11y_label_regressions.rs` can check them; widgets hand the result to AccessKit
//! through `theme::ResponseA11yExt`.

/// Spoken name of the current user in bubble labels.
pub const SELF_SENDER: &str = "Bạn";
/// Announcement used instead of message content while notifications are masked.
pub const MASKED_ANNOUNCEMENT: &str = "Tin nhắn mới";

/// Label of a conversation row, e.g.
/// "Nhóm Dự án Hạ Long, 2 tin chưa đọc, 14:15, Phạm Quốc Việt: Gửi file rồi nhé".
/// Empty parts are skipped; groups get a "Nhóm" prefix unless the name already starts with it.
pub fn accessible_row_label(
    name: &str,
    is_group: bool,
    unread: usize,
    tagged: bool,
    time: &str,
    preview: &str,
) -> String {
    let name = name.trim();
    let mut parts: Vec<String> = Vec::with_capacity(4);
    if is_group && !name.to_lowercase().starts_with("nhóm") {
        parts.push(format!("Nhóm {name}"));
    } else {
        parts.push(name.to_string());
    }
    if unread > 0 {
        parts.push(format!("{unread} tin chưa đọc"));
    }
    if tagged {
        parts.push("có nhắc đến bạn".to_owned());
    }
    let time = time.trim();
    if !time.is_empty() {
        parts.push(time.to_string());
    }
    let preview = preview.trim();
    if !preview.is_empty() {
        parts.push(preview.to_string());
    }
    parts.join(", ")
}

/// Label of a chat bubble, e.g. "Bạn, 14:15: Hẹn mai nhé, Đã xem" or "Lan, 14:16: Ok".
pub fn accessible_bubble_label(
    sender: &str,
    outgoing: bool,
    time: &str,
    text: &str,
    status: Option<&str>,
) -> String {
    let who = if outgoing { SELF_SENDER } else { sender.trim() };
    let mut label = if time.trim().is_empty() {
        who.to_string()
    } else {
        format!("{who}, {}", time.trim())
    };
    let text = text.trim();
    if !text.is_empty() {
        label.push_str(": ");
        label.push_str(text);
    }
    if let Some(status) = status.map(str::trim).filter(|s| !s.is_empty()) {
        label.push_str(", ");
        label.push_str(status);
    }
    label
}

/// Live-region announcement for an incoming message; masked to a generic notice while the
/// lock screen hides notification content.
pub fn new_message_announcement(sender: &str, preview: &str, masked: bool) -> String {
    if masked {
        return MASKED_ANNOUNCEMENT.to_string();
    }
    let preview = preview.trim();
    if preview.is_empty() {
        format!("{MASKED_ANNOUNCEMENT} từ {}", sender.trim())
    } else {
        format!("{MASKED_ANNOUNCEMENT} từ {}: {preview}", sender.trim())
    }
}
