//! Scheduled message delivery (`Hẹn giờ gửi tin nhắn` & `Nhắc hẹn`, #38, #24).
//!
//! Persists scheduled messages in SQLite (`zalo_history.db`, table `scheduled_messages`)
//! so pending deliveries survive application restarts. The background worker polls
//! [`claim_due_scheduled_messages`] and dispatches due items through `chat::send_message`.

use anyhow::Result;
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::outgoing_mentions::OutgoingMention;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePreset {
    In15Minutes,
    In1Hour,
    Today18h,
    Tomorrow08h,
}

impl SchedulePreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::In15Minutes => "Sau 15 phút",
            Self::In1Hour => "Sau 1 giờ",
            Self::Today18h => "Chiều tối nay (18:00)",
            Self::Tomorrow08h => "Sáng mai (08:00)",
        }
    }

    pub fn resolve_unix_ts(self, now_ts: i64) -> i64 {
        compute_preset_timestamp(now_ts, self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduledMessage {
    pub id: i64,
    pub thread_id: String,
    pub thread_name: String,
    pub is_group: bool,
    pub text: String,
    /// Target delivery time in Unix epoch seconds.
    pub deliver_at: i64,
    /// Creation time in Unix epoch seconds.
    pub created_at: i64,
    /// `'pending'`, `'sending'`, `'sent'`, `'cancelled'`, `'failed'`.
    pub status: String,
    pub error_msg: String,
    /// Members tagged in `text`, notified when it is delivered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<OutgoingMention>,
}

/// Text to schedule, with the members tagged in it.
#[derive(Debug, Clone, Copy)]
pub struct ScheduledText<'a> {
    pub text: &'a str,
    pub mentions: &'a [OutgoingMention],
}

impl<'a> From<&'a str> for ScheduledText<'a> {
    fn from(text: &'a str) -> Self {
        Self { text, mentions: &[] }
    }
}

impl<'a> From<&'a String> for ScheduledText<'a> {
    fn from(text: &'a String) -> Self {
        Self::from(text.as_str())
    }
}

impl ScheduledText<'_> {
    /// Column value: a JSON list, or empty when nobody is tagged.
    fn mentions_column(&self) -> Result<String> {
        if self.mentions.is_empty() {
            return Ok(String::new());
        }
        Ok(serde_json::to_string(self.mentions)?)
    }
}


/// Open `db_path` for a scheduled-send operation. The ladder creates the table; only a database
/// that has not been through it yet (a fresh file, `:memory:`) gets it here.
fn open_scheduler_db(db_path: &str) -> Result<Connection> {
    let conn = if db_path == ":memory:" {
        Connection::open_in_memory()?
    } else {
        Connection::open(db_path)?
    };
    conn.execute_batch("PRAGMA secure_delete = ON;")?;
    if !crate::store_migration::is_current(&conn)? {
        init_scheduler_schema(&conn)?;
    }
    Ok(conn)
}

/// Whether a scheduled row stored as (`row_thread`, `row_is_group`) goes to the conversation
/// (`thread_id`, `is_group`). Group ids compare in canonical form (legacy `g` / `G` / `group_`
/// prefixes); a 1-1 chat and a group never match each other.
#[must_use]
pub fn targets_conversation(row_thread: &str, row_is_group: bool, thread_id: &str, is_group: bool) -> bool {
    if row_is_group != is_group {
        return false;
    }
    let canon = |id: &str| {
        if is_group {
            crate::chat::canonical_group_id(id)
        } else {
            crate::chat::canonical_thread_id(id, false)
        }
    };
    let target = canon(thread_id);
    !target.is_empty() && canon(row_thread) == target
}

/// IDs of the conversation's unsent scheduled messages (`pending` or `failed`, the ones the user
/// can cancel). Empty when the scheduler table was never created.
///
/// # Errors
/// Returns the SQLite error.
pub fn cancellable_ids_for(conn: &Connection, thread_id: &str, is_group: bool) -> Result<Vec<i64>> {
    ids_for_statuses(conn, thread_id, is_group, "status IN ('pending', 'failed')")
}

