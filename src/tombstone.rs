//! Delete marks (F-T10a-1, F-T10b-2, F-T10b-4): a deleted message never comes back into storage,
//! and a deleted conversation only reappears when storage holds a message for it.
//!
//! Two tables keep the marks: `deleted_messages` (ids of every deleted message) and `thread_cuts`
//! (per conversation: the newest deleted incoming time and whether an empty conversation stays
//! hidden). SQLite triggers on `messages`, `message_edits` and `bridge_files` drop late writes;
//! [`Tombstones::admits`] applies the same rule in RAM so the GUI never disagrees with storage.

use std::collections::{HashMap, HashSet};

/// How far past the delete time a cut may reach, so a sender clock that runs ahead cannot hide
/// new messages for longer than this.
pub const CUT_MARGIN_MS: i64 = 60_000;

/// Normalised message time in milliseconds, or `None` when the time is unusable.
///
/// Times below 10^10 are seconds. `None` (absent, zero or negative) means the message is only
/// matched by id. The SQL twin is [`norm_sql`].
pub fn norm_ts(ts: i64) -> Option<i64> {
    match crate::clock::normalize_ts_ms(ts) {
        0 => None,
        ms => Some(ms),
    }
}

/// SQL expression of [`norm_ts`] for `column`.
pub fn norm_sql(column: &str) -> String {
    format!(
        "(CASE WHEN {column} IS NULL OR {column} <= 0 THEN NULL \
         WHEN {column} < 10000000000 THEN {column} * 1000 ELSE {column} END)"
    )
}

/// Identity of one message: its stored id and client id (empty when unknown).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct MessageKey {
    pub msg_id: String,
    pub cli_msg_id: String,
}

impl MessageKey {
    pub fn new(msg_id: impl Into<String>, cli_msg_id: impl Into<String>) -> Self {
        Self {
            msg_id: msg_id.into(),
            cli_msg_id: cli_msg_id.into(),
        }
    }
}

/// Messages the GUI holds for a conversation when it queues the delete; storage marks them too.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeldMessages {
    pub keys: Vec<MessageKey>,
    /// Newest time among the held messages (any unit; normalised by storage).
    pub max_ts: i64,
}

impl HeldMessages {
    /// Keys and newest time of `messages`.
    pub fn of(messages: &[crate::chat::ChatMessage]) -> Self {
        Self {
            keys: messages.iter().map(message_key).collect(),
            max_ts: messages.iter().map(|m| m.ts).max().unwrap_or(0),
        }
    }
}

/// Client id of a GUI message, as storage records it.
pub fn message_key(m: &crate::chat::ChatMessage) -> MessageKey {
    MessageKey::new(m.id.clone(), crate::store::message_cli_msg_id(m))
}

/// The marks one delete wrote, returned to the GUI so its filter matches storage exactly.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TombstoneRecord {
    /// Every id the conversation's cut was written for (raw and canonical).
    pub thread_ids: Vec<String>,
    /// Normalised cut in milliseconds; `None` when nothing deleted had a usable time.
    pub cut_ts: Option<i64>,
    /// True when an empty conversation stays hidden (conversation delete, left group).
    pub hide_empty: bool,
    /// Every message key marked deleted.
    pub keys: Vec<MessageKey>,
}

/// One conversation's cut in RAM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cut {
    pub cut_ts: Option<i64>,
    pub hide_empty: bool,
}

impl Cut {
    /// Combine with a later delete of the same conversation: both fields only grow.
    pub fn merge(self, other: Cut) -> Cut {
        Cut {
            cut_ts: match (self.cut_ts, other.cut_ts) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            },
            hide_empty: self.hide_empty || other.hide_empty,
        }
    }
}

/// The delete marks of one account in RAM, mirroring the SQLite triggers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tombstones {
    pub cuts: HashMap<String, Cut>,
    msg_ids: HashSet<String>,
    cli_ids: HashSet<String>,
}

impl Tombstones {
    /// Fold in the marks of one delete.
    pub fn absorb(&mut self, record: &TombstoneRecord) {
        let cut = Cut {
            cut_ts: record.cut_ts,
            hide_empty: record.hide_empty,
        };
        for id in &record.thread_ids {
            let merged = self.cuts.get(id).copied().unwrap_or_default().merge(cut);
            self.cuts.insert(id.clone(), merged);
        }
        for key in &record.keys {
            self.add_key(key);
        }
    }

