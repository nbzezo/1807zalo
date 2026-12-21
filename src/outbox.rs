//! Durable record of text sends (E5, A3).
//!
//! A row is written before a send waits in its lane and stays until the send's fate is handled:
//! it is deleted once the server accepted the message, or once the GUI acknowledged a failure
//! (its text is back with the user). A failure the GUI could not take (another account was
//! active, the composer was busy) therefore stays on disk and is offered again later.
//!
//! A `pending` row that is not running in this process means the app stopped mid-send: if the
//! message reached the server it is already in `messages` with the same client id, thread and
//! direction, and the row is dropped; otherwise its fate is unknown and it is reported, never
//! sent again by itself (a second copy could reach the recipient).

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, OnceLock};

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Current version of the outbox tables.
pub const OUTBOX_SCHEMA_VERSION: i64 = 2;

/// Where a recorded send stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    /// Recorded; the request may be waiting, running or interrupted.
    Pending,
    /// Certainly not delivered; reported to the GUI, kept until acknowledged.
    Failed,
    /// Maybe delivered; reported to the GUI, kept until acknowledged.
    Unknown,
}

impl RowState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }

    fn parse(raw: &str) -> Self {
        match raw {
            "failed" => Self::Failed,
            "unknown" => Self::Unknown,
            _ => Self::Pending,
        }
    }
}

/// Create or upgrade the outbox tables in their own transaction. When they are already current
/// this only reads, so it never needs the writer lock. The account database reaches this schema
/// through the `user_version` ladder ([`crate::store_migration`]); a change of
/// [`OUTBOX_SCHEMA_VERSION`] needs a ladder step too, or current databases never see it.
pub fn ensure_schema(conn: &Connection) -> Result<()> {
    if outbox_version(conn)? == OUTBOX_SCHEMA_VERSION {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    apply_schema(&tx)?;
    tx.commit()?;
    Ok(())
}

fn outbox_version(conn: &Connection) -> Result<i64> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'outbox_meta')",
        [],
        |r| r.get(0),
    )?;
    let version: i64 = if has_meta {
        conn.query_row("SELECT version FROM outbox_meta WHERE key = 'schema'", [], |r| r.get(0))
            .optional()?
            .unwrap_or(0)
    } else {
        0
    };
    if version > OUTBOX_SCHEMA_VERSION {
        anyhow::bail!("Phiên bản hộp thư đi mới hơn ứng dụng");
    }
    Ok(version)
}

/// [`ensure_schema`] for a caller that already holds a write transaction (the ladder).
///
/// # Errors
/// Refuses a newer outbox; otherwise returns the SQLite error.
pub fn apply_schema(conn: &Connection) -> Result<()> {
    if outbox_version(conn)? == OUTBOX_SCHEMA_VERSION {
        return Ok(());
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS outbox_meta (
            key TEXT PRIMARY KEY,
            version INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS outbox (
            client_id TEXT PRIMARY KEY,
            thread_id TEXT NOT NULL,
            is_group INTEGER NOT NULL,
            text TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );",
    )?;
    let has_state: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('outbox') WHERE name = 'state')",
        [],
        |r| r.get(0),
    )?;
    if !has_state {
        conn.execute_batch("ALTER TABLE outbox ADD COLUMN state TEXT NOT NULL DEFAULT 'pending';")?;
    }
    conn.execute(
        "INSERT INTO outbox_meta(key, version) VALUES('schema', ?1)
         ON CONFLICT(key) DO UPDATE SET version = excluded.version",
        params![OUTBOX_SCHEMA_VERSION],
    )?;
    Ok(())
}

/// Write the row of a send about to wait in its lane (state `pending`).
pub fn record_pending(
    conn: &Connection,
    client_id: &str,
    thread_id: &str,
    is_group: bool,
    text: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO outbox(client_id, thread_id, is_group, text, created_at, state)
         VALUES(?1, ?2, ?3, ?4, ?5, 'pending')",
        params![client_id, thread_id, is_group, text, now],
    )?;
    Ok(())
}

/// Keep a send that was refused before it was queued (its account was not active): the row is
/// `failed` from the start and is offered to the GUI until acknowledged.
pub fn record_failed(
    conn: &Connection,
    client_id: &str,
    thread_id: &str,
    is_group: bool,
    text: &str,
    now: i64,
) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO outbox(client_id, thread_id, is_group, text, created_at, state)
         VALUES(?1, ?2, ?3, ?4, ?5, 'failed')",
        params![client_id, thread_id, is_group, text, now],
    )?;
    Ok(())
}

/// The server accepted the send: forget it.
pub fn settle(conn: &Connection, client_id: &str) -> Result<()> {
    conn.execute("DELETE FROM outbox WHERE client_id = ?1", params![client_id])?;
    Ok(())
}

/// Note that the send failed as `state` and the failure went to the GUI; the row stays until
/// the GUI acknowledges it.
pub fn mark_reported(conn: &Connection, client_id: &str, state: RowState) -> Result<()> {
    conn.execute(
        "UPDATE outbox SET state = ?2 WHERE client_id = ?1",
        params![client_id, state.as_str()],
    )?;
    Ok(())
}

