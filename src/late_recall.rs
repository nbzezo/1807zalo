//! Recalls of messages that are not loaded.
//!
//! A recall names its target but has the time of the recall. Merged into a conversation that does not
//! hold the target, it would become the newest message and move the conversation to the top. Such
//! a recall only changes the stored copy of its target.

use rusqlite::{params, OptionalExtension};

use crate::chat::{ChatMessage, Thread};
use crate::store::{MessageStore, StoredMessage};

const RECALLED: &str = "[Tin nhắn đã thu hồi]";

/// A recall and the conversation it is for.
#[derive(Debug, Clone)]
pub struct LateRecall {
    pub thread_id: String,
    pub recall: ChatMessage,
}

/// Take the recalls out of `updates` whose target is not among the messages `held` returns for the
/// conversation. Conversations `held` does not know are left alone, and those that brought nothing
/// else are dropped.
pub fn take<'a>(updates: &mut Vec<Thread>, held: impl Fn(&str) -> Option<&'a [ChatMessage]>) -> Vec<LateRecall> {
    let mut late = Vec::new();
    updates.retain_mut(|update| {
        if !update.messages.iter().any(is_recall) {
            return true;
        }
        let Some(messages) = held(&update.id) else { return true };
        let is_late = |m: &ChatMessage| is_recall(m) && !crate::chat::holds_message(messages, m);
        let (taken, left): (Vec<_>, _) = std::mem::take(&mut update.messages).into_iter().partition(is_late);
        update.messages = left;
        if taken.is_empty() {
            return true;
        }
        late.extend(taken.into_iter().map(|recall| LateRecall { thread_id: update.id.clone(), recall }));
        crate::tombstone::rebuild_preview(update);
        !update.messages.is_empty()
    });
    late
}

fn is_recall(message: &ChatMessage) -> bool {
    message.text.trim() == RECALLED
}

/// Tell of a recall in the row of `thread` when its target is what the row shows. Returns whether it is.
pub fn show_in_preview(thread: &mut Thread, recall: &ChatMessage) -> bool {
    let shown = &thread.presentation;
    if recall.id.is_empty() || shown.last_message_id != recall.id {
        return false;
    }
    if shown.last_outgoing || thread.preview.trim().is_empty() {
        thread.preview = RECALLED.to_owned();
    } else if !thread.preview.starts_with("[Đã thu hồi]") && thread.preview != RECALLED {
        thread.preview.insert_str(0, "[Đã thu hồi] ");
    }
    true
}

impl MessageStore {
    /// Mark the stored target of `late` as recalled, at the time it was sent. Returns whether there is one.
    ///
    /// # Errors
    /// Returns an error if SQLite cannot be read or written.
    pub fn recall_stored(&mut self, late: &LateRecall) -> anyhow::Result<bool> {
        let mut row = StoredMessage::from(&late.recall);
        let client_id = late.recall.client_message_id.trim();
        let client_id = if client_id == "0" { "" } else { client_id };
        let target = self
            .conn
            .query_row(
                "SELECT msg_id, ts, COALESCE(is_outgoing, 0) FROM messages
                 WHERE thread_id = ?1 AND ((?2 <> '' AND msg_id = ?2)
                    OR (?3 <> '' AND (cli_msg_id = ?3 OR msg_id = 'out_' || ?3)))
                 ORDER BY msg_id = ?2 DESC LIMIT 1",
                params![late.thread_id, row.msg_id, client_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((msg_id, ts, is_outgoing)) = target else { return Ok(false) };
        row.thread_id.clone_from(&late.thread_id);
        (row.msg_id, row.ts, row.is_outgoing) = (msg_id, ts, is_outgoing);
        self.upsert_message(&row)?;
        Ok(true)
    }
}