fn ids_for_statuses(conn: &Connection, thread_id: &str, is_group: bool, status_filter: &str) -> Result<Vec<i64>> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'scheduled_messages')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        &format!("SELECT id, thread_id, is_group FROM scheduled_messages WHERE {status_filter}"),
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)? != 0))
    })?;
    let mut ids = Vec::new();
    for row in rows {
        let (id, row_thread, row_is_group) = row?;
        if targets_conversation(&row_thread, row_is_group, thread_id, is_group) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// How many scheduled messages deleting the conversation would cancel.
///
/// # Errors
/// Returns the SQLite error (a missing table counts as 0).
pub fn count_cancellable_for_thread(conn: &Connection, thread_id: &str, is_group: bool) -> Result<usize> {
    Ok(cancellable_ids_for(conn, thread_id, is_group)?.len())
}

/// Create the scheduled-sends table (idempotent, no transaction of its own). The account
/// database gets it from the `user_version` ladder ([`crate::store_migration`]); a schema
/// change here needs a ladder step too.
pub fn init_scheduler_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS scheduled_messages (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            thread_id TEXT NOT NULL,
            thread_name TEXT NOT NULL DEFAULT '',
            is_group INTEGER NOT NULL DEFAULT 0,
            text TEXT NOT NULL,
            deliver_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            error_msg TEXT NOT NULL DEFAULT '',
            mentions TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS idx_sched_status_deliver
            ON scheduled_messages(status, deliver_at);",
    )?;
    if !has_mentions_column(conn)? {
        conn.execute_batch(
            "ALTER TABLE scheduled_messages ADD COLUMN mentions TEXT NOT NULL DEFAULT '';",
        )?;
    }
    Ok(())
}

/// `false` for a table created by a version that did not store tags. Reading leaves it as it is.
fn has_mentions_column(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('scheduled_messages') WHERE name = 'mentions')",
        [],
        |row| row.get(0),
    )?)
}


/// Compute a target Unix timestamp (seconds) from a quick preset relative to `now_ts`.
pub fn compute_preset_timestamp(now_ts: i64, preset: SchedulePreset) -> i64 {
    match preset {
        SchedulePreset::In15Minutes => now_ts + 15 * 60,
        SchedulePreset::In1Hour => now_ts + 60 * 60,
        SchedulePreset::Today18h => {
            if let Some(dt) = Local.timestamp_opt(now_ts, 0).single() {
                let date = dt.date_naive();
                if let Some(target_naive) = date.and_hms_opt(18, 0, 0) {
                    if let Some(target_dt) = Local.from_local_datetime(&target_naive).single() {
                        let ts = target_dt.timestamp();
                        if ts > now_ts + 60 {
                            return ts;
                        }
                    }
                }
                // If past 18:00 today, schedule for 21:00 today or 18:00 tomorrow
                if dt.hour() < 21 {
                    if let Some(t21) = date.and_hms_opt(21, 0, 0) {
                        if let Some(dt21) = Local.from_local_datetime(&t21).single() {
                            if dt21.timestamp() > now_ts + 60 {
                                return dt21.timestamp();
                            }
                        }
                    }
                }
                if let Some(next_day) = date.succ_opt() {
                    if let Some(t18) = next_day.and_hms_opt(18, 0, 0) {
                        if let Some(dt18) = Local.from_local_datetime(&t18).single() {
                            return dt18.timestamp();
                        }
                    }
                }
            }
            now_ts + 3 * 3600
        }
        SchedulePreset::Tomorrow08h => {
            if let Some(dt) = Local.timestamp_opt(now_ts, 0).single() {
                let date = dt.date_naive();
                if let Some(next_day) = date.succ_opt() {
                    if let Some(t08) = next_day.and_hms_opt(8, 0, 0) {
                        if let Some(dt08) = Local.from_local_datetime(&t08).single() {
                            return dt08.timestamp();
                        }
                    }
                }
            }
            now_ts + 12 * 3600
        }
    }
}

