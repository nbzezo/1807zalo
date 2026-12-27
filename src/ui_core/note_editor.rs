//! Wording of the note editor and of the reminder popup.

use chrono::{DateTime, Local, NaiveDateTime};

use super::date_pick::{day_word, time_left};
use crate::note_blocks::plain;
use crate::note_draft::NoteDraft;
use crate::personal_notes::PersonalNote;

pub const REMINDER_EXAMPLES: &str = "+30m, 18:30, 25/12 09:00";
pub const REMINDER_SCOPE: &str = if cfg!(windows) {
    "Nhắc trên máy khi ứng dụng đang chạy và đã đăng nhập đúng tài khoản. Khi khóa hoặc tắt thông báo, nhắc sẽ chờ."
} else {
    "Chưa có thông báo nhắc ghi chú trên hệ điều hành này. Lịch hiện chỉ được lưu trên máy."
};

fn local(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms).map(|time| time.with_timezone(&Local))
}

/// "14:20"; empty for a time out of range.
fn clock(ms: i64) -> String {
    local(ms).map(|time| time.format("%H:%M").to_string()).unwrap_or_default()
}

/// "14:20" today, "24/12/2026" on other days.
fn stamp(ms: i64, now: DateTime<Local>) -> String {
    let format = |time: DateTime<Local>| {
        let same_day = time.date_naive() == now.date_naive();
        time.format(if same_day { "%H:%M" } else { "%d/%m/%Y" }).to_string()
    };
    local(ms).map(format).unwrap_or_default()
}

/// The line under the title bar about saving.
pub fn save_status(draft: &NoteDraft) -> String {
    if draft.error.is_some() {
        "Chưa lưu được".to_owned()
    } else if draft.dirty {
        "Đang chờ tự lưu…".to_owned()
    } else if draft.note.id.is_none() {
        "Bản nháp mới · tự lưu khi bạn gõ".to_owned()
    } else {
        format!("Đã lưu lúc {} · tự lưu khi bạn gõ", clock(draft.note.updated_at_ms))
    }
}

/// The question before the changes since the last save are dropped.
pub fn discard_question(note: &PersonalNote) -> String {
    if note.id.is_some() {
        format!("Ghi chú quay về bản đã lưu lúc {}.", clock(note.updated_at_ms))
    } else {
        "Bản nháp mới này sẽ bị bỏ.".to_owned()
    }
}

/// Words the user wrote: a title taken from the text does not count again.
fn word_count(note: &PersonalNote) -> usize {
    let words = |text: &str| text.split_whitespace().count();
    let title = if note.is_titled_by_text() { 0 } else { words(&note.title) };
    title + words(&plain(&note.body)) + note.checklist.iter().map(|item| words(&item.text)).sum::<usize>()
}

/// "Sửa lần cuối 14:20 · 35 từ" at the bottom, and the longer text of its tooltip.
pub fn footer_texts(note: &PersonalNote, now: DateTime<Local>) -> (String, String) {
    let words = word_count(note);
    if note.id.is_none() {
        let hint = "Ghi chú mới · Ctrl+S để lưu ngay · Esc để đóng".to_owned();
        return (format!("Ghi chú mới · {words} từ"), hint);
    }
    let (created, edited) = (stamp(note.created_at_ms, now), stamp(note.updated_at_ms, now));
    (format!("Sửa lần cuối {edited} · {words} từ"), format!("Tạo {created} · Sửa lần cuối {edited} · Esc để đóng"))
}

/// One-click reminder times and the text each one puts in the field.
pub fn reminder_picks(now: NaiveDateTime) -> Vec<(&'static str, String)> {
    let mut picks = vec![("Sau 15 phút", "+15m".to_owned()), ("Sau 30 phút", "+30m".to_owned())];
    if now.format("%H:%M").to_string().as_str() < "18:30" {
        picks.push(("Hôm nay 18:30", "18:30".to_owned()));
    }
    if let Some(tomorrow) = now.date().succ_opt() {
        picks.push(("Mai 08:00", format!("{} 08:00", tomorrow.format("%d/%m/%Y"))));
    }
    picks
}

/// "Hạn 17:00 hôm nay · còn 15 phút" (tasks) or "Nhắc lúc 17:00 hôm nay" (notes).
pub fn reminder_due_line(is_task: bool, due_ms: i64, now: NaiveDateTime) -> Option<String> {
    let due = local(due_ms)?.naive_local();
    let word = day_word(due.date(), now.date());
    let day = if word.starts_with("Hôm") || word.starts_with("Ngày") { word.to_lowercase() } else { word };
    let when = format!("{} {day}", due.format("%H:%M"));
    Some(if is_task { format!("Hạn {when} · {}", time_left(due, now)) } else { format!("Nhắc lúc {when}") })
}
