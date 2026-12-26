//! Which group a message belongs to, for messages an older build stored under another group.
//!
//! Only the server's own word moves a message: it was sent again with the id of its group. Text,
//! names and times never decide.

use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde_json::{Map, Value};

use crate::chat::{canonical_group_id, ChatMessage, Thread};
use crate::message_model::{MessageKind, WireMessageRef};
use crate::store::{is_canonical_server_msg_id, MessageStore, StoredMessage};
use crate::tombstone::{norm_ts, MessageKey};

/// What the user or the server added to a message, which a message sent again does not carry.
const KEPT_KEYS: [&str; 9] = [
    "is_starred",
    "is_pinned",
    "is_edited",
    "reactions",
    "reaction_summaries",
    "reply_to_id",
    "reply_to_sender",
    "reply_to_text",
    "reply_to_thumb",
];

/// Tables that keep the conversation of a message beside its id.
const FOLLOWING_TABLES: [&str; 4] = ["saved_items", "message_edits", "message_reminders", "drive_items"];

/// A stored message that went to its own group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub msg_id: String,
    pub from: String,
    pub to: String,
}

/// A [`Move`] with what storage holds now, for the loaded conversations.
#[derive(Debug, Clone)]
pub struct Rehomed {
    pub msg_id: String,
    /// The group with only the moved message.
    pub home: Thread,
    /// The group it left, with its newest message.
    pub left: Thread,
}

/// The group the server named for a message, if it named one.
fn stated_group(wire: &WireMessageRef) -> Option<String> {
    let named = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            let raw = match wire.fields.get(*key)? {
                Value::String(id) => id.clone(),
                Value::Number(id) => id.to_string(),
                _ => return None,
            };
            Some(canonical_group_id(&raw)).filter(|id| !id.is_empty())
        })
    };
    named(&["grid", "groupId"]).or_else(|| named(&["idTo", "toid", "toId"]))
}

/// Whether the server itself said that `message` is one of the group `thread_id`.
#[must_use]
pub fn states_group(thread_id: &str, message: &ChatMessage) -> bool {
    stated_group(&message.wire_ref).is_some_and(|group| group == canonical_group_id(thread_id))
}

/// Whether `message`, in a batch for `thread`, proves where the message of its id belongs.
#[must_use]
pub fn is_proof(thread: &Thread, message: &ChatMessage) -> bool {
    thread.is_group && is_canonical_server_msg_id(&message.id) && states_group(&thread.id, message)
}

fn is_recall(message: &ChatMessage) -> bool {
    message.kind == MessageKind::Recall || message.text.trim() == "[Tin nhắn đã thu hồi]"
}

/// What a message sent again tells about the one of its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proof {
    pub ts: i64,
    pub is_outgoing: bool,
    /// A recall has a time of its own.
    pub is_recall: bool,
}

impl Proof {
    #[must_use]
    pub fn of(message: &ChatMessage) -> Self {
        Self { ts: message.ts, is_outgoing: message.is_outgoing, is_recall: is_recall(message) }
    }

    /// Whether a known message with the same id can be the one that was sent again.
    #[must_use]
    pub fn fits(self, ts: i64, is_outgoing: bool) -> bool {
        let same_time = match (norm_ts(ts), norm_ts(self.ts)) {
            (Some(known), Some(sent)) => known == sent,
            _ => true,
        };
        self.is_recall || (same_time && is_outgoing == self.is_outgoing)
    }

    /// Whether `held`, loaded in the group `thread_id` under the id this is about, belongs in the
    /// other group.
    #[must_use]
    pub fn is_misplaced(self, thread_id: &str, held: &ChatMessage) -> bool {
        !held.is_restored() && !states_group(thread_id, held) && self.fits(held.ts, held.is_outgoing)
    }
}

/// `incoming` with what only the stored copy has.
fn with_kept(incoming: &str, stored: &str) -> Option<String> {
    let mut incoming: Map<String, Value> = serde_json::from_str(incoming.trim()).ok()?;
    let stored: Map<String, Value> = serde_json::from_str(stored.trim()).ok()?;
    let is_missing = |value: Option<&Value>| match value {
        None | Some(Value::Null | Value::Bool(false)) => true,
        Some(Value::String(text)) => text.is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        Some(_) => false,
    };
    for key in KEPT_KEYS {
        if is_missing(incoming.get(key)) {
            if let Some(value) = stored.get(key).filter(|value| !is_missing(Some(value))) {
                incoming.insert(key.into(), value.clone());
            }
        }
    }
    serde_json::to_string(&incoming).ok()
}

