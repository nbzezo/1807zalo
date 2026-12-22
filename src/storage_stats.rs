//! Size figures of a local history database, for deciding whether compaction is worth doing.
//!
//! Only counts and page numbers are read: no message text, names or ids, so the output of the
//! `db_stats` tool can be pasted into a report as is.

use anyhow::Result;
use rusqlite::Connection;

/// Page and row figures of one database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageStats {
    pub user_version: i64,
    pub page_size: i64,
    pub page_count: i64,
    pub freelist_count: i64,
    /// `(table, rows)` for the tables that exist among [`COUNTED_TABLES`].
    pub rows: Vec<(&'static str, i64)>,
    /// Length of the longest all-digit `messages.msg_id` (0 when there is none).
    pub numeric_msg_id_max_len: i64,
    /// All-digit message ids longer than 18 digits: the unread index leaves them out.
    pub numeric_msg_ids_too_long: i64,
}

/// Tables whose row counts are reported.
pub const COUNTED_TABLES: [&str; 6] =
    ["messages", "threads", "messages_fts", "message_edits", "saved_items", "bridge_files"];

impl StorageStats {
    /// Bytes held by free pages (what `VACUUM` would give back).
    pub fn free_bytes(&self) -> i64 {
        self.freelist_count * self.page_size
    }

    /// Share of the file that is free pages, in percent (0 for an empty file).
    pub fn free_percent(&self) -> f64 {
        if self.page_count <= 0 {
            return 0.0;
        }
        self.freelist_count as f64 * 100.0 / self.page_count as f64
    }

    /// One `name=value` line per figure.
    pub fn report_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("user_version={}", self.user_version),
            format!("page_size={}", self.page_size),
            format!("page_count={}", self.page_count),
            format!("file_bytes={}", self.page_count * self.page_size),
            format!("freelist_count={}", self.freelist_count),
            format!("free_bytes={}", self.free_bytes()),
            format!("free_percent={:.1}", self.free_percent()),
        ];
        lines.extend(self.rows.iter().map(|(t, n)| format!("rows_{t}={n}")));
        lines.push(format!("numeric_msg_id_max_len={}", self.numeric_msg_id_max_len));
        lines.push(format!("numeric_msg_ids_too_long={}", self.numeric_msg_ids_too_long));
        lines
    }
}

/// Read the figures from `conn` without writing anything.
///
/// # Errors
/// Returns the SQLite error of the first pragma or count that fails.
pub fn read(conn: &Connection) -> Result<StorageStats> {
    let pragma = |name: &str| -> Result<i64> {
        Ok(conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))?)
    };
    let mut rows = Vec::new();
    let mut has_messages = false;
    for table in COUNTED_TABLES {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = ?1 AND type = 'table')",
            [table],
            |r| r.get(0),
        )?;
        if exists {
            let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
            rows.push((table, n));
            has_messages |= table == "messages";
        }
    }
    let (numeric_msg_id_max_len, numeric_msg_ids_too_long) = if has_messages {
        conn.query_row(
            "SELECT COALESCE(MAX(length(msg_id)), 0), COALESCE(SUM(length(msg_id) > 18), 0)
             FROM messages WHERE msg_id != '' AND msg_id NOT GLOB '*[^0-9]*'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
    } else {
        (0, 0)
    };
    Ok(StorageStats {
        user_version: pragma("user_version")?,
        page_size: pragma("page_size")?,
        page_count: pragma("page_count")?,
        freelist_count: pragma("freelist_count")?,
        rows,
        numeric_msg_id_max_len,
        numeric_msg_ids_too_long,
    })
}
