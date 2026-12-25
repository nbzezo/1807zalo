//! Data version of the open conversation, the key that per-frame caches (in-chat filter,
//! quote index, and from 4b the row layout) check before reusing their result.
//!
//! The message list is changed in many places, so the version moves on either of two
//! signals:
//! 1. [`ThreadVersion::bump`], called on the main mutation paths (merging message updates,
//!    local star/pin, edit, recall, translation, delete);
//! 2. a [`fingerprint`] of the list: length, first and last id, and sums of timestamps,
//!    id/text/translation lengths and flags. A change no bump announced still moves the
//!    version. Each frame checks the newest [`TAIL_CHECK`] messages (where sends, edits and
//!    reactions land); every [`FULL_CHECK_EVERY`] frames the whole list, so a change deep in
//!    the history is seen within that many frames.
//!
//! The version only ever grows. Callers key their caches by account and conversation too,
//! since the fingerprint of another conversation could repeat.

use std::hash::{Hash, Hasher};

use crate::chat::ChatMessage;

/// Newest messages summed on every frame.
pub const TAIL_CHECK: usize = 512;
/// Frames between two fingerprints of the whole list.
pub const FULL_CHECK_EVERY: u32 = 60;

/// Cheap summary of `messages`: O(n) integer additions plus hashing the first and last id.
pub fn fingerprint(messages: &[ChatMessage]) -> u64 {
    let mut ts_sum: i64 = 0;
    let mut len_sum: u64 = 0;
    let mut flag_sum: u64 = 0;
    for m in messages {
        ts_sum = ts_sum.wrapping_add(m.ts);
        len_sum = len_sum
            .wrapping_add(m.text.len() as u64)
            .wrapping_add((m.id.len() as u64) << 20)
            .wrapping_add((m.client_message_id.len() as u64) << 28)
            .wrapping_add((m.translation.as_ref().map_or(0, String::len) as u64) << 36)
            .wrapping_add((m.reply_to_id.as_ref().map_or(0, String::len) as u64) << 44);
        flag_sum = flag_sum.wrapping_add(
            u64::from(m.is_starred)
                | u64::from(m.is_pinned) << 1
                | u64::from(m.edited) << 2
                | u64::from(m.is_outgoing) << 3
                | (m.reactions.len() as u64) << 8
                | (m.reaction_summaries.len() as u64) << 24,
        );
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    messages.len().hash(&mut hasher);
    if let Some(first) = messages.first() {
        first.id.hash(&mut hasher);
    }
    if let Some(last) = messages.last() {
        last.id.hash(&mut hasher);
        last.client_message_id.hash(&mut hasher);
    }
    ts_sum.hash(&mut hasher);
    len_sum.hash(&mut hasher);
    flag_sum.hash(&mut hasher);
    hasher.finish()
}

/// Version counter of the open conversation's messages.
#[derive(Debug, Default, Clone)]
pub struct ThreadVersion {
    bumps: u64,
    seen_bumps: u64,
    tail_print: Option<u64>,
    full_print: Option<u64>,
    frames: u32,
    version: u64,
}

impl ThreadVersion {
    /// Announce that message data changed. [`Self::current`] moves at once, so that a lookup before
    /// the next frame does not reuse what was built from the old messages.
    pub fn bump(&mut self) {
        self.bumps = self.bumps.wrapping_add(1);
        self.version += 1;
    }

    /// The version for this frame: a new value after a [`Self::bump`], when the newest
    /// messages (and the list's length and first id) changed, or, on every
    /// [`FULL_CHECK_EVERY`]-th call, when the whole list's [`fingerprint`] changed.
    pub fn observe(&mut self, messages: &[ChatMessage]) -> u64 {
        let tail_start = messages.len().saturating_sub(TAIL_CHECK);
        let tail_print = fingerprint(&messages[tail_start..])
            ^ (messages.len() as u64).rotate_left(32)
            ^ fingerprint(&messages[..messages.len().min(1)]).rotate_left(17);
        let mut changed = self.bumps != self.seen_bumps || self.tail_print != Some(tail_print);
        self.frames = self.frames.wrapping_add(1);
        if changed || self.full_print.is_none() || self.frames.is_multiple_of(FULL_CHECK_EVERY) {
            let full_print = fingerprint(messages);
            changed |= self.full_print != Some(full_print);
            self.full_print = Some(full_print);
        }
        if changed {
            self.seen_bumps = self.bumps;
            self.tail_print = Some(tail_print);
            self.version += 1;
        }
        self.version
    }

    /// The version returned by the last [`Self::observe`].
    pub fn current(&self) -> u64 {
        self.version
    }
}