fn relative_timestamp(now_ts: i64, amount: i64, unit: i64) -> Result<i64, String> {
    if amount <= 0 {
        return Err("Thời gian hẹn giờ phải lớn hơn thời điểm hiện tại".into());
    }
    amount
        .checked_mul(unit)
        .and_then(|delta| now_ts.checked_add(delta))
        .filter(|ts| Local.timestamp_opt(*ts, 0).single().is_some())
        .ok_or_else(|| "Thời gian hẹn giờ vượt giới hạn hỗ trợ".into())
}

/// Parse user-entered schedule time (`+15m`, `+2h`, `HH:MM`, `DD/MM/YYYY HH:MM`, `YYYY-MM-DD HH:MM`).
pub fn parse_custom_schedule_input(input: &str, now_ts: i64) -> Result<i64, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(
            "Vui lòng nhập thời gian hẹn giờ (ví dụ: 08:00, +30m, 2026-12-31 09:30)".into(),
        );
    }
    if let Some(rest) = s.strip_prefix('+') {
        let rest = rest.trim();
        if let Some(mins) = rest.strip_suffix('m').or_else(|| rest.strip_suffix("ph")) {
            let n: i64 = mins
                .trim()
                .parse()
                .map_err(|_| "Số phút không hợp lệ (ví dụ: +15m)".to_string())?;
            return relative_timestamp(now_ts, n, 60);
        }
        if let Some(hours) = rest.strip_suffix('h').or_else(|| rest.strip_suffix('g')) {
            let n: i64 = hours
                .trim()
                .parse()
                .map_err(|_| "Số giờ không hợp lệ (ví dụ: +2h)".to_string())?;
            return relative_timestamp(now_ts, n, 3600);
        }
    }

    let now_local = Local
        .timestamp_opt(now_ts, 0)
        .single()
        .ok_or_else(|| "Không xác định được múi giờ hệ thống".to_string())?;

    // Try full datetime formats first (including `%H:%M · %d/%m/%Y` emitted by `format_schedule_time`)
    let rel_cand = s.strip_prefix('+').unwrap_or(s).trim();
    if let Some(secs) = rel_cand.strip_suffix('s') {
        if let Ok(n) = secs.trim().parse::<i64>() {
            return relative_timestamp(now_ts, n, 1);
        }
    }
    if let Some(mins) = rel_cand
        .strip_suffix("ph")
        .or_else(|| rel_cand.strip_suffix('p'))
        .or_else(|| rel_cand.strip_suffix('m'))
    {
        if let Ok(n) = mins.trim().parse::<i64>() {
            return relative_timestamp(now_ts, n, 60);
        }
    }
    if let Some(hours) = rel_cand
        .strip_suffix('h')
        .or_else(|| rel_cand.strip_suffix('g'))
    {
        if let Ok(n) = hours.trim().parse::<i64>() {
            return relative_timestamp(now_ts, n, 3600);
        }
    }
    for fmt in [
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%d/%m/%Y %H:%M",
        "%d/%m/%Y %H:%M:%S",
        "%d-%m-%Y %H:%M",
        "%H:%M · %d/%m/%Y",
        "%H:%M %d/%m/%Y",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            if let Some(ldt) = Local.from_local_datetime(&ndt).single() {
                let ts = ldt.timestamp();
                if ts <= now_ts {
                    return Err("Thời điểm hẹn giờ phải nằm trong tương lai".into());
                }
                return Ok(ts);
            }
        }
    }

    // Try `DD/MM HH:MM` (current year)
    if let Some((dpart, tpart)) = s.split_once(' ') {
        if let Some((dd, mm)) = dpart.split_once('/') {
            if dd.split('/').count() == 1 && mm.split('/').count() == 1 {
                if let (Ok(d), Ok(m)) = (dd.trim().parse::<u32>(), mm.trim().parse::<u32>()) {
                    if let Ok(nt) = NaiveTime::parse_from_str(tpart.trim(), "%H:%M") {
                        if let Some(nd) = NaiveDate::from_ymd_opt(now_local.year(), m, d) {
                            let ndt = nd.and_time(nt);
                            if let Some(ldt) = Local.from_local_datetime(&ndt).single() {
                                let ts = ldt.timestamp();
                                if ts > now_ts {
                                    return Ok(ts);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Try `HH:MM` (today if in future, else tomorrow)
    for tfmt in ["%H:%M", "%H:%M:%S"] {
        if let Ok(nt) = NaiveTime::parse_from_str(s, tfmt) {
            let today = now_local.date_naive();
            let ndt = today.and_time(nt);
            if let Some(ldt) = Local.from_local_datetime(&ndt).single() {
                if ldt.timestamp() > now_ts {
                    return Ok(ldt.timestamp());
                }
            }
            if let Some(tomorrow) = today.succ_opt() {
                let ndt_tom = tomorrow.and_time(nt);
                if let Some(ldt_tom) = Local.from_local_datetime(&ndt_tom).single() {
                    return Ok(ldt_tom.timestamp());
                }
            }
        }
    }

    Err("Định dạng thời gian không hợp lệ. Hỗ trợ: HH:MM (vd 08:00), DD/MM/YYYY HH:MM, YYYY-MM-DD HH:MM, hoặc +30m / +2h".into())
}

/// Format a scheduled delivery timestamp in local civil time (`HH:MM · DD/MM/YYYY`).
pub fn format_schedule_time(deliver_at: i64) -> String {
    if let Some(dt) = Local.timestamp_opt(deliver_at, 0).single() {
        dt.format("%H:%M · %d/%m/%Y").to_string()
    } else {
        format!("{deliver_at}")
    }
}
/// Nhãn mốc nhắc tương đối ("15 phút nữa · HH:MM · DD/MM/YYYY") cho modal nhắc tin (WaveA1).
/// Quá khứ → "tới hạn". Không dep mới, chỉ dùng `chrono::Local`.
pub fn format_reminder_time(due_at: i64, now_ts: i64) -> String {
    let when = format_schedule_time(due_at);
    let delta = due_at.saturating_sub(now_ts);
    if delta <= 0 {
        return format!("tới hạn · {when}");
    }
    let rel = if delta < 3600 {
        format!("{} phút nữa", (delta + 59) / 60)
    } else if delta < 86_400 {
        let h = delta / 3600;
        let m = (delta % 3600) / 60;
        if m == 0 {
            format!("{h} giờ nữa")
        } else {
            format!("{h} giờ {m} phút nữa")
        }
    } else {
        format!("{} ngày nữa", delta / 86_400)
    };
    format!("{rel} · {when}")
}

/// Insert a new scheduled message into SQLite.
pub fn schedule_message<'a>(
    db_path: &str,
    thread_id: &str,
    thread_name: &str,
    is_group: bool,
    text: impl Into<ScheduledText<'a>>,
    deliver_at: i64,
    now_ts: i64,
) -> Result<ScheduledMessage> {
    let text = text.into();
    validate_scheduled_message(thread_id, text.text, deliver_at, now_ts)?;
    let conn = open_scheduler_db(db_path)?;
    insert_scheduled_message(
        &conn,
        thread_id,
        thread_name,
        is_group,
        text,
        deliver_at,
        now_ts,
    )
}

/// [`schedule_message`] on an open connection (the store writer thread's).
///
/// # Errors
/// Returns the validation error or the SQLite error of the insert.
pub fn schedule_message_on<'a>(
    conn: &Connection,
    thread_id: &str,
    thread_name: &str,
    is_group: bool,
    text: impl Into<ScheduledText<'a>>,
    deliver_at: i64,
    now_ts: i64,
) -> Result<ScheduledMessage> {
    let text = text.into();
    validate_scheduled_message(thread_id, text.text, deliver_at, now_ts)?;
    insert_scheduled_message(conn, thread_id, thread_name, is_group, text, deliver_at, now_ts)
}

pub(crate) fn validate_scheduled_message(
    thread_id: &str,
    text: &str,
    deliver_at: i64,
    now_ts: i64,
) -> Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Nội dung tin nhắn hẹn giờ không được để trống");
    }
    if thread_id.trim().is_empty() {
        anyhow::bail!("Thiếu định danh hội thoại (thread_id)");
    }
    if deliver_at <= now_ts {
        anyhow::bail!("Thời điểm phát tin phải lớn hơn thời gian hiện tại");
    }
    Ok(())
}

pub(crate) fn insert_scheduled_message<'a>(
    conn: &Connection,
    thread_id: &str,
    thread_name: &str,
    is_group: bool,
    text: impl Into<ScheduledText<'a>>,
    deliver_at: i64,
    now_ts: i64,
) -> Result<ScheduledMessage> {
    let text = text.into();
    let trimmed = text.text.trim();
    conn.execute(
        "INSERT INTO scheduled_messages (thread_id, thread_name, is_group, text, deliver_at, created_at, status, error_msg, mentions)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', '', ?7)",
        params![
            thread_id,
            thread_name,
            if is_group { 1 } else { 0 },
            trimmed,
            deliver_at,
            now_ts,
            text.mentions_column()?,
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok(ScheduledMessage {
        id,
        thread_id: thread_id.to_string(),
        thread_name: thread_name.to_string(),
        is_group,
        text: trimmed.to_string(),
        deliver_at,
        created_at: now_ts,
        status: "pending".into(),
        error_msg: String::new(),
        mentions: text.mentions.to_vec(),
    })
}

/// List all pending (or failed) scheduled messages, optionally filtered by `thread_id`.
pub fn list_pending_scheduled(
    db_path: &str,
    thread_id: Option<&str>,
) -> Result<Vec<ScheduledMessage>> {
    let conn = Connection::open(db_path)?;
    list_pending_scheduled_on(&conn, thread_id)
}

pub fn list_pending_scheduled_on(
    conn: &Connection,
    thread_id: Option<&str>,
) -> Result<Vec<ScheduledMessage>> {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'scheduled_messages')",
        [],
        |row| row.get(0),
    )?;
    if !has_table {
        return Ok(Vec::new());
    }
    let mentions = if has_mentions_column(conn)? { "mentions" } else { "''" };
    let filter = if thread_id.is_some() { "thread_id = ?1 AND" } else { "" };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, thread_id, thread_name, is_group, text, deliver_at, created_at, status, error_msg, {mentions}
         FROM scheduled_messages
         WHERE {filter} status IN ('pending', 'sending', 'failed')
         ORDER BY deliver_at ASC, id ASC",
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(thread_id), map_scheduled_row)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

fn map_scheduled_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ScheduledMessage> {
    let is_group_i: i64 = row.get(3).unwrap_or(0);
    Ok(ScheduledMessage {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        thread_name: row.get(2).unwrap_or_default(),
        is_group: is_group_i != 0,
        text: row.get(4)?,
        deliver_at: row.get(5)?,
        created_at: row.get(6).unwrap_or(0),
        status: row.get(7).unwrap_or_else(|_| "pending".into()),
        error_msg: row.get(8).unwrap_or_default(),
        mentions: serde_json::from_str(&row.get::<_, String>(9).unwrap_or_default())
            .unwrap_or_default(),
    })
}

/// Update text and/or delivery timestamp of a pending scheduled message (#38).
pub fn update_scheduled_message<'a>(
    db_path: &str,
    id: i64,
    new_text: impl Into<ScheduledText<'a>>,
    new_deliver_at: i64,
) -> Result<bool> {
    let conn = open_scheduler_db(db_path)?;
    update_scheduled_message_on(&conn, id, new_text, new_deliver_at)
}

/// [`update_scheduled_message`] on an open connection (the store writer thread's).
///
/// # Errors
/// Returns an error for blank text or the SQLite error of the update.
pub fn update_scheduled_message_on<'a>(
    conn: &Connection,
    id: i64,
    new_text: impl Into<ScheduledText<'a>>,
    new_deliver_at: i64,
) -> Result<bool> {
    let new_text = new_text.into();
    let trimmed = new_text.text.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Nội dung tin nhắn hẹn giờ không được để trống");
    }
    let updated = conn.execute(
        "UPDATE scheduled_messages
         SET text = ?1, deliver_at = ?2, status = 'pending', error_msg = '', mentions = ?4
         WHERE id = ?3 AND status IN ('pending', 'failed')",
        params![trimmed, new_deliver_at, id, new_text.mentions_column()?],
    )?;
    Ok(updated > 0)
}

