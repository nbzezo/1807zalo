//! Display refreshes of the GUI that read the account database on the store writer thread.
//!
//! The GUI used to open SQLite on the UI thread for these lists. It now queues a
//! [`StoreReadKind`] through `store_jobs::submit_with_reply`, stamped with the account turn
//! that asked, and applies the [`StoreRead`] only if [`applies`] still holds when it arrives.
//! Reads queue behind the writes submitted before them, so they see those writes.

use std::collections::HashMap;

use anyhow::Result;

use crate::account_manager::AccountStamp;
use crate::app_core::model::phone_lookup::vanish_with;
use crate::chat::{ChatMessage, SidebarMember, VanishSetting};
use crate::scheduler::ScheduledMessage;
use crate::store::{MessageEditRecord, MessageStore, ReminderItem, SavedItem};
use crate::thread_draft::LoadedDrafts;
use crate::thread_script::{ScriptLog, ThreadScript};

/// Lines of the log of scripts that are shown.
pub const SCRIPT_LOG_LINES: usize = 30;

/// What to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreReadKind {
    /// Scheduled messages still waiting (pending, sending, failed). `announce_sent` is set when
    /// the worker reported a send, so a shorter list means it went out on its own.
    Scheduled { announce_sent: bool },
    /// The whole "Đã lưu" box.
    Saved,
    /// Saved items whose reminder is due at `now_sec`.
    DueSaved { now_sec: i64 },
    /// Items per shared label of the account.
    LabelUsage,
    /// Earlier texts of one edited message ("Lịch sử sửa").
    EditHistory { msg_id: String },
    /// Draft badges, stored drafts and the reminder list. `change_mark` is the GUI's
    /// [`crate::thread_draft::DraftChangeLog::mark`] when the read was queued.
    DraftsReminders { change_mark: u64 },
    /// Keyword watches of one group, read after an add (`added`, to report a failed save) or a
    /// removal queued just before.
    GroupWatch { thread_id: String, added: Option<String> },
    /// The note and the keyword watches of one group.
    GroupNote { thread_id: String },
    /// Scripts of one conversation and the newest lines of their log. `ticket` tells the reads of
    /// one conversation apart.
    ThreadScripts { thread_id: String, ticket: u64 },
    /// Messages still scheduled for a conversation the user asked to delete, for the confirm
    /// dialog. Carries the dialog's other fields back.
    DeleteThreadConfirm { thread_id: String, thread_name: String, is_group: bool, last_msg_id: String },
    /// When messages with `person` delete themselves, to open a conversation that is not listed.
    NewChat { person: SidebarMember },
    /// The message a draft answers, when it is not loaded.
    ReplyMessage { thread_id: String, msg_id: String },
}

/// The rows read for one [`StoreReadKind`].
#[derive(Debug)]
pub enum StoreRead {
    Scheduled(Vec<ScheduledMessage>),
    Saved(Vec<SavedItem>),
    DueSaved(Vec<SavedItem>),
    LabelUsage(HashMap<i64, usize>),
    EditHistory { msg_id: String, rows: Vec<MessageEditRecord> },
    DraftsReminders { change_mark: u64, drafts: LoadedDrafts, reminders: Vec<ReminderItem> },
    GroupWatch { thread_id: String, added: Option<String>, keywords: Vec<String> },
    GroupNote { thread_id: String, note: String, keywords: Vec<String> },
    ThreadScripts { thread_id: String, ticket: u64, scripts: Vec<ThreadScript>, logs: Vec<ScriptLog> },
    DeleteThreadConfirm { thread_id: String, thread_name: String, is_group: bool, last_msg_id: String, scheduled: usize },
    NewChat { person: SidebarMember, vanish: Option<VanishSetting> },
    ReplyMessage { thread_id: String, msg_id: String, message: Option<Box<ChatMessage>> },
}