type LiveKey = (String, String);

fn live_set() -> MutexGuard<'static, HashSet<LiveKey>> {
    static LIVE: OnceLock<Mutex<HashSet<LiveKey>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// True while the send `client_id` of account `uin` is queued or running in this process.
pub fn is_live(uin: &str, client_id: &str) -> bool {
    live_set().contains(&(uin.to_owned(), client_id.to_owned()))
}

/// A recorded send that is queued or running in this process. Dropping it (the job ended,
/// was cancelled or panicked) only forgets that it runs: the row is never deleted here, so an
/// interrupted send stays `pending` and is reported by the next [`reconcile`].
pub struct LiveSend {
    uin: String,
    client_id: String,
}

impl LiveSend {
    /// The client id of this send.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// The server accepted the send: delete its row.
    pub fn settle(self, conn: &Connection) -> Result<()> {
        settle(conn, &self.client_id)
    }

    /// The send failed as `state`; keep the row until the GUI acknowledges it.
    pub fn report(self, conn: &Connection, state: RowState) -> Result<()> {
        mark_reported(conn, &self.client_id, state)
    }
}

impl Drop for LiveSend {
    fn drop(&mut self) {
        live_set().remove(&(self.uin.clone(), self.client_id.clone()));
    }
}

/// Mark the send live, then write its `pending` row. A send is live before its row exists,
/// so a concurrent [`reconcile`] can never see the row of a running send as interrupted.
pub fn begin(
    conn: &Connection,
    uin: &str,
    client_id: &str,
    thread_id: &str,
    is_group: bool,
    text: &str,
    now: i64,
) -> Result<LiveSend> {
    live_set().insert((uin.to_owned(), client_id.to_owned()));
    let live = LiveSend { uin: uin.to_owned(), client_id: client_id.to_owned() };
    record_pending(conn, client_id, thread_id, is_group, text, now)?;
    Ok(live)
}

/// A send whose failure the GUI has not acknowledged yet.
#[derive(Clone, PartialEq, Eq)]
pub struct Unresolved {
    pub client_id: String,
    pub thread_id: String,
    pub is_group: bool,
    pub text: String,
    /// `Failed` or `Unknown`.
    pub state: RowState,
    /// True when this reconcile found the send interrupted (the app stopped mid-send).
    pub interrupted: bool,
}

impl std::fmt::Debug for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unresolved")
            .field("client_id", &self.client_id)
            .field("thread_id", &self.thread_id)
            .field("is_group", &self.is_group)
            .field("text", &format_args!("<{} chars>", self.text.chars().count()))
            .field("state", &self.state)
            .field("interrupted", &self.interrupted)
            .finish()
    }
}

fn stored_outgoing(conn: &Connection, client_id: &str, thread_id: &str, is_group: bool) -> Result<bool> {
    if client_id.trim().is_empty() {
        return Ok(false);
    }
    let canonical = crate::chat::canonical_thread_id(thread_id, is_group);
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages
             WHERE thread_id IN (?1, ?2) AND cli_msg_id = ?3 AND cli_msg_id <> '' AND is_outgoing = 1)",
        params![thread_id, canonical, client_id],
        |r| r.get(0),
    )?)
}

/// Settle the rows of account `uin` that no running send owns, in one transaction: a row whose
/// message is stored (same client id, same thread, outgoing) was sent and is deleted; an
/// interrupted `pending` row becomes `Unknown`. Every row still awaiting acknowledgement is
/// returned, so a report the GUI dropped is offered again. Nothing is resent.
///
/// Runs under the live-send lock, so it is serialized with every other reconcile and with
/// [`begin`], and never judges a send that is still queued or running.
pub fn reconcile(conn: &Connection, uin: &str) -> Result<Vec<Unresolved>> {
    let live = live_set();
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM outbox WHERE state = 'acked' AND created_at < CAST(strftime('%s', 'now') AS INTEGER) - 86400",
        [],
    )?;
    let has_messages: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('messages') WHERE name = 'cli_msg_id')",
        [],
        |r| r.get(0),
    )?;
    let rows: Vec<Unresolved> = {
        let mut stmt = tx.prepare(
            "SELECT client_id, thread_id, is_group, text, state FROM outbox WHERE state <> 'acked'
             ORDER BY created_at, rowid",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok(Unresolved {
                client_id: r.get(0)?,
                thread_id: r.get(1)?,
                is_group: r.get(2)?,
                text: r.get(3)?,
                state: RowState::parse(&r.get::<_, String>(4)?),
                interrupted: false,
            })
        })?;
        mapped.collect::<std::result::Result<_, _>>()?
    };
    let mut unresolved = Vec::new();
    for mut row in rows {
        if live.contains(&(uin.to_owned(), row.client_id.clone())) {
            continue;
        }
        if has_messages && stored_outgoing(&tx, &row.client_id, &row.thread_id, row.is_group)? {
            tx.execute("DELETE FROM outbox WHERE client_id = ?1", params![row.client_id])?;
            continue;
        }
        if row.state == RowState::Pending {
            tx.execute(
                "UPDATE outbox SET state = 'unknown' WHERE client_id = ?1",
                params![row.client_id],
            )?;
            row.state = RowState::Unknown;
            row.interrupted = true;
        }
        unresolved.push(row);
    }
    tx.commit()?;
    Ok(unresolved)
}

