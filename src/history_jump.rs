//! Jump to a message that is stored on this device but not in RAM (wave 4c.2).
//!
//! The GUI holds one contiguous run of a conversation, from the newest message down. To show
//! an older message, a background thread finds it in SQLite by `msg_id` / `cli_msg_id` and
//! reads every stored row from [`JUMP_CONTEXT_ROWS`] below it up to the oldest row the GUI
//! holds, in one read transaction, with the keyset pages of wave 4c.1. The GUI merges that
//! block, so the run stays contiguous. A target more than [`JUMP_MAX_ROWS`] rows away is
//! reported instead of loaded (decision D4).
//!
//! Loaded rows are history: the GUI merges them like a local history page, never persists
//! them again and never runs thread scripts on them.

use rusqlite::params;

use crate::chat::Thread;
use crate::store::{HistoryCursor, MessageStore};

/// Stored rows read below the target, so it does not sit at the very top of the view.
pub const JUMP_CONTEXT_ROWS: usize = 50;
/// Most rows one jump may load (decision D4).
pub const JUMP_MAX_ROWS: usize = 3000;
/// GUI messages offered as the upper end of the block, oldest first.
pub const JUMP_ANCHORS: usize = 8;

/// Rows of `thread_id` whose `msg_id` or `cli_msg_id` names the reference `?2`. A local echo
/// stored as `out_<client id>` counts too. Each arm carries `thread_id` so SQLite answers it
/// from an index.
pub const FIND_TARGET_SQL: &str = "SELECT msg_id, COALESCE(cli_msg_id, ''), COALESCE(ts, 0), rowid
     FROM messages
     WHERE (thread_id = ?1 AND msg_id = ?2)
        OR (thread_id = ?1 AND msg_id = ('out_' || ?2))
        OR (thread_id = ?1 AND cli_msg_id = ?2 AND cli_msg_id <> '')
     LIMIT 16";

/// Dated rows of `?1` strictly between the cursors `(?2, ?3)` and `(?4, ?5)`.
pub const COUNT_BETWEEN_SQL: &str = "SELECT COUNT(*) FROM messages
     WHERE thread_id = ?1 AND ts > 0 AND (ts, rowid) > (?2, ?3) AND (ts, rowid) < (?4, ?5)";

/// One stored row that matches a jump reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetRow {
    pub msg_id: String,
    pub cli_msg_id: String,
    /// Raw stored `ts` (`<= 0` for old rows without a time) and `rowid`.
    pub cursor: HistoryCursor,
}

/// What the stored rows say about a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetLookup {
    /// No stored row of the conversation matches.
    Missing,
    /// Rows of more than one message match; the jump stops (decision D7).
    Ambiguous,
    /// Exactly one message; `cursor` is its oldest stored row.
    Found(TargetRow),
}

/// Group matching rows into messages and decide.
///
/// Rows read twice count once (same `rowid`). A local echo `out_<id>` and the server row whose
/// `cli_msg_id` is `<id>` are one message sent from this device, stored before and after the
/// server confirmed it; hydration merges them too. Any other two rows are two messages.
pub fn collapse_candidates(mut rows: Vec<TargetRow>) -> TargetLookup {
    rows.sort_by_key(|r| r.cursor);
    rows.dedup_by_key(|r| r.cursor.rowid);
    let echo_of = |echo: &TargetRow, server: &TargetRow| {
        !server.cli_msg_id.is_empty()
            && echo.msg_id.strip_prefix("out_") == Some(server.cli_msg_id.as_str())
    };
    let mut groups: Vec<Vec<TargetRow>> = Vec::new();
    for row in rows {
        match groups
            .iter_mut()
            .find(|g| g.iter().any(|m| echo_of(m, &row) || echo_of(&row, m)))
        {
            Some(group) => group.push(row),
            None => groups.push(vec![row]),
        }
    }
    match groups.len() {
        0 => TargetLookup::Missing,
        1 => groups
            .pop()
            .and_then(|g| g.into_iter().min_by_key(|r| r.cursor))
            .map_or(TargetLookup::Missing, TargetLookup::Found),
        _ => TargetLookup::Ambiguous,
    }
}

