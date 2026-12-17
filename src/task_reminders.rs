//! Task deliveries share the reminder worker and display receipts, with typed local targets.
use anyhow::{bail, Context, Result};
use chrono::TimeZone;
use rusqlite::{params, OptionalExtension};

use crate::{
    note_reminders::{NoteReminderClaim, ReminderTarget},
    personal_tasks::{PersonalTask, PersonalTasks},
    task_calendar::{next_occurrence, period_state},
};

pub(crate) fn schedule(task: &PersonalTask) -> Result<String> {
    let c = &task.content;
    Ok(serde_json::to_string(&(
        c.kind,
        c.start_at_ms,
        c.due_at_ms,
        c.repeat,
        c.remind_before_ms,
        c.state.terminal(),
    ))?)
}

fn pending_valid(task: &PersonalTask, at_ms: i64) -> bool {
    task.content.remind_before_ms.is_some() && !period_state(task, at_ms).terminal()
}

impl PersonalTasks<'_> {
    /// Claim one missed occurrence; ACK time skips the backlog without changing content revision.
    /// shortcut: output is capped at 48, metadata and child reads remain O(N).
    pub fn claim_due_reminders<T: TimeZone>(
        &self,
        now_ms: i64,
        zone: &T,
    ) -> Result<Vec<NoteReminderClaim>> {
        if now_ms < 0 || !self.conn.is_autocommit() {
            bail!("Không thể nhận lịch nhắc trong giao dịch hoặc thời gian không hợp lệ");
        }
        let tx = self.conn.unchecked_transaction()?;
        let ids = {
            let mut statement =
                tx.prepare("SELECT id FROM personal_tasks WHERE account_id=?1 ORDER BY id")?;
            let rows = statement.query_map([self.account], |row| row.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let tasks = PersonalTasks::new(&tx, self.account)?;
        let mut claims = Vec::new();
        for id in ids {
            let task = tasks
                .load_snapshot(id)?
                .context("Công việc không còn khả dụng")?;
            let Some(offset) = task.content.remind_before_ms else {
                continue;
            };
            if task.content.state.terminal() {
                continue;
            }
            let signature = schedule(&task)?;
            let previous: Option<(i64, String, i64, i64, Option<i64>)> = tx.query_row(
                "SELECT id,schedule_json,occurrence_at_ms,claimed_at_ms,acknowledged_at_ms FROM personal_task_reminder_deliveries WHERE account_id=?1 AND task_id=?2",
                params![self.account,id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)),
            ).optional()?;
            let mut after = None;
            if let Some((token, saved_schedule, at_ms, claimed, ack)) = previous {
                if saved_schedule != signature {
                    bail!("Trạng thái lịch nhắc không khớp công việc");
                }
                if claimed < 0 || at_ms < 0 || ack.is_some_and(|ack| ack < claimed) {
                    bail!("Trạng thái giao nhận không hợp lệ");
                }
                if ack.is_none() && pending_valid(&task, at_ms) {
                    claims.push(NoteReminderClaim {
                        target: ReminderTarget::Task,
                        account_id: self.account.into(),
                        item_id: id,
                        delivery_id: token,
                        claimed_at_ms: claimed,
                    });
                    if claims.len() == 48 {
                        break;
                    }
                    continue;
                }
                after = Some(match ack {
                    Some(ack) => ack
                        .checked_add(offset)
                        .context("Thời gian nhắc ngoài phạm vi hỗ trợ")?
                        .max(at_ms),
                    None => at_ms,
                });
            }
            let mut candidate = match after {
                Some(after) => next_occurrence(&task, after, zone)?,
                None => task.anchor_ms(),
            };
            for _ in 0..=task.content.periods.len() {
                let Some(at) = candidate else {
                    break;
                };
                if period_state(&task, at).terminal() {
                    candidate = next_occurrence(&task, at, zone)?;
                } else {
                    break;
                }
            }
            let Some(at) = candidate else {
                continue;
            };
            if period_state(&task, at).terminal()
                || at.checked_sub(offset).is_none_or(|due| due > now_ms)
            {
                continue;
            }
            tx.execute(
                "DELETE FROM personal_task_reminder_deliveries WHERE account_id=?1 AND task_id=?2",
                params![self.account, id],
            )?;
            tx.execute("INSERT INTO personal_task_reminder_deliveries(account_id,task_id,schedule_json,occurrence_at_ms,claimed_at_ms) VALUES(?1,?2,?3,?4,?5)", params![self.account,id,signature,at,now_ms])?;
            claims.push(NoteReminderClaim {
                target: ReminderTarget::Task,
                account_id: self.account.into(),
                item_id: id,
                delivery_id: tx.last_insert_rowid(),
                claimed_at_ms: now_ms,
            });
            if claims.len() == 48 {
                break;
            }
        }
        tx.commit()?;
        Ok(claims)
    }

    pub fn load_reminder_delivery(
        &self,
        claim: &NoteReminderClaim,
    ) -> Result<Option<PersonalTask>> {
        if claim.target != ReminderTarget::Task
            || claim.account_id != self.account
            || !self.conn.is_autocommit()
        {
            bail!("Lịch nhắc thuộc tài khoản hoặc loại mục khác");
        }
        let tx = self.conn.unchecked_transaction()?;
        let row: Option<(String, i64)> = tx.query_row(
            "SELECT schedule_json,occurrence_at_ms FROM personal_task_reminder_deliveries WHERE account_id=?1 AND task_id=?2 AND id=?3 AND claimed_at_ms=?4 AND acknowledged_at_ms IS NULL",
            params![self.account,claim.item_id,claim.delivery_id,claim.claimed_at_ms], |row| Ok((row.get(0)?,row.get(1)?)),
        ).optional()?;
        let mut result = None;
        if let Some((signature, at)) = row {
            if let Some(task) =
                PersonalTasks::new(&tx, self.account)?.load_snapshot(claim.item_id)?
            {
                if schedule(&task)? == signature && pending_valid(&task, at) {
                    result = Some(task);
                }
            }
        }
        tx.commit()?;
        Ok(result)
    }

    /// Revalidate the schedule and period within the same transaction as the exact-token ACK.
    pub fn acknowledge_reminder(&self, claim: &NoteReminderClaim, now_ms: i64) -> Result<bool> {
        if claim.target != ReminderTarget::Task
            || claim.account_id != self.account
            || now_ms < 0
            || !self.conn.is_autocommit()
        {
            bail!("Không thể xác nhận lịch nhắc của tài khoản hoặc loại mục này");
        }
        let tx = self.conn.unchecked_transaction()?;
        let row: Option<(String, i64)> = tx.query_row(
            "SELECT schedule_json,occurrence_at_ms FROM personal_task_reminder_deliveries WHERE account_id=?1 AND task_id=?2 AND id=?3 AND claimed_at_ms=?4 AND acknowledged_at_ms IS NULL",
            params![self.account,claim.item_id,claim.delivery_id,claim.claimed_at_ms], |row| Ok((row.get(0)?,row.get(1)?)),
        ).optional()?;
        let mut changed = false;
        if let Some((signature, at)) = row {
            if let Some(task) =
                PersonalTasks::new(&tx, self.account)?.load_snapshot(claim.item_id)?
            {
                if schedule(&task)? == signature && pending_valid(&task, at) {
                    changed = tx.execute("UPDATE personal_task_reminder_deliveries SET acknowledged_at_ms=?5 WHERE account_id=?1 AND task_id=?2 AND id=?3 AND claimed_at_ms=?4 AND acknowledged_at_ms IS NULL",
                        params![self.account,claim.item_id,claim.delivery_id,claim.claimed_at_ms,now_ms.max(claim.claimed_at_ms)])? == 1;
                }
            }
        }
        tx.commit()?;
        Ok(changed)
    }
}