    /// Mark one message key deleted.
    pub fn add_key(&mut self, key: &MessageKey) {
        if !key.msg_id.is_empty() {
            self.msg_ids.insert(key.msg_id.clone());
        }
        if !key.cli_msg_id.is_empty() {
            self.cli_ids.insert(key.cli_msg_id.clone());
        }
    }

    /// Set a conversation's cut as storage holds it (used when loading).
    pub fn set_cut(&mut self, thread_id: &str, cut: Cut) {
        self.cuts.insert(thread_id.to_string(), cut);
    }

    /// Drop every mark of `thread_ids` and of `keys` (backup restore lifts them).
    pub fn lift(&mut self, thread_ids: &[String], keys: &[MessageKey]) {
        for id in thread_ids {
            self.cuts.remove(id);
        }
        for key in keys {
            self.msg_ids.remove(&key.msg_id);
            if !key.cli_msg_id.is_empty() {
                self.cli_ids.remove(&key.cli_msg_id);
            }
        }
    }

    /// True when nothing is marked.
    pub fn is_empty(&self) -> bool {
        self.cuts.is_empty() && self.msg_ids.is_empty() && self.cli_ids.is_empty()
    }

    /// Whether the message key matches a deleted message (same id rule as the trigger).
    pub fn key_deleted(&self, key: &MessageKey) -> bool {
        let id = key.msg_id.as_str();
        let cli = key.cli_msg_id.as_str();
        let id_hit = !id.is_empty()
            && (self.msg_ids.contains(id)
                || self.cli_ids.contains(id)
                || id
                    .strip_prefix("out_")
                    .is_some_and(|c| !c.is_empty() && self.cli_ids.contains(c)));
        let cli_hit = !cli.is_empty()
            && (self.msg_ids.contains(cli)
                || self.cli_ids.contains(cli)
                || self.msg_ids.contains(&format!("out_{cli}")));
        id_hit || cli_hit
    }

    /// Whether storage would accept this message into `thread_id` (same rule as the trigger).
    pub fn admits(&self, thread_id: &str, key: &MessageKey, ts: i64, is_outgoing: bool) -> bool {
        if self.key_deleted(key) {
            return false;
        }
        if is_outgoing {
            return true;
        }
        match (norm_ts(ts), self.cuts.get(thread_id).and_then(|c| c.cut_ts)) {
            (Some(t), Some(cut)) => t > cut,
            _ => true,
        }
    }

    /// Whether `message` would be accepted into `thread_id`.
    pub fn admits_message(&self, thread_id: &str, message: &crate::chat::ChatMessage) -> bool {
        self.admits(thread_id, &message_key(message), message.ts, message.is_outgoing)
    }

    /// Whether an empty `thread_id` stays hidden.
    pub fn hides_when_empty(&self, thread_id: &str) -> bool {
        self.cuts.get(thread_id).is_some_and(|c| c.hide_empty)
    }

    /// Drop deleted messages from a worker batch, before any merge.
    ///
    /// A thread that lost messages gets its preview rebuilt from its last remaining message
    /// (cleared when none is left). A thread that hides when empty, has no message left and is
    /// not `shown` by the GUI is dropped. Returns how many messages were dropped.
    pub fn filter_batch(
        &self,
        threads: &mut Vec<crate::chat::Thread>,
        shown: impl Fn(&str) -> bool,
    ) -> usize {
        if self.is_empty() {
            return 0;
        }
        let mut dropped = 0;
        threads.retain_mut(|t| {
            let before = t.messages.len();
            let id = t.id.clone();
            t.messages.retain(|m| self.admits_message(&id, m));
            let lost = before - t.messages.len();
            dropped += lost;
            if lost > 0 {
                rebuild_preview(t);
            }
            !(t.messages.is_empty() && self.hides_when_empty(&t.id) && !shown(&t.id))
        });
        dropped
    }
}

/// Rebuild a thread's preview and sidebar presentation from its newest message, or clear them
/// when it has none.
pub fn rebuild_preview(t: &mut crate::chat::Thread) {
    t.presentation.last_message_ts = 0;
    t.presentation.last_message_id.clear();
    t.presentation.last_sender.clear();
    t.presentation.last_sender_id.clear();
    t.presentation.last_outgoing = false;
    t.refresh_sidebar_presentation();
    match t
        .messages
        .iter()
        .max_by_key(|m| crate::clock::normalize_ts_ms(m.ts))
    {
        Some(last) => {
            t.preview = last.text.chars().take(512).collect::<String>().replace('\n', " ");
            t.time = last.time.clone();
        }
        None => {
            t.preview.clear();
            t.time.clear();
        }
    }
}

