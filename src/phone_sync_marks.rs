//! Per-conversation "phone sync is complete up to here" marks.
//!
//! A phone sync (Sync V2) asks the phone for messages newer than some time. Using the newest
//! stored message for that skips history: on start the app receives a few new messages first,
//! which moves the newest time past everything missed while it was closed. The mark only moves
//! when a phone sync delivers a conversation completely, so the next one asks from there.
//!
//! No mark means no phone sync ever covered the conversation, so its whole history is asked for.
//! Conversations stored before this table existed are seeded with their newest time then.

use std::collections::HashMap;

use crate::chat::{Sync2QuerySpec, SYNC2_MAX_TS_RANGE_END};

/// Creates the table and seeds it. Run once, in one transaction, only when the table is absent.
pub(crate) const CREATE_AND_SEED_SQL: &str = "
    CREATE TABLE phone_sync_marks (
        thread_id TEXT PRIMARY KEY,
        synced_to_ts INTEGER NOT NULL
    ) WITHOUT ROWID;
    INSERT INTO phone_sync_marks (thread_id, synced_to_ts)
        SELECT thread_id, MAX(ts) FROM messages WHERE ts > 0 GROUP BY thread_id;";

/// First timestamp to ask the phone for; `0` asks for the whole conversation.
///
/// The mark is capped at the newest stored message, so a conversation that lost its newest rows
/// is asked from what is still stored.
pub fn sync_from_ts(newest_stored: Option<i64>, mark: Option<i64>) -> i64 {
    match (newest_stored.filter(|&t| t > 0), mark.filter(|&t| t > 0)) {
        (Some(newest), Some(mark)) => newest.min(mark).saturating_add(1),
        _ => 0,
    }
}

/// Whether the phone holds nothing at or after `from`, so the conversation needs no query.
pub fn nothing_newer_on_phone(from: i64, remote_last_ts: i64) -> bool {
    from > 0 && remote_last_ts > 0 && from > remote_last_ts
}

/// Mark to store once a conversation is delivered: `(thread_id, synced_to_ts)`.
///
/// The phone's own newest time is exact. Without it (`SYNC2_MAX_TS_RANGE_END`), the newest
/// message stored before the sync is used; `None` lets storage use what the sync imported.
pub fn completed_mark(thread_id: &str, newest_stored: Option<i64>, remote_last_ts: i64) -> (String, Option<i64>) {
    let to = if remote_last_ts > 0 && remote_last_ts < SYNC2_MAX_TS_RANGE_END {
        Some(remote_last_ts)
    } else {
        newest_stored.filter(|&t| t > 0)
    };
    (thread_id.to_string(), to)
}

/// Marks of the conversations a completed query `chunk` covered. `marks` is keyed by partition.
pub fn marks_for_chunk(
    chunk: &[Sync2QuerySpec],
    marks: &HashMap<String, (String, Option<i64>)>,
) -> Vec<(String, Option<i64>)> {
    chunk.iter().filter_map(|q| marks.get(&q.partition).cloned()).collect()
}
