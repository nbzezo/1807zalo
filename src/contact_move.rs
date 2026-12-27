//! What the user made in a conversation goes along when Zalo lists the same person under a new id.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::store::MessageStore;
use crate::thread_draft::merge_text;

type DraftRow = (String, String, i64);

/// Move drafts, labels, planned and saved messages, scripts and the self-delete timer of the
/// person `from` to `to`, in one transaction. What `to` has already stays. The messages keep the id
/// they came with: a wrong match could not be taken apart again. Moving twice changes nothing.
/// A scheduled message that is being sent belongs to the scheduler and stays.
///
/// # Errors
/// Returns the SQLite error; nothing changes then.
pub fn move_rows(conn: &mut Connection, account: &str, from: &str, to: &str) -> Result<()> {
    if from.is_empty() || to.is_empty() || from == to {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let has = |table: &str| MessageStore::table_exists(&tx, table);
    if has("drafts")? {
        move_draft(&tx, from, to)?;
    }
    for table in ["saved_items", "message_reminders", "message_edits", "thread_scripts", "thread_script_logs"] {
        if has(table)? {
            tx.execute(&format!("UPDATE {table} SET thread_id = ?2 WHERE thread_id = ?1"), params![from, to])?;
        }
    }
    for (table, columns) in
        [("thread_data", "key, value_json, updated_at"), ("thread_vanish", "duration_sec, started_at_sec")]
    {
        if has(table)? {
            let copy = format!(
                "INSERT OR IGNORE INTO {table} (thread_id, {columns}) SELECT ?2, {columns} FROM {table} WHERE thread_id = ?1"
            );
            tx.execute(&copy, params![from, to])?;
            tx.execute(&format!("DELETE FROM {table} WHERE thread_id = ?1"), params![from])?;
        }
    }
    if has("shared_label_links")? {
        tx.execute(
            "INSERT OR IGNORE INTO shared_label_links (account_id, target_kind, target_id, label_id)
             SELECT account_id, target_kind, ?3, label_id FROM shared_label_links
             WHERE account_id = ?1 AND target_kind = 'thread' AND target_id = ?2",
            params![account, from, to],
        )?;
        tx.execute(
            "DELETE FROM shared_label_links WHERE account_id = ?1 AND target_kind = 'thread' AND target_id = ?2",
            params![account, from],
        )?;
    }
    if has("scheduled_messages")? {
        tx.execute(
            "UPDATE scheduled_messages SET thread_id = ?2
             WHERE thread_id = ?1 AND is_group = 0 AND status IN ('pending', 'failed')",
            params![from, to],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn move_draft(conn: &Connection, from: &str, to: &str) -> Result<()> {
    let read = |id: &str| -> rusqlite::Result<Option<DraftRow>> {
        let row = |r: &rusqlite::Row<'_>| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
        conn.query_row("SELECT text, reply_ref, updated_at FROM drafts WHERE thread_id = ?1", params![id], row)
            .optional()
    };
    let Some((text, reply, at)) = read(from)? else { return Ok(()) };
    let (kept, kept_reply, kept_at) = read(to)?.unwrap_or_default();
    let reply = if kept_reply.trim().is_empty() { reply } else { kept_reply };
    conn.execute(
        "INSERT OR REPLACE INTO drafts (thread_id, text, reply_ref, updated_at) VALUES (?1, ?2, ?3, ?4)",
        params![to, merge_text(&kept, &text), reply, at.max(kept_at)],
    )?;
    conn.execute("DELETE FROM drafts WHERE thread_id = ?1", params![from])?;
    Ok(())
}