/// Run `kind` against `store` for `account`.
///
/// # Errors
/// Returns the SQLite error of the read.
pub fn run(kind: StoreReadKind, store: &MessageStore, account: &str) -> Result<StoreRead> {
    Ok(match kind {
        StoreReadKind::Scheduled { .. } => {
            StoreRead::Scheduled(crate::scheduler::list_pending_scheduled_on(&store.conn, None)?)
        }
        StoreReadKind::Saved => StoreRead::Saved(store.list_saved_items()),
        StoreReadKind::DueSaved { now_sec } => StoreRead::DueSaved(store.due_saved_items(now_sec)),
        StoreReadKind::EditHistory { msg_id } => {
            let rows = store.list_message_edits(&msg_id);
            StoreRead::EditHistory { msg_id, rows }
        }
        StoreReadKind::DraftsReminders { change_mark } => {
            StoreRead::DraftsReminders {
                change_mark,
                drafts: LoadedDrafts::read(store),
                reminders: store.list_reminders(),
            }
        }
        StoreReadKind::GroupWatch { thread_id, added } => {
            let keywords = store.list_group_watch(&thread_id);
            StoreRead::GroupWatch { thread_id, added, keywords }
        }
        StoreReadKind::GroupNote { thread_id } => {
            let note = store.group_note_checked(&thread_id)?;
            StoreRead::GroupNote { note, keywords: store.list_group_watch(&thread_id), thread_id }
        }
        StoreReadKind::ThreadScripts { thread_id, ticket } => {
            let scripts = store.list_thread_scripts(&thread_id);
            let logs = store.list_script_logs(&thread_id, SCRIPT_LOG_LINES);
            StoreRead::ThreadScripts { thread_id, ticket, scripts, logs }
        }
        StoreReadKind::DeleteThreadConfirm { thread_id, thread_name, is_group, last_msg_id } => {
            let scheduled = crate::scheduler::count_cancellable_for_thread(&store.conn, &thread_id, is_group)?;
            StoreRead::DeleteThreadConfirm { thread_id, thread_name, is_group, last_msg_id, scheduled }
        }
        StoreReadKind::NewChat { person } => {
            let vanish = vanish_with(store, &person.id);
            StoreRead::NewChat { person, vanish }
        }
        StoreReadKind::ReplyMessage { thread_id, msg_id } => {
            let message = crate::history_jump::stored_message(store, &thread_id, &msg_id)?.map(Box::new);
            StoreRead::ReplyMessage { thread_id, msg_id, message }
        }
        StoreReadKind::LabelUsage => {
            StoreRead::LabelUsage(crate::labels::Labels::new(&store.conn, account)?.usage()?)
        }
    })
}

/// Whether a read stamped `origin` may change what the GUI shows for `gui_uin` / `gui_epoch`:
/// the same account turn. A switch that is still in flight keeps the turn, so a switch that
/// fails does not lose the reply; one that succeeds starts a new turn and drops it.
pub fn applies(origin: &AccountStamp, gui_uin: &str, gui_epoch: u64) -> bool {
    crate::account_bind::result_applies(origin, gui_uin, gui_epoch)
}

/// Whether applying a scheduled list of `new_len` rows over `prev_len` means the worker sent
/// a scheduled message on its own (chime and toast).
pub fn announces_auto_send(kind: &StoreReadKind, prev_len: usize, new_len: usize) -> bool {
    matches!(kind, StoreReadKind::Scheduled { announce_sent: true }) && new_len < prev_len
}

/// The keyword to store for a watch typed as `input` (trimmed, lower case, as
/// `MessageStore::add_group_watch` stores it), or `None` when it is blank or already watched.
pub fn watch_keyword_to_add(existing: &[String], input: &str) -> Option<String> {
    let kw = input.trim().to_lowercase();
    if kw.is_empty() || existing.iter().any(|k| k.trim().to_lowercase() == kw) {
        return None;
    }
    Some(kw)
}

/// Whether a watch list read after adding `added` lacks it, so the add was not saved.
pub fn watch_list_lacks(keywords: &[String], added: &str) -> bool {
    !keywords.iter().any(|k| k.trim().to_lowercase() == added)
}
