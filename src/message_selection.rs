//! Multi-select of chat messages for batch actions (delete for me).
//!
//! A selection belongs to one conversation and names messages by `(id, ts)`, the same pair the
//! bubble context menu keys on, so it survives list reloads that reorder or re-index messages.

use std::collections::BTreeSet;

use crate::chat::ChatMessage;

/// Stable identity of one message inside a conversation.
pub type MessageKey = (String, i64);

/// The key a selection uses for `msg`.
pub fn message_key(msg: &ChatMessage) -> MessageKey {
    (msg.id.clone(), msg.ts)
}

/// Messages picked in one conversation while selection mode is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessageSelection {
    thread_id: String,
    keys: BTreeSet<MessageKey>,
}

impl MessageSelection {
    /// Start selection mode in `thread_id` with nothing picked.
    pub fn new(thread_id: impl Into<String>) -> Self {
        Self { thread_id: thread_id.into(), keys: BTreeSet::new() }
    }

    /// The conversation this selection belongs to.
    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    /// Number of picked messages.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// True when nothing is picked.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// True when `msg` is picked.
    pub fn contains(&self, msg: &ChatMessage) -> bool {
        self.keys.contains(&message_key(msg))
    }

    /// Pick `msg`.
    pub fn select(&mut self, msg: &ChatMessage) {
        self.keys.insert(message_key(msg));
    }

    /// Pick `msg` when it is not picked, unpick it otherwise. Returns whether it is now picked.
    pub fn toggle(&mut self, msg: &ChatMessage) -> bool {
        let key = message_key(msg);
        if self.keys.remove(&key) {
            false
        } else {
            self.keys.insert(key);
            true
        }
    }

    /// Toggle a whole row of messages (an album) as one: when every one is picked they are all
    /// unpicked, otherwise all of them are picked.
    pub fn toggle_group<'a>(&mut self, msgs: impl IntoIterator<Item = &'a ChatMessage> + Clone) {
        let all_picked = msgs.clone().into_iter().all(|m| self.contains(m));
        for m in msgs {
            if all_picked {
                self.keys.remove(&message_key(m));
            } else {
                self.keys.insert(message_key(m));
            }
        }
    }

    /// Drop picks whose message is no longer in `messages` (deleted, recalled away).
    pub fn retain_present(&mut self, messages: &[ChatMessage]) {
        let present: BTreeSet<MessageKey> = messages.iter().map(message_key).collect();
        self.keys.retain(|k| present.contains(k));
    }

    /// The picked messages of `messages`, in conversation order.
    pub fn picked<'a>(&self, messages: &'a [ChatMessage]) -> Vec<&'a ChatMessage> {
        messages.iter().filter(|m| self.contains(m)).collect()
    }
}

/// Toast text after a batch delete of `total` messages of which `deleted` succeeded.
pub fn batch_delete_summary(deleted: usize, total: usize) -> String {
    if deleted == total {
        format!("Đã xóa {deleted} tin nhắn ở phía bạn")
    } else if deleted == 0 {
        format!("Xóa {total} tin nhắn thất bại")
    } else {
        format!("Đã xóa {deleted}/{total} tin nhắn, {} tin xóa thất bại", total - deleted)
    }
}