impl MessageStore {
    /// Move the stored message that `proof` is about to the group of `row`, which is written next.
    /// Everything attached to it follows. Nothing happens when it is there already, was deleted
    /// there, or is not certain to be the same message. A row of a backup was placed by the backup,
    /// not by the bug, and stays too.
    ///
    /// # Errors
    /// Returns an error when SQLite fails; the caller's transaction is rolled back then.
    pub(crate) fn bring_home(&mut self, row: &mut StoredMessage, proof: &ChatMessage) -> Result<()> {
        type Held = (String, i64, bool, String);
        let held: Option<Held> = self
            .conn
            .prepare_cached(
                "SELECT m.thread_id, COALESCE(m.ts, 0), COALESCE(m.is_outgoing, 0), COALESCE(m.raw_json, '')
                 FROM messages m JOIN threads t ON t.thread_id = m.thread_id
                 WHERE m.msg_id = ?1 AND m.thread_id <> ?2 AND t.is_group = 1",
            )?
            .query_row(params![row.msg_id, row.thread_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        let Some((from, ts, is_outgoing, stored)) = held else { return Ok(()) };
        let to = Self::prefixed_numeric_group_id(&row.thread_id).unwrap_or_else(|| row.thread_id.clone());
        let is_from_backup = stored.contains("\"backup_wire\"");
        if canonical_group_id(&from) == canonical_group_id(&to)
            || is_from_backup
            || !Proof::of(proof).fits(ts, is_outgoing)
        {
            return Ok(());
        }
        let key = MessageKey::new(row.msg_id.clone(), crate::store::message_cli_msg_id(proof));
        let marks = self.tombstones()?;
        let known_ts = if norm_ts(ts).is_some() { ts } else { proof.ts };
        if !marks.admits(&to, &key, known_ts, is_outgoing) {
            return Ok(());
        }
        self.conn.execute(
            "UPDATE messages SET thread_id = ?1, startup_snapshot_json = '' WHERE msg_id = ?2",
            params![to, row.msg_id],
        )?;
        for table in FOLLOWING_TABLES {
            if Self::table_exists(&self.conn, table)? {
                let sql = format!("UPDATE {table} SET thread_id = ?1 WHERE msg_id = ?2");
                self.conn.execute(&sql, params![to, row.msg_id])?;
            }
        }
        self.conn.execute(
            "UPDATE threads SET last_ts = COALESCE((SELECT MAX(ts) FROM messages WHERE thread_id = ?1), 0)
             WHERE thread_id = ?1 AND last_ts <= ?2",
            params![from, ts],
        )?;
        if let Some(kept) = with_kept(&row.raw_json, &stored) {
            row.raw_json = kept;
        }
        crate::logger::log_sync("store: a message went to the group the server named for it");
        self.moves.push(Move { msg_id: row.msg_id.clone(), from, to });
        Ok(())
    }

    /// The messages that went to their own group since the last call, as stored now.
    pub fn take_rehomed(&mut self) -> Vec<Rehomed> {
        let moves = std::mem::take(&mut self.moves);
        let read = |step: &Move| -> Result<Rehomed> {
            let group = |id: &str| Thread { id: id.to_owned(), is_group: true, ..Thread::default() };
            let (mut home, mut left) = (group(&step.to), group(&step.from));
            self.hydrate_message(&mut home, &step.msg_id)?;
            self.hydrate_single_thread(&mut left, 1)?;
            crate::tombstone::rebuild_preview(&mut left);
            Ok(Rehomed { msg_id: step.msg_id.clone(), home, left })
        };
        let read_or_logged = |step: &Move| {
            read(step).map_err(|error| crate::logger::log_error("store::rehomed", &error.to_string())).ok()
        };
        moves.iter().filter_map(read_or_logged).collect()
    }
}
