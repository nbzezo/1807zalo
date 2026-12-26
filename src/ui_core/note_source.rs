//! The "Tin gốc" card of notes and tasks: whose message it is and whether it can be opened.

use crate::chat::{ChatMessage, Thread};
use crate::message_navigation::{message_matches_reference, unique_reference_index};
use crate::personal_notes::MessageSource;

pub const NOT_LOADED: &str = "Chưa tải được tin gốc. Mở hội thoại và tải thêm lịch sử nếu cần.";

/// What the card shows.
#[derive(Debug, PartialEq, Eq)]
pub struct SourceCard {
    pub sender: String,
    /// "Tên · Hội thoại · giờ".
    pub line: String,
    /// Why the message cannot be opened now; `None` when it can.
    pub problem: Option<&'static str>,
    /// The message is in memory.
    pub loaded: bool,
}

fn find<'a>(thread: &'a Thread, source: &MessageSource) -> Option<&'a ChatMessage> {
    unique_reference_index(&thread.messages, &source.message_id).and_then(|index| thread.messages.get(index))
}

fn problem(threads: &[Thread], source: &MessageSource) -> Option<&'static str> {
    let mut same = threads.iter().filter(|thread| thread.id == source.thread_id);
    let Some(thread) = same.next() else {
        return Some("Chưa có hội thoại trong danh sách. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
    };
    if same.next().is_some() {
        return Some("Hội thoại có định danh trùng. Hãy đồng bộ lại rồi thử; liên kết vẫn được giữ.");
    }
    let named = |message: &&ChatMessage| message_matches_reference(message, &source.message_id);
    if thread.messages.iter().filter(named).take(2).count() > 1 {
        return Some("Định danh tin gốc đang trùng. Hãy đồng bộ lại hội thoại rồi thử; liên kết vẫn được giữ.");
    }
    find(thread, source)
        .is_some_and(crate::note_message::unavailable)
        .then_some("Tin nhắn đã thu hồi hoặc hết hạn, không còn khả dụng. Bạn có thể gỡ liên kết.")
}

impl SourceCard {
    pub fn of(threads: &[Thread], source: &MessageSource) -> Self {
        let thread = threads.iter().find(|thread| thread.id == source.thread_id);
        let message = thread.and_then(|thread| find(thread, source));
        let sender = message
            .map(|message| message.sender.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| source.display_name.clone());
        let mut line = sender.clone();
        if let Some(thread) = thread.filter(|thread| thread.name != sender) {
            line.push_str(&format!(" · {}", thread.name));
        }
        if let Some(time) = message.and_then(|message| chrono::DateTime::from_timestamp_millis(message.ts)) {
            line.push_str(&format!(" · {}", time.with_timezone(&chrono::Local).format("%d/%m, %H:%M")));
        }
        Self { sender, line, problem: problem(threads, source), loaded: message.is_some() }
    }
}
