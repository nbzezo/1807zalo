//! Calendar recurrence and retryable durable deliveries; acknowledge only after display succeeds.

use anyhow::{bail, Context, Result};
use chrono::{Days, LocalResult, TimeZone};

use crate::personal_notes::{NoteReminder, NoteRepeat};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderStatus {
    Scheduled(i64),
    Pending(i64),
    Completed,
}

/// Reuse the message scheduler's local-time input without inheriting a delivery checkpoint.
pub fn parse_reminder_input(input: &str, repeat: NoteRepeat, now_ms: i64) -> Result<NoteReminder> {
    if now_ms < 0 {
        bail!("Thời gian hiện tại không hợp lệ");
    }
    let seconds = crate::scheduler::parse_custom_schedule_input(input, now_ms / 1000)
        .map_err(anyhow::Error::msg)?;
    let due_at_ms = seconds
        .checked_mul(1000)
        .filter(|due| *due > now_ms)
        .context("Thời gian nhắc phải sau hiện tại và trong phạm vi hỗ trợ")?;
    Ok(NoteReminder {
        due_at_ms,
        repeat,
        last_delivered_at_ms: None,
    })
}

/// Preserve the anchor's local wall time, skipping nonexistent times and choosing
/// the first occurrence of an ambiguous time. Missed periods never form a backlog.
/// shortcut: gap recovery is bounded to eight periods; extend for unsupported calendars.
pub fn next_occurrence<T: TimeZone>(
    reminder: &NoteReminder,
    after_ms: i64,
    zone: &T,
) -> Result<Option<i64>> {
    if reminder.due_at_ms < 0 || after_ms < 0 {
        bail!("Thời gian nhắc không hợp lệ");
    }
    if after_ms < reminder.due_at_ms {
        return Ok(Some(reminder.due_at_ms));
    }
    let step = match reminder.repeat {
        NoteRepeat::Once => return Ok(None),
        NoteRepeat::Daily => 1,
        NoteRepeat::Weekly => 7,
    };
    let anchor = zone
        .timestamp_millis_opt(reminder.due_at_ms)
        .single()
        .context("Thời gian nhắc ngoài phạm vi hỗ trợ")?;
    let after = zone
        .timestamp_millis_opt(after_ms)
        .single()
        .context("Thời gian nhắc ngoài phạm vi hỗ trợ")?;
    let elapsed = after
        .date_naive()
        .signed_duration_since(anchor.date_naive())
        .num_days()
        .max(0);
    let mut days = (elapsed / step * step) as u64;
    for _ in 0..8 {
        let date = anchor
            .date_naive()
            .checked_add_days(Days::new(days))
            .context("Lịch nhắc ngoài phạm vi hỗ trợ")?;
        let candidate = match zone.from_local_datetime(&date.and_time(anchor.time())) {
            LocalResult::Single(value) => Some(value),
            LocalResult::Ambiguous(first, second) => {
                Some(if first.timestamp_millis() <= second.timestamp_millis() {
                    first
                } else {
                    second
                })
            }
            LocalResult::None => None,
        };
        if let Some(value) = candidate {
            let ms = value.timestamp_millis();
            if ms > after_ms && ms >= reminder.due_at_ms {
                return Ok(Some(ms));
            }
        }
        days = days
            .checked_add(step as u64)
            .context("Lịch nhắc ngoài phạm vi hỗ trợ")?;
    }
    bail!("Không xác định được kỳ nhắc tiếp theo")
}

pub fn is_due<T: TimeZone>(reminder: &NoteReminder, now_ms: i64, zone: &T) -> Result<bool> {
    if now_ms < 0 || reminder.due_at_ms < 0 || reminder.last_delivered_at_ms.is_some_and(|t| t < 0)
    {
        bail!("Thời gian nhắc không hợp lệ");
    }
    match reminder.last_delivered_at_ms {
        None => Ok(reminder.due_at_ms <= now_ms),
        Some(last) if last >= now_ms => Ok(false),
        Some(last) => Ok(next_occurrence(reminder, last, zone)?.is_some_and(|next| next <= now_ms)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReminderTarget {
    Note,
    Task,
}

/// Metadata only: the receiver must check the current owner and reload the pending delivery.
/// Delivery IDs survive retries and change each period; display is at-least-once until acknowledged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteReminderClaim {
    pub target: ReminderTarget,
    pub account_id: String,
    pub item_id: i64,
    pub delivery_id: i64,
    pub claimed_at_ms: i64,
}