/// Cancel and remove a scheduled message before it is sent (#38).
pub fn cancel_scheduled_message(db_path: &str, id: i64) -> Result<bool> {
    let conn = open_scheduler_db(db_path)?;
    cancel_scheduled_message_on(&conn, id)
}

/// Cancel a queued message on an existing connection without opening another database.
pub fn cancel_scheduled_message_on(conn: &Connection, id: i64) -> Result<bool> {
    let changed = conn.execute(
        "DELETE FROM scheduled_messages WHERE id = ?1 AND status IN ('pending', 'failed')",
        params![id],
    )?;
    if changed == 0 {
        let sending: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM scheduled_messages WHERE id = ?1 AND status = 'sending')",
            params![id],
            |row| row.get(0),
        )?;
        if sending {
            anyhow::bail!("Tin nhắn đang được gửi, không thể hủy");
        }
    }
    Ok(changed > 0)
}

/// "Gửi ngay": remove a waiting message and return it as stored, so the send uses the text
/// and conversation in the database, not a list shown before a queued edit landed.
/// `Ok(None)`: nothing left that could be sent. Errors while the message is being sent.
///
/// # Errors
/// Returns the SQLite error, or an error while the message is being sent.
pub fn take_scheduled_for_send_on(conn: &Connection, id: i64) -> Result<Option<ScheduledMessage>> {
    let row = conn
        .query_row(
            "SELECT id, thread_id, thread_name, is_group, text, deliver_at, created_at, status, error_msg, mentions
             FROM scheduled_messages WHERE id = ?1 AND status IN ('pending', 'failed')",
            params![id],
            map_scheduled_row,
        )
        .optional()?;
    if cancel_scheduled_message_on(conn, id)? {
        Ok(row)
    } else {
        Ok(None)
    }
}

