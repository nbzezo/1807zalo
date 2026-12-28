//! GUI writes whose outcome the user sees (a toast, a dialog that closes), run on the store
//! writer thread instead of opening SQLite on the UI thread.
//!
//! The GUI queues a [`StoreWriteKind`] through `store_jobs::submit_with_reply`, stamped with the
//! account turn that asked. The write itself always lands in the database of the account that
//! queued it; only the reaction ([`StoreWritten`]) is dropped when [`crate::store_reads::applies`]
//! no longer holds. Writes run in queue order, so a list read queued after one sees it.

use anyhow::Result;

use crate::outgoing_mentions::OutgoingMention;
use crate::scheduler::ScheduledText;
use crate::store::MessageStore;
use crate::thread_script::ScriptWrite;

/// What to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreWriteKind {
    /// Queue a new scheduled message.
    ScheduleAdd {
        thread_id: String,
        thread_name: String,
        is_group: bool,
        text: String,
        /// Members tagged in `text`.
        mentions: Vec<OutgoingMention>,
        deliver_at: i64,
        now_ts: i64,
    },
    /// Change the text and time of a scheduled message still waiting.
    ScheduleUpdate { id: i64, text: String, mentions: Vec<OutgoingMention>, deliver_at: i64 },
    /// Cancel a scheduled message still waiting.
    ScheduleCancel { id: i64 },
    /// Remind the user about one message at `due_at`.
    ReminderAdd { thread_id: String, msg_id: String, due_at: i64, preview: String, now_sec: i64 },
    /// Store the note of a group as typed (`text`) at `updated_at` (seconds).
    GroupNote { thread_id: String, text: String, updated_at: i64 },
    /// Change the scripts of a conversation.
    Script(ScriptWrite),
}

/// The outcome of one [`StoreWriteKind`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreWritten {
    ScheduleAdded,
    /// `false`: the message is being sent or no longer waits.
    ScheduleUpdated(bool),
    /// `false`: no message left that could be cancelled.
    ScheduleCancelled(bool),
    ReminderAdded,
    GroupNoteSaved,
    ScriptWritten,
}

/// Run `kind` against `store`.
///
/// # Errors
/// Returns the validation or SQLite error of the write.
pub fn run(kind: &StoreWriteKind, store: &mut MessageStore) -> Result<StoreWritten> {
    let written = match kind {
        StoreWriteKind::ScheduleAdd { thread_id, thread_name, is_group, text, mentions, deliver_at, now_ts } => {
            crate::scheduler::schedule_message_on(
                &store.conn,
                thread_id,
                thread_name,
                *is_group,
                ScheduledText { text, mentions },
                *deliver_at,
                *now_ts,
            )?;
            StoreWritten::ScheduleAdded
        }
        StoreWriteKind::ScheduleUpdate { id, text, mentions, deliver_at } => StoreWritten::ScheduleUpdated(
            crate::scheduler::update_scheduled_message_on(
                &store.conn,
                *id,
                ScheduledText { text, mentions },
                *deliver_at,
            )?,
        ),
        StoreWriteKind::ScheduleCancel { id } => StoreWritten::ScheduleCancelled(
            crate::scheduler::cancel_scheduled_message_on(&store.conn, *id)?,
        ),
        StoreWriteKind::ReminderAdd { thread_id, msg_id, due_at, preview, now_sec } => {
            store.add_reminder(thread_id, msg_id, *due_at, preview, *now_sec)?;
            StoreWritten::ReminderAdded
        }
        StoreWriteKind::GroupNote { thread_id, text, updated_at } => {
            store.set_group_note(thread_id, text, *updated_at)?;
            StoreWritten::GroupNoteSaved
        }
        StoreWriteKind::Script(write) => {
            write.run(store)?;
            StoreWritten::ScriptWritten
        }
    };
    crate::due_gate::note_write();
    Ok(written)
}

/// Whether a group note saved as `saved` may clear the "not saved yet" mark of a draft that now
/// reads `current`. Text typed after the save was queued keeps the mark, so it is saved too.
pub fn group_note_save_settles(saved: &str, current: Option<&str>) -> bool {
    current.unwrap_or_default() == saved
}

/// Whether a reminder saved for `(thread_id, msg_id)` may close the picker that now holds
/// `picked`. A different message picked meanwhile keeps its picker open.
pub fn reminder_save_closes_picker(thread_id: &str, msg_id: &str, picked: Option<(&str, &str)>) -> bool {
    picked.is_some_and(|(tid, mid)| tid == thread_id && mid == msg_id)
}

/// Whether a scheduled message saved as `saved` may clear the composer that now holds
/// `composer`: only while it still holds that text (trimmed), not something typed since.
pub fn schedule_save_clears_composer(saved: &str, composer: &str) -> bool {
    composer.trim() == saved.trim()
}
