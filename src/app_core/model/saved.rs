//! Saved messages of an account, with the note and the deadline the user gives them.

use std::collections::{HashMap, HashSet};

use super::inbox::is_hidden_locked;
use crate::app_core::settings::AppSettings;
use crate::chat::Thread;
use crate::scheduler::{format_schedule_time, parse_custom_schedule_input};
use crate::store::{db_path_for_account, SavedItem};
use crate::text_norm::nfc;

pub const TITLE: &str = "Đã lưu";
pub const ABOUT: &str = "Tin đã lưu (mọi hội thoại). Star = lưu, đồng bộ 2 chiều.";
pub const NONE_YET: &str = "Chưa có tin nào. Bấm … trên tin nhắn → Lưu tin nhắn.";
pub const UNSAVE: &str = "Bỏ lưu";
pub const JUMP: &str = "Nhảy tới →";
pub const SAVE: &str = "Lưu";
pub const DROP_DUE: &str = "Bỏ hạn";
pub const DUE_DROPPED: &str = "Đã bỏ hạn";
pub const NOTE_HINT: &str = "Ghi chú…";
pub const DUE_HINT: &str = "Hạn YYYY-MM-DD HH:MM";
pub const UNSAVED: &str = "Đã bỏ lưu tin nhắn";
pub const NOTED: &str = "Đã lưu ghi chú";
pub const THREAD_GONE: &str = "Hội thoại chưa tải trong RAM";

/// What a window shows of a saved message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedCard {
    pub title: String,
    pub body: String,
    /// The body is not the message, which was deleted.
    pub body_muted: bool,
    pub can_jump: bool,
    pub sender: Option<String>,
    pub note: Option<String>,
    /// The deadline and whether it has passed.
    pub due: Option<(String, bool)>,
}

/// The note and the deadline to store for a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedNote {
    pub msg_id: String,
    pub thread_id: String,
    pub note: String,
    pub due_at: i64,
}

#[derive(Debug, Default)]
pub struct SavedBox {
    pub items: Vec<SavedItem>,
    /// Notes and deadlines being typed, by message.
    notes: HashMap<String, String>,
    dues: HashMap<String, String>,
}

pub fn card(item: &SavedItem, now: i64) -> SavedCard {
    let shown = crate::saved_view::view(item);
    let title = if item.thread_name.is_empty() { &item.thread_id } else { &item.thread_name };
    let late = item.due_at <= now;
    let due = format!("{} {}", if late { "TỚI HẠN" } else { "Hạn" }, format_schedule_time(item.due_at));
    SavedCard {
        title: title.clone(),
        body: shown.body,
        body_muted: shown.body_muted,
        can_jump: shown.can_jump,
        sender: (!item.sender_name.is_empty()).then(|| format!("— {}", nfc(&item.sender_name))),
        note: (!item.note.is_empty()).then(|| item.note.clone()),
        due: (item.due_at > 0).then_some((due, late)),
    }
}

/// The messages that may be shown and told about. One of a conversation behind the PIN is left out
/// until the PIN is entered; a deadline that passed meanwhile is told after that.
pub fn shown(
    items: &[SavedItem],
    settings: &AppSettings,
    unlocked: &HashSet<String>,
    threads: &[Thread],
) -> Vec<SavedItem> {
    let is_open = |item: &&SavedItem| {
        let marked = threads.iter().any(|thread| thread.id == item.thread_id && thread.presentation.hidden);
        !is_hidden_locked(settings, unlocked, &item.thread_id, marked)
    };
    items.iter().filter(is_open).cloned().collect()
}

/// What is told about a saved message whose deadline has passed.
pub fn due_told(item: &SavedItem) -> String {
    let start: String = crate::saved_view::view(item).body.chars().take(60).collect();
    format!("⏰ Đã lưu tới hạn ({}): {start}", format_schedule_time(item.due_at))
}

impl SavedBox {
    /// Text of the note field of a message.
    pub fn note_text(&self, item: &SavedItem) -> String {
        self.notes.get(&item.msg_id).unwrap_or(&item.note).clone()
    }

    /// Text of the deadline field of a message.
    pub fn due_text(&self, item: &SavedItem) -> String {
        self.dues.get(&item.msg_id).cloned().unwrap_or_default()
    }

    pub fn type_note(&mut self, msg_id: &str, text: String) {
        self.notes.insert(msg_id.to_owned(), text);
    }

    pub fn type_due(&mut self, msg_id: &str, text: String) {
        self.dues.insert(msg_id.to_owned(), text);
    }

    /// What to store of what was typed. An empty deadline leaves the one before; one that cannot be
    /// read is an error, and everything typed stays.
    pub fn typed(&self, item: &SavedItem, now: i64) -> Result<SavedNote, String> {
        let due = self.due_text(item);
        let due_at = if due.trim().is_empty() { item.due_at } else { parse_custom_schedule_input(&due, now)? };
        let (msg_id, thread_id) = (item.msg_id.clone(), item.thread_id.clone());
        Ok(SavedNote { msg_id, thread_id, note: self.note_text(item), due_at })
    }

    /// Take the deadline off a message. What is being typed stays. Returns what to store.
    pub fn without_due(&mut self, item: &SavedItem) -> SavedNote {
        if let Some(known) = self.items.iter_mut().find(|known| known.msg_id == item.msg_id) {
            known.due_at = 0;
        }
        let (msg_id, thread_id) = (item.msg_id.clone(), item.thread_id.clone());
        SavedNote { msg_id, thread_id, note: item.note.clone(), due_at: 0 }
    }

    /// A note was handed to the store: show it, and what is stored in the fields again.
    pub fn noted(&mut self, note: &SavedNote) {
        if let Some(item) = self.items.iter_mut().find(|item| item.msg_id == note.msg_id) {
            item.note.clone_from(&note.note);
            item.due_at = note.due_at;
        }
        self.forget_typed(&note.msg_id);
    }

    /// The fields of a message show what is stored again.
    pub fn forget_typed(&mut self, msg_id: &str) {
        self.notes.remove(msg_id);
        self.dues.remove(msg_id);
    }
}

pub fn store_note(uin: &str, note: SavedNote) {
    let db = db_path_for_account(uin);
    crate::store_jobs::shared().submit(db, "gui::saved_note", move |store| {
        store.set_saved_note_due(&note.msg_id, &note.thread_id, &note.note, note.due_at)
    });
}