/// A scheduled message later than this is not sent on its own: after days with the app closed,
/// "the meeting is at 8" would only confuse the recipient.
pub const MAX_LATE_SECS: i64 = 3600;
const TOO_LATE_TEXT: &str = "Đã quá giờ hẹn hơn 1 tiếng vì ứng dụng không mở. Bấm “Gửi ngay” nếu vẫn cần.";

/// Mark waiting messages that are more than [`MAX_LATE_SECS`] late as failed, for the user to
/// decide. Returns how many.
pub fn expire_overdue_on(conn: &Connection, now_ts: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE scheduled_messages SET status = 'failed', error_msg = ?1
         WHERE status = 'pending' AND deliver_at < ?2",
        params![TOO_LATE_TEXT, now_ts - MAX_LATE_SECS],
    )?)
}

/// [`expire_overdue_on`] on a database file.
pub fn expire_overdue(db_path: &str, now_ts: i64) -> Result<usize> {
    expire_overdue_on(&open_scheduler_db(db_path)?, now_ts)
}

/// Atomically claim all scheduled messages whose `deliver_at <= now_ts` and `status = 'pending'`.
pub fn claim_due_scheduled_messages(db_path: &str, now_ts: i64) -> Result<Vec<ScheduledMessage>> {
    let conn = open_scheduler_db(db_path)?;
    claim_due_on(&conn, now_ts)
}