/// Find the stored message a reference names, within one conversation.
///
/// # Errors
/// Returns an error if the SQLite query fails.
pub fn find_target(store: &MessageStore, thread_id: &str, reference: &str) -> anyhow::Result<TargetLookup> {
    if !crate::message_navigation::valid_reference(reference) {
        return Ok(TargetLookup::Missing);
    }
    let mut stmt = store.conn.prepare_cached(FIND_TARGET_SQL)?;
    let rows = stmt
        .query_map(params![thread_id, reference], |r| {
            Ok(TargetRow {
                msg_id: r.get(0)?,
                cli_msg_id: r.get(1)?,
                cursor: HistoryCursor {
                    ts: r.get(2)?,
                    rowid: r.get(3)?,
                },
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(collapse_candidates(rows))
}

/// Dated rows strictly between `low` and `high` (`None`: no upper bound).
///
/// # Errors
/// Returns an error if the SQLite query fails.
pub fn count_between(
    store: &MessageStore,
    thread_id: &str,
    low: HistoryCursor,
    high: Option<HistoryCursor>,
) -> anyhow::Result<usize> {
    let high = high.unwrap_or(HistoryCursor {
        ts: i64::MAX,
        rowid: i64::MAX,
    });
    let count: i64 = store.conn.prepare_cached(COUNT_BETWEEN_SQL)?.query_row(
        params![thread_id, low.ts, low.rowid, high.ts, high.rowid],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// How to read the block for a found target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockPlan {
    /// The target lies more than [`JUMP_MAX_ROWS`] rows below the GUI's rows.
    TooFar { target_ts: i64 },
    /// Read the newest `limit` dated rows below `before` (`None`: from the newest row).
    Load {
        before: Option<HistoryCursor>,
        limit: usize,
    },
}

/// Size the block: every row between the GUI's oldest stored row (`upper`) and the target,
/// the target, and up to [`JUMP_CONTEXT_ROWS`] below it, never more than [`JUMP_MAX_ROWS`].
/// `rows_between` counts dated rows strictly between the target and `upper`.
///
/// A target without a time cannot be placed against a cursor; stored history returns such
/// rows with its newest page, so that page is read.
pub fn plan_block(target: HistoryCursor, upper: Option<HistoryCursor>, rows_between: usize) -> BlockPlan {
    if target.ts <= 0 {
        return BlockPlan::Load {
            before: None,
            limit: 1,
        };
    }
    let needed = rows_between.saturating_add(1);
    if needed > JUMP_MAX_ROWS {
        return BlockPlan::TooFar { target_ts: target.ts };
    }
    BlockPlan::Load {
        before: upper,
        limit: needed.saturating_add(JUMP_CONTEXT_ROWS).min(JUMP_MAX_ROWS),
    }
}

/// Result of a jump load, sent back to the GUI.
#[derive(Debug, Clone)]
pub enum JumpOutcome {
    /// The block, hydrated like a history page; `rows` dated rows were read.
    Loaded { thread: Box<Thread>, rows: usize },
    Missing,
    Ambiguous,
    TooFar { target_ts: i64 },
    /// SQLite could not be read.
    Failed,
}

/// The upper end of the block: the newest of the GUI's oldest messages that is stored with a
/// time and lies above the target. `None` reads from the newest stored row.
///
/// # Errors
/// Returns an error if a SQLite query fails.
pub fn resolve_upper(
    store: &MessageStore,
    thread_id: &str,
    anchors: &[String],
    target: HistoryCursor,
) -> anyhow::Result<Option<HistoryCursor>> {
    for anchor in anchors {
        if let Some(c) = store.history_cursor_at(thread_id, anchor)? {
            if c > target {
                return Ok(Some(c));
            }
        }
    }
    Ok(None)
}

/// Find `reference` in `thread_id` and hydrate the block that joins it to the GUI's rows.
///
/// `anchors` are storage ids of the GUI's oldest dated messages, oldest first (at most
/// [`JUMP_ANCHORS`] are useful). Everything is read in one transaction, so the count and the
/// block agree even while the app writes new messages.
pub fn load_around(store: &MessageStore, thread_id: &str, reference: &str, anchors: &[String]) -> JumpOutcome {
    let run = || -> anyhow::Result<JumpOutcome> {
        let tx = store
            .conn
            .is_autocommit()
            .then(|| store.conn.unchecked_transaction())
            .transpose()?;
        let target = match find_target(store, thread_id, reference)? {
            TargetLookup::Missing => return Ok(JumpOutcome::Missing),
            TargetLookup::Ambiguous => return Ok(JumpOutcome::Ambiguous),
            TargetLookup::Found(row) => row.cursor,
        };
        let plan = if target.ts > 0 {
            let upper = resolve_upper(store, thread_id, anchors, target)?;
            let between = count_between(store, thread_id, target, upper)?;
            plan_block(target, upper, between)
        } else {
            plan_block(target, None, 0)
        };
        let (before, limit) = match plan {
            BlockPlan::TooFar { target_ts } => return Ok(JumpOutcome::TooFar { target_ts }),
            BlockPlan::Load { before, limit } => (before, limit),
        };
        let mut thread = Thread {
            id: thread_id.to_string(),
            ..Default::default()
        };
        let page = store.hydrate_history_page(&mut thread, before.as_ref(), limit)?;
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(JumpOutcome::Loaded {
            thread: Box::new(thread),
            rows: page.dated_rows,
        })
    };
    run().unwrap_or_else(|e| {
        crate::logger::log_error("history_jump", &format!("load_around failed: {e}"));
        JumpOutcome::Failed
    })
}

/// Read the one stored message of `thread_id` that `reference` names, as a history page shows it.
///
/// # Errors
/// Returns an error if a SQLite query fails.
pub fn stored_message(
    store: &MessageStore,
    thread_id: &str,
    reference: &str,
) -> anyhow::Result<Option<crate::chat::ChatMessage>> {
    let TargetLookup::Found(row) = find_target(store, thread_id, reference)? else { return Ok(None) };
    let above = HistoryCursor { ts: row.cursor.ts, rowid: row.cursor.rowid.saturating_add(1) };
    let mut thread = Thread { id: thread_id.to_string(), ..Default::default() };
    store.hydrate_history_page(&mut thread, (row.cursor.ts > 0).then_some(&above), 1)?;
    let named = |message: &crate::chat::ChatMessage| {
        message.storage_message_id() == row.msg_id
            || crate::message_navigation::message_matches_reference(message, reference)
    };
    Ok(thread.messages.into_iter().find(named))
}

/// Storage ids of the oldest dated messages, oldest first, to offer as [`load_around`] anchors.
pub fn anchor_ids(messages: &[crate::chat::ChatMessage]) -> Vec<String> {
    let mut dated: Vec<&crate::chat::ChatMessage> = messages.iter().filter(|m| m.ts > 0).collect();
    dated.sort_by_key(|m| m.ts);
    dated
        .into_iter()
        .map(|m| m.storage_message_id().to_string())
        .filter(|id| !id.is_empty())
        .take(JUMP_ANCHORS)
        .collect()
}

/// Request token for one jump: account, conversation, account epoch, coverage generation and
/// a sequence number. A reply is applied only while all of them still hold, so a late reply
/// after an account switch, a thread switch, a newer jump or a cleared history is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpRequest {
    pub account: String,
    pub thread_id: String,
    pub epoch: u64,
    pub coverage: u64,
    pub sequence: u64,
    pub reference: String,
}

impl JumpRequest {
    /// Whether a reply to `self` may still be applied.
    pub fn is_current(&self, pending: Option<&Self>, account: &str, thread_id: &str, epoch: u64, coverage: u64) -> bool {
        pending == Some(self)
            && self.account == account
            && self.thread_id == thread_id
            && self.epoch == epoch
            && self.coverage == coverage
    }
}

/// Where the user was reading before a jump: the message they jumped from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnPoint {
    pub thread_id: String,
    pub reference: String,
}

/// A jump whose reply arrived while still current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedJump {
    pub request: JumpRequest,
    /// The message the user jumped from, for the way back.
    pub from: Option<String>,
}

/// GUI-side state of jumps: the one in flight and the way back.
#[derive(Debug, Default)]
pub struct JumpState {
    pending: Option<(JumpRequest, Option<String>)>,
    next_sequence: u64,
    return_point: Option<ReturnPoint>,
}

impl JumpState {
    /// Start a jump from the message `from` (if any); a reply to an earlier jump is dropped
    /// from now on.
    pub fn begin(&mut self, account: &str, thread_id: &str, epoch: u64, coverage: u64, reference: &str, from: Option<String>) -> JumpRequest {
        self.next_sequence = self.next_sequence.wrapping_add(1);
        let request = JumpRequest {
            account: account.to_string(),
            thread_id: thread_id.to_string(),
            epoch,
            coverage,
            sequence: self.next_sequence,
            reference: reference.to_string(),
        };
        self.pending = Some((request.clone(), from));
        request
    }

    pub fn pending(&self) -> Option<&JumpRequest> {
        self.pending.as_ref().map(|(request, _)| request)
    }

    /// Whether a message of `thread_id` is being looked up.
    pub fn looks_in(&self, thread_id: &str) -> bool {
        self.pending().is_some_and(|request| request.thread_id == thread_id)
    }

    /// The request of the last [`Self::begin`] could not be handed on: no reply will come.
    pub fn not_sent(&mut self) {
        self.pending = None;
    }

    /// Accept a reply: `Some` if it answers the pending jump and account, conversation, epoch
    /// and coverage still match. The pending jump ends when its own reply arrives, current or
    /// not.
    pub fn finish(&mut self, reply: &JumpRequest, account: &str, thread_id: &str, epoch: u64, coverage: u64) -> Option<FinishedJump> {
        if self.pending() != Some(reply) {
            return None;
        }
        let (request, from) = self.pending.take()?;
        request
            .is_current(Some(reply), account, thread_id, epoch, coverage)
            .then_some(FinishedJump { request, from })
    }

    /// Forget any jump in flight and the way back (account switch, logout).
    pub fn cancel(&mut self) {
        self.pending = None;
        self.return_point = None;
    }

    /// Remember the message the user jumps from.
    pub fn set_return_point(&mut self, thread_id: &str, reference: &str) {
        self.return_point = crate::message_navigation::valid_reference(reference).then(|| ReturnPoint {
            thread_id: thread_id.to_string(),
            reference: reference.to_string(),
        });
    }

    /// The way back for `thread_id`, if one is set.
    pub fn return_point(&self, thread_id: &str) -> Option<&ReturnPoint> {
        self.return_point.as_ref().filter(|p| p.thread_id == thread_id)
    }

    /// Use up the way back.
    pub fn take_return_point(&mut self) -> Option<ReturnPoint> {
        self.return_point.take()
    }
}

/// When a jump's highlight ends.
pub fn highlight_deadline(secs: u64) -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(secs)
}

/// Seconds until `deadline`, zero once it passed.
pub fn seconds_left(deadline: std::time::Instant) -> f32 {
    deadline.saturating_duration_since(std::time::Instant::now()).as_secs_f32()
}

/// Toast for a target too far to load: "dd/mm/yyyy" of the target's stored time.
pub fn too_far_message(target_ts: i64) -> String {
    match crate::clock::local_datetime(target_ts) {
        Some(date) => format!(
            "Tin nhắn gốc gửi ngày {}, quá xa để mở trong khung chat.",
            date.format("%d/%m/%Y")
        ),
        None => "Tin nhắn gốc quá xa để mở trong khung chat.".to_string(),
    }
}

/// Shown over the messages while the store is searched, once that took [`LOOKING_AFTER_SECS`].
pub const LOOKING: &str = "Đang tìm tin nhắn gốc trên máy…";
/// A faster answer shows nothing, so that no note flashes.
pub const LOOKING_AFTER_SECS: f32 = 0.3;
/// Toast when no stored row matches. It does not claim the sender recalled the message.
pub const MISSING_MESSAGE: &str = "Chưa có tin nhắn gốc trên thiết bị này";
/// Toast when the database could not be read.
pub const FAILED_MESSAGE: &str = "Không đọc được tin nhắn đã lưu trên máy. Hãy thử lại.";
/// Toast when several stored messages share the reference (decision D7).
pub const AMBIGUOUS_MESSAGE: &str =
    "Có nhiều tin nhắn trùng mã với tin gốc nên không xác định được tin nào là tin gốc.";
