//! The board of personal notes: its pages, columns and wording.

use std::ops::Range;

use crate::note_reminders::ReminderStatus;
use crate::personal_notes::{NoteRepeat, NoteView, PersonalNote};

pub const PAGE_SIZE: usize = 48;
/// Blocks shown on a card before the rest is left to the editor.
pub const PREVIEW_BLOCKS: usize = 8;
/// Narrowest column of cards, and the space between two columns.
pub const CARD_MIN_WIDTH: f32 = 240.0;
pub const CARD_GAP: f32 = 12.0;
/// Widest a card gets in "Danh sách".
pub const LIST_MAX_WIDTH: f32 = 720.0;
pub const UNTITLED: &str = "Ghi chú không tiêu đề";
/// The three views in the order of their tabs.
pub const VIEWS: [(NoteView, &str); 3] =
    [(NoteView::All, "Tất cả"), (NoteView::Archive, "Lưu trữ"), (NoteView::Trash, "Thùng rác")];

pub fn page_range(page: &mut usize, count: usize) -> Range<usize> {
    *page = (*page).min(count.saturating_sub(1) / PAGE_SIZE);
    let start = *page * PAGE_SIZE;
    start..start.saturating_add(PAGE_SIZE).min(count)
}

pub fn preview(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut result: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

/// Width of the card area and its number of columns.
pub fn columns(available: f32, list: bool) -> (f32, usize) {
    if list {
        return (available.min(LIST_MAX_WIDTH), 1);
    }
    (available, (((available + CARD_GAP) / (CARD_MIN_WIDTH + CARD_GAP)) as usize).max(1))
}

pub fn title_or_untitled(note: &PersonalNote) -> String {
    let title = note.title.trim();
    if title.is_empty() {
        UNTITLED.to_owned()
    } else {
        title.to_owned()
    }
}

/// Whether the title or the text of `note` contains `query`, which is trimmed and in lower case.
pub fn contains(note: &PersonalNote, query: &str) -> bool {
    query.is_empty() || note.title.to_lowercase().contains(query) || note.body.to_lowercase().contains(query)
}

/// "12 ghi chú" beside the heading.
pub fn count_text(view: NoteView, count: usize) -> String {
    match view {
        NoteView::Trash => format!("{count} ghi chú trong thùng rác"),
        NoteView::Archive => format!("{count} ghi chú lưu trữ"),
        NoteView::All => format!("{count} ghi chú"),
    }
}

/// Placeholder and accessible name of the search field.
pub fn search_texts(view: NoteView) -> (&'static str, &'static str) {
    if view == NoteView::Trash {
        ("Tìm trong thùng rác", "Tìm trong thùng rác")
    } else {
        ("Tìm tiêu đề hoặc nội dung", "Tìm ghi chú")
    }
}

/// What the archive and the trash say above their cards.
pub fn view_hint(view: NoteView) -> Option<&'static str> {
    match view {
        NoteView::All => None,
        NoteView::Trash => Some("Ghi chú ở đây không hiện trên bảng và không nhắc lịch. Mở một ghi chú để xem; muốn sửa thì khôi phục trước."),
        NoteView::Archive => Some("Ghi chú lưu trữ không hiện trên bảng chính. Bỏ lưu trữ để đưa trở lại."),
    }
}

/// Title and hint of an empty board.
pub fn empty_texts(view: NoteView) -> (&'static str, &'static str) {
    match view {
        NoteView::Trash => ("Thùng rác trống", "Ghi chú đã xóa sẽ nằm ở đây."),
        NoteView::Archive => ("Chưa có ghi chú lưu trữ", "Lưu trữ ghi chú để cất khỏi bảng chính mà không xóa."),
        NoteView::All => ("Chưa có ghi chú phù hợp", "Ghi nhanh một ý ở ô phía trên hoặc bỏ bộ lọc."),
    }
}

/// The question before a note is deleted for good.
pub fn delete_question(note: &PersonalNote) -> String {
    let title = note.title.trim();
    let name = if title.is_empty() { "Ghi chú này".to_owned() } else { format!("“{}”", preview(title, 60)) };
    match note.attachments.len() {
        0 => format!("{name} sẽ bị xóa khỏi máy. Không thể khôi phục."),
        files => format!("{name} và {files} tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục."),
    }
}

/// Accessible name of a card.
pub fn card_name(note: &PersonalNote) -> String {
    match note.title.trim() {
        "" => "Mở ghi chú không tiêu đề".to_owned(),
        title => format!("Mở ghi chú {title}"),
    }
}

/// "Xóa 24/12" on a card in the trash.
pub fn deleted_text(note: &PersonalNote) -> Option<String> {
    let deleted = chrono::DateTime::from_timestamp_millis(note.deleted_at_ms?)?;
    Some(format!("Xóa {}", deleted.with_timezone(&chrono::Local).format("%d/%m")))
}

pub fn repeat_name(repeat: NoteRepeat) -> &'static str {
    match repeat {
        NoteRepeat::Once => "Một lần",
        NoteRepeat::Daily => "Hằng ngày",
        NoteRepeat::Weekly => "Hằng tuần",
    }
}

pub fn reminder_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|date| date.with_timezone(&chrono::Local).format("%H:%M · %d/%m/%Y").to_string())
        .unwrap_or_else(|| "Thời gian không hợp lệ".into())
}

pub fn reminder_status_text(status: ReminderStatus) -> String {
    match status {
        ReminderStatus::Scheduled(at) => format!("Nhắc lúc {}", reminder_time(at)),
        ReminderStatus::Pending(at) => format!("Đang chờ nhắc · nhận lúc {}", reminder_time(at)),
        ReminderStatus::Completed => "Đã nhắc một lần".into(),
    }
}