/// Trigger and table definitions. Run on every open: every statement is `IF NOT EXISTS`, so a
/// changed trigger body needs a new trigger name (`_v<n>`) and a drop of the old one.
pub(crate) fn schema_sql(with_edits: bool, with_bridge: bool) -> String {
    let new_ts = norm_sql("NEW.ts");
    let deleted_new = "(EXISTS (SELECT 1 FROM deleted_messages WHERE msg_id = NEW.msg_id)
          OR EXISTS (SELECT 1 FROM deleted_messages WHERE cli_msg_id = NEW.msg_id AND cli_msg_id <> '')
          OR (substr(NEW.msg_id, 1, 4) = 'out_' AND length(NEW.msg_id) > 4
              AND EXISTS (SELECT 1 FROM deleted_messages WHERE cli_msg_id = substr(NEW.msg_id, 5) AND cli_msg_id <> ''))
          OR (COALESCE(NEW.cli_msg_id, '') <> '' AND (
                 EXISTS (SELECT 1 FROM deleted_messages WHERE msg_id = NEW.cli_msg_id)
              OR EXISTS (SELECT 1 FROM deleted_messages WHERE cli_msg_id = NEW.cli_msg_id AND cli_msg_id <> '')
              OR EXISTS (SELECT 1 FROM deleted_messages WHERE msg_id = 'out_' || NEW.cli_msg_id))))";
    let below_cut = format!(
        "(COALESCE(NEW.is_outgoing, 0) = 0 AND {new_ts} IS NOT NULL
          AND EXISTS (SELECT 1 FROM thread_cuts WHERE thread_id = NEW.thread_id
                      AND cut_ts IS NOT NULL AND {new_ts} <= cut_ts))"
    );
    let mut sql = format!(
        "CREATE TABLE IF NOT EXISTS deleted_messages (
            msg_id TEXT PRIMARY KEY,
            cli_msg_id TEXT NOT NULL DEFAULT '',
            thread_id TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_deleted_messages_cli ON deleted_messages(cli_msg_id) WHERE cli_msg_id <> '';
        CREATE INDEX IF NOT EXISTS idx_deleted_messages_thread ON deleted_messages(thread_id);
        CREATE TABLE IF NOT EXISTS thread_cuts (
            thread_id TEXT PRIMARY KEY,
            canon TEXT NOT NULL DEFAULT '',
            cut_ts INTEGER NULL,
            hide_empty INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_thread_cuts_canon ON thread_cuts(canon);
        CREATE TRIGGER IF NOT EXISTS messages_tombstone_bi_v1 BEFORE INSERT ON messages
        WHEN {deleted_new} OR {below_cut}
        BEGIN SELECT RAISE(IGNORE); END;
        "
    );
    if with_edits {
        sql.push_str(
            "CREATE TRIGGER IF NOT EXISTS message_edits_tombstone_bi_v1 BEFORE INSERT ON message_edits
            WHEN EXISTS (SELECT 1 FROM deleted_messages WHERE msg_id = NEW.msg_id)
              OR EXISTS (SELECT 1 FROM deleted_messages WHERE cli_msg_id = NEW.msg_id AND cli_msg_id <> '')
            BEGIN SELECT RAISE(IGNORE); END;
            ",
        );
    }
    if with_bridge {
        sql.push_str(&format!(
            "CREATE TRIGGER IF NOT EXISTS bridge_files_tombstone_bi_v1 BEFORE INSERT ON bridge_files
            WHEN (substr(NEW.msg_id, 1, 7) = 'tgzalo-' AND (
                    EXISTS (SELECT 1 FROM deleted_messages WHERE msg_id = substr(NEW.msg_id, 8))
                 OR EXISTS (SELECT 1 FROM deleted_messages WHERE cli_msg_id = substr(NEW.msg_id, 8) AND cli_msg_id <> '')))
              OR (substr(NEW.msg_id, 1, 4) <> 'ztg-' AND {closed})
            BEGIN SELECT RAISE(IGNORE); END;
            ",
            closed = closed_pred_sql("NEW.thread_id"),
        ));
    }
    sql
}

/// SQL predicate: the conversation `column` is closed (deleted, hidden while empty, and storage
/// holds no message under any of its ids).
pub fn closed_pred_sql(column: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM thread_cuts c WHERE c.thread_id = {column} AND c.hide_empty = 1
           AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.thread_id IN
               (SELECT a.thread_id FROM thread_cuts a WHERE a.canon = c.canon)))"
    )
}