/// What [`recover_to_draft`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// The text is now the thread's saved draft and the outbox row is gone.
    Restored,
    /// The thread already has a saved draft (text or a reply reference): nothing changed, the
    /// row stays.
    Occupied,
    /// The send is queued or running again: nothing changed.
    Live,
    /// The row was acknowledged meanwhile (for instance the user discarded the text): nothing
    /// is restored. A send that never had a row (one not tracked by the outbox) is restored.
    Missing,
}

/// Give the text of unresolved send `client_id` back as the saved draft of `thread_id`, in one
/// transaction with the deletion of its outbox row, so the row goes only once the text is on
/// disk. A row acknowledged meanwhile restores nothing (a report read before the
/// acknowledgement); a failure of a send the outbox never tracked has no row and is restored.
/// A thread whose saved draft has text or a reply reference is left alone, and so is the row.
/// The `drafts` table must exist (see `MessageStore::recover_outbox_draft`).
pub fn recover_to_draft(
    conn: &Connection,
    uin: &str,
    client_id: &str,
    thread_id: &str,
    text: &str,
    now: i64,
) -> Result<Recovery> {
    let live = live_set();
    if live.contains(&(uin.to_owned(), client_id.to_owned())) {
        return Ok(Recovery::Live);
    }
    let tx = conn.unchecked_transaction()?;
    let acked: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM outbox WHERE client_id = ?1 AND state = 'acked')",
        params![client_id],
        |r| r.get(0),
    )?;
    if acked {
        return Ok(Recovery::Missing);
    }
    let existing: Option<(String, String)> = tx
        .query_row(
            "SELECT text, reply_ref FROM drafts WHERE thread_id = ?1",
            params![thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if existing.is_some_and(|(t, r)| !t.trim().is_empty() || !r.trim().is_empty()) {
        return Ok(Recovery::Occupied);
    }
    tx.execute(
        "INSERT INTO drafts (thread_id, text, reply_ref, updated_at) VALUES (?1, ?2, '', ?3)
         ON CONFLICT(thread_id) DO UPDATE SET text = excluded.text, reply_ref = '',
             updated_at = excluded.updated_at",
        params![thread_id, text, now],
    )?;
    tx.execute("DELETE FROM outbox WHERE client_id = ?1", params![client_id])?;
    tx.commit()?;
    Ok(Recovery::Restored)
}

/// The GUI's bookkeeping of draft recoveries: which are waiting for the store writer (and for
/// which thread) and which finished in this run. A reply ends the wait whatever it says, even
/// when it arrives for an account that is no longer shown, so a later report can try again.
#[derive(Debug, Default)]
pub struct RecoveryBook {
    pending: std::collections::HashMap<String, String>,
    restored: HashSet<String>,
}

impl RecoveryBook {
    /// Start recovering `client_id` into `thread_id`; false when it is already waiting or was
    /// restored in this run.
    pub fn try_start(&mut self, client_id: &str, thread_id: &str) -> bool {
        if self.pending.contains_key(client_id) || self.restored.contains(client_id) {
            return false;
        }
        self.pending.insert(client_id.to_owned(), thread_id.to_owned());
        true
    }

    /// The store writer answered for `client_id`.
    pub fn finish(&mut self, client_id: &str, restored: bool) {
        self.pending.remove(client_id);
        if restored {
            self.restored.insert(client_id.to_owned());
        }
    }

    /// True while a recovery into `thread_id` waits for the store writer.
    pub fn pending_for(&self, thread_id: &str) -> bool {
        self.pending.values().any(|t| t == thread_id)
    }

    /// True once `client_id` was restored in this run.
    pub fn was_restored(&self, client_id: &str) -> bool {
        self.restored.contains(client_id)
    }
}

/// The GUI took the failure of `client_id` (the message is confirmed, or the user retried or
/// discarded its failed echo): its text is erased and the row stays a day as an `acked` marker,
/// so a report read before this point can no longer restore the text (see
/// [`recover_to_draft`]); [`reconcile`] skips markers and removes old ones. Nothing happens
/// while that send is queued or running in this process. Returns whether a row was marked.
pub fn acknowledge(conn: &Connection, uin: &str, client_id: &str) -> Result<bool> {
    let live = live_set();
    if live.contains(&(uin.to_owned(), client_id.to_owned())) {
        return Ok(false);
    }
    let n = conn.execute(
        "UPDATE outbox SET state = 'acked', text = '', created_at = CAST(strftime('%s', 'now') AS INTEGER)
         WHERE client_id = ?1 AND state <> 'acked'",
        params![client_id],
    )?;
    Ok(n > 0)
}