/// [`claim_due_scheduled_messages`] on an open connection.
pub fn claim_due_on(conn: &Connection, now_ts: i64) -> Result<Vec<ScheduledMessage>> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let res = (|| -> Result<Vec<ScheduledMessage>> {
        let mut stmt = conn.prepare(
            "SELECT id, thread_id, thread_name, is_group, text, deliver_at, created_at, status, error_msg, mentions
             FROM scheduled_messages
             WHERE status = 'pending' AND deliver_at <= ?1 AND deliver_at >= ?2
             ORDER BY deliver_at ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![now_ts, now_ts - MAX_LATE_SECS], map_scheduled_row)?;
        let mut due = Vec::new();
        for r in rows {
            due.push(r?);
        }
        for item in &due {
            conn.execute(
                "UPDATE scheduled_messages SET status = 'sending' WHERE id = ?1",
                params![item.id],
            )?;
        }
        Ok(due)
    })();
    match res {
        Ok(due) => {
            conn.execute_batch("COMMIT")?;
            Ok(due)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

/// Earliest `deliver_at` of the messages still waiting.
///
/// # Errors
/// Returns the SQLite error.
pub fn next_due_on(conn: &Connection) -> Result<Option<i64>> {
    Ok(conn.query_row("SELECT MIN(deliver_at) FROM scheduled_messages WHERE status = 'pending'", [], |row| row.get(0))?)
}

/// [`next_due_on`] on the database at `db_path`.
///
/// # Errors
/// Returns the SQLite error.
pub fn next_due(db_path: &str) -> Result<Option<i64>> {
    next_due_on(&open_scheduler_db(db_path)?)
}

/// Put claimed messages that never started sending back to `pending`. Rows in any other state
/// are left alone. Returns how many rows went back.
pub fn release_claimed(conn: &Connection, ids: &[i64]) -> Result<usize> {
    let mut released = 0;
    for id in ids {
        released += conn.execute(
            "UPDATE scheduled_messages SET status = 'pending' WHERE id = ?1 AND status = 'sending'",
            params![id],
        )?;
    }
    Ok(released)
}

/// [`release_claimed`] on the database at `db_path`.
pub fn release_claimed_in(db_path: &str, ids: &[i64]) -> Result<usize> {
    let conn = open_scheduler_db(db_path)?;
    release_claimed(&conn, ids)
}

/// Mark a claimed scheduled message as sent (removes it from active queue).
pub fn mark_scheduled_sent(db_path: &str, id: i64) -> Result<()> {
    let conn = open_scheduler_db(db_path)?;
    conn.execute("DELETE FROM scheduled_messages WHERE id = ?1", params![id])?;
    Ok(())
}

/// Record failure on a scheduled message so the user can see the error and retry or edit.
pub fn mark_scheduled_failed(db_path: &str, id: i64, err: &str) -> Result<()> {
    let conn = open_scheduler_db(db_path)?;
    mark_scheduled_failed_on(&conn, id, err)
}

/// [`mark_scheduled_failed`] on an open connection. Only a row still being sent is marked: a
/// row deleted meanwhile (its conversation was deleted) stays deleted.
pub fn mark_scheduled_failed_on(conn: &Connection, id: i64, err: &str) -> Result<()> {
    conn.execute(
        "UPDATE scheduled_messages SET status = 'failed', error_msg = ?1 WHERE id = ?2 AND status = 'sending'",
        params![err, id],
    )?;
    Ok(())
}

/// Whether the claimed message `id` may go out now: true while its row still exists in
/// `sending`. This is the point after which deleting the conversation can no longer stop the
/// message; before it, a delete removes the row and this returns false.
pub fn begin_send_on(conn: &Connection, id: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_messages WHERE id = ?1 AND status = 'sending')",
        params![id],
        |row| row.get(0),
    )?)
}

/// [`begin_send_on`] on the database at `db_path`.
pub fn begin_send(db_path: &str, id: i64) -> Result<bool> {
    let conn = open_scheduler_db(db_path)?;
    begin_send_on(&conn, id)
}

/// IDs of the conversation's claimed (`sending`) scheduled messages. Empty when the scheduler
/// table was never created.
///
/// # Errors
/// Returns the SQLite error.
pub fn in_flight_ids_for(conn: &Connection, thread_id: &str, is_group: bool) -> Result<Vec<i64>> {
    ids_for_statuses(conn, thread_id, is_group, "status = 'sending'")
}

/// Transition any stale `'sending'` rows left behind by an abrupt process exit to `'failed'`
/// so they become visible and editable/retryable instead of being silently re-sent.
pub fn recover_stale_sending_messages(db_path: &str) -> Result<usize> {
    let conn = open_scheduler_db(db_path)?;
    let updated = conn.execute(
        "UPDATE scheduled_messages SET status = 'failed', error_msg = ?1 WHERE status = 'sending'",
        params!["Ứng dụng đã đóng đột ngột khi đang gửi — vui lòng kiểm tra và thử lại"],
    )?;
    Ok(updated)
}
