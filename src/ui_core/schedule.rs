//! Texts and quick times of the windows for scheduled messages and reminders.

use chrono::{DateTime, Local, TimeZone};

use crate::scheduler::{
    format_reminder_time, format_schedule_time, parse_custom_schedule_input, SchedulePreset, ScheduledMessage,
};
use crate::store::ReminderItem;
use crate::text_norm::truncate_chars;

pub const TITLE: &str = "Hẹn giờ gửi tin nhắn & Nhắc hẹn";
pub const ONLY_WHILE_RUNNING: &str = "⚠ Lưu ý: Hiện tại ứng dụng không sử dụng máy chủ trung gian, nên chức năng hẹn giờ gửi tin nhắn chỉ khả dụng khi đang chạy 1807zalo.";
pub const TEXT_LABEL: &str = "Nội dung tin nhắn sẽ gửi:";
pub const TEXT_HINT: &str = "Nhập nội dung tin nhắn hẹn giờ hoặc lời nhắc...";
pub const QUICK_LABEL: &str = "Chọn mốc thời gian nhanh:";
pub const CUSTOM_LABEL: &str = "Hoặc nhập giờ tùy chỉnh:";
pub const CUSTOM_HINT: &str = "VD: +30m, 18:30, 25/12/2026 09:00";
pub const REMINDER_TITLE: &str = "⏰ Nhắc tôi về tin này";
pub const REMINDER_HINT: &str = "08:00, +30m, 31/12 09:30…";
pub const NO_REMINDERS: &str = "Chưa có tin nào được nhắc. Chuột phải vào tin → “Nhắc tôi về tin này”.";

/// A time that can be picked with one click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickTime {
    pub label: String,
    pub hint: String,
    pub at: i64,
}

fn local(at: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(at, 0).single()
}

/// "Tối nay", or "Tối mai" when the evening meant is tomorrow's.
fn evening(at: i64, now: i64) -> &'static str {
    if local(at).map(|at| at.date_naive()) == local(now).map(|now| now.date_naive()) {
        "Tối nay"
    } else {
        "Tối mai"
    }
}

fn clock(at: i64) -> String {
    local(at).map(|at| at.format("%H:%M").to_string()).unwrap_or_default()
}

/// Quick times for a scheduled message.
pub fn quick_times(now: i64) -> [QuickTime; 4] {
    let quick = |preset: SchedulePreset, label: &str| QuickTime {
        label: label.to_owned(),
        hint: preset.label().to_owned(),
        at: preset.resolve_unix_ts(now),
    };
    let mut tonight = quick(SchedulePreset::Today18h, "");
    tonight.label = format!("🌆 {} {}", evening(tonight.at, now), clock(tonight.at));
    if evening(tonight.at, now) != "Tối nay" || clock(tonight.at) != "18:00" {
        tonight.hint = format_schedule_time(tonight.at);
    }
    [
        quick(SchedulePreset::In15Minutes, "⚡ +15 phút"),
        quick(SchedulePreset::In1Hour, "⏱ +1 giờ"),
        tonight,
        quick(SchedulePreset::Tomorrow08h, "🌅 Mai 08:00"),
    ]
}

/// Quick times for a reminder of a message, with their texts.
pub fn reminder_times(now: i64) -> [(String, i64); 4] {
    let night = parse_custom_schedule_input("21:00", now).unwrap_or(now + 3 * 3600);
    let times = [
        ("+15 phút".to_owned(), now + 15 * 60),
        ("+1 giờ".to_owned(), now + 3600),
        (format!("{} (21:00)", evening(night, now)), night),
        ("Mai 8h".to_owned(), SchedulePreset::Tomorrow08h.resolve_unix_ts(now)),
    ];
    times.map(|(label, at)| (format!("{label} · {}", format_schedule_time(at)), at))
}

/// Text of the button that stores the time typed.
pub fn save_text(changing: bool) -> &'static str {
    if changing {
        "Cập nhật lịch"
    } else {
        "Đặt lịch"
    }
}

/// Who a scheduled message goes to, before the name.
pub fn target_label(is_group: bool) -> &'static str {
    if is_group {
        "Nhóm đích:"
    } else {
        "Người nhận:"
    }
}

pub fn waiting_title(count: usize) -> String {
    format!("Danh sách tin nhắn đang chờ gửi ({count})")
}

/// The two lines of a scheduled message in the list.
pub fn waiting_lines(item: &ScheduledMessage) -> (String, String) {
    let when = format_schedule_time(item.deliver_at);
    (format!("{} · 🕒 {when}", truncate_chars(&item.thread_name, 24)), truncate_chars(&item.text, 42).into_owned())
}

/// The strip above the message box of a conversation that messages wait for.
pub fn strip_text(count: usize, next: &ScheduledMessage) -> String {
    if next.status == "failed" {
        return format!("⚠️ Hẹn giờ gửi ({count}) · Chưa gửi được: \"{}\"", truncate_chars(&next.text, 36));
    }
    let when = format_schedule_time(next.deliver_at);
    format!("🕒 Hẹn giờ gửi ({count}) · Tiếp theo lúc {when}: \"{}\"", truncate_chars(&next.text, 36))
}

/// The message a reminder is made for.
pub fn quoted(preview: &str) -> String {
    format!("“{}”", preview.chars().take(80).collect::<String>())
}

pub fn reminders_title(count: usize) -> String {
    format!("Danh sách nhắc hẹn ({count})")
}

/// The two lines of a reminder in the list.
pub fn reminder_lines(item: &ReminderItem, now: i64) -> (String, String) {
    let text: String = item.text_preview.chars().take(60).collect();
    let text = if text.is_empty() { "(không có text)".to_owned() } else { text };
    (text, format_reminder_time(item.due_at, now))
}
