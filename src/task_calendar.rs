//! Pure calendar calculations with injected time zones, shared note recurrence semantics.

use crate::personal_tasks::{PersonalTask, TaskKind, TaskRepeat};
use anyhow::{bail, Context, Result};
use chrono::{Datelike, Days, LocalResult, Months, NaiveDate, TimeZone};

/// Keep the original day through short months; choose the earlier fold and skip DST gaps.
/// shortcut: gap recovery is bounded to eight periods, matching note recurrence.
pub fn next_occurrence<T: TimeZone>(
    task: &PersonalTask,
    after_ms: i64,
    zone: &T,
) -> Result<Option<i64>> {
    task.validate()?;
    next_occurrence_validated(task, after_ms, zone)
}

fn next_occurrence_validated<T: TimeZone>(
    task: &PersonalTask,
    after_ms: i64,
    zone: &T,
) -> Result<Option<i64>> {
    if after_ms < 0 {
        bail!("Thời gian hiện tại không hợp lệ");
    }
    if task.content.state.terminal() {
        return Ok(None);
    }
    let Some(anchor_ms) = task.anchor_ms() else {
        return Ok(None);
    };
    if after_ms < anchor_ms {
        return Ok(Some(anchor_ms));
    }
    if task.content.repeat != TaskRepeat::Monthly {
        use crate::personal_notes::{NoteReminder, NoteRepeat};
        let repeat = match task.content.repeat {
            TaskRepeat::Once => NoteRepeat::Once,
            TaskRepeat::Daily => NoteRepeat::Daily,
            TaskRepeat::Weekly => NoteRepeat::Weekly,
            TaskRepeat::Monthly => bail!("Quy tắc lặp không hợp lệ"),
        };
        return crate::note_reminders::next_occurrence(
            &NoteReminder {
                due_at_ms: anchor_ms,
                repeat,
                last_delivered_at_ms: None,
            },
            after_ms,
            zone,
        );
    }
    let anchor = zone
        .timestamp_millis_opt(anchor_ms)
        .single()
        .context("Ngày giờ ngoài phạm vi hỗ trợ")?;
    let after = zone
        .timestamp_millis_opt(after_ms)
        .single()
        .context("Ngày giờ ngoài phạm vi hỗ trợ")?;
    let elapsed = (i64::from(after.year()) - i64::from(anchor.year())) * 12
        + i64::from(after.month())
        - i64::from(anchor.month());
    let first = u32::try_from(elapsed.max(0)).context("Lịch lặp ngoài phạm vi hỗ trợ")?;
    for delta in 0..8 {
        let months = first
            .checked_add(delta)
            .context("Lịch lặp ngoài phạm vi hỗ trợ")?;
        let date = anchor
            .date_naive()
            .checked_add_months(Months::new(months))
            .context("Lịch lặp ngoài phạm vi hỗ trợ")?;
        let candidate = match zone.from_local_datetime(&date.and_time(anchor.time())) {
            LocalResult::Single(time) => Some(time),
            LocalResult::Ambiguous(a, b) => Some(if a.timestamp_millis() <= b.timestamp_millis() {
                a
            } else {
                b
            }),
            LocalResult::None => None,
        };
        if let Some(time) = candidate {
            let ms = time.timestamp_millis();
            if ms > after_ms && ms >= anchor_ms {
                return Ok(Some(ms));
            }
        }
    }
    bail!("Không xác định được kỳ tiếp theo")
}

/// The offset is elapsed time before the event's local-calendar occurrence.
pub fn next_reminder<T: TimeZone>(
    task: &PersonalTask,
    after_ms: i64,
    zone: &T,
) -> Result<Option<i64>> {
    task.validate()?;
    if after_ms < 0 {
        bail!("Thời gian hiện tại không hợp lệ");
    }
    let Some(offset) = task.content.remind_before_ms else {
        return Ok(None);
    };
    let after_event = after_ms
        .checked_add(offset)
        .context("Thời gian nhắc ngoài phạm vi hỗ trợ")?;
    next_occurrence(task, after_event, zone)?
        .map(|event| {
            event
                .checked_sub(offset)
                .filter(|t| *t >= 0)
                .context("Thời gian nhắc ngoài phạm vi hỗ trợ")
        })
        .transpose()
}

pub fn period_state(task: &PersonalTask, at_ms: i64) -> crate::personal_tasks::TaskState {
    task.content
        .periods
        .iter()
        .find(|period| period.at_ms == at_ms)
        .map(|period| period.state)
        .unwrap_or(task.content.state)
}

/// Keep an unfinished past period visible instead of silently advancing it at midnight.
pub fn active_occurrence<T: TimeZone>(task: &PersonalTask, zone: &T) -> Result<Option<i64>> {
    task.validate()?;
    if task.content.repeat == TaskRepeat::Once || task.content.state.terminal() {
        return Ok(task.anchor_ms());
    }
    let finished: std::collections::HashSet<_> = task
        .content
        .periods
        .iter()
        .map(|period| period.at_ms)
        .collect();
    let mut candidate = task.anchor_ms();
    for _ in 0..=finished.len() {
        let Some(at) = candidate else {
            return Ok(None);
        };
        if !finished.contains(&at) {
            return Ok(Some(at));
        }
        candidate = next_occurrence_validated(task, at, zone)?;
    }
    bail!("Không xác định được kỳ chưa hoàn tất")
}

/// Project a single occurrence without changing the series anchor or persisted content.
pub fn project(task: &PersonalTask, at_ms: i64) -> Result<PersonalTask> {
    let anchor = task.anchor_ms().context("Thiếu mốc tính kỳ lặp")?;
    let delta = at_ms
        .checked_sub(anchor)
        .context("Kỳ lặp ngoài phạm vi hỗ trợ")?;
    let mut item = task.clone();
    item.content.start_at_ms = task
        .content
        .start_at_ms
        .map(|time| {
            time.checked_add(delta)
                .context("Ngày giờ ngoài phạm vi hỗ trợ")
        })
        .transpose()?;
    item.content.due_at_ms = task
        .content
        .due_at_ms
        .map(|time| {
            time.checked_add(delta)
                .context("Ngày giờ ngoài phạm vi hỗ trợ")
        })
        .transpose()?;
    item.content.state = period_state(task, at_ms);
    item.content.repeat = TaskRepeat::Once;
    Ok(item)
}

pub fn day_bounds<T: TimeZone>(date: NaiveDate, zone: &T) -> Result<(i64, i64)> {
    let start = date.and_hms_opt(0, 0, 0).context("Ngày không hợp lệ")?;
    let end = date
        .checked_add_days(Days::new(1))
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .context("Ngày ngoài phạm vi hỗ trợ")?;
    Ok((
        zone.from_local_datetime(&start)
            .earliest()
            .context("Ngày địa phương không tồn tại")?
            .timestamp_millis(),
        zone.from_local_datetime(&end)
            .earliest()
            .context("Ngày địa phương không tồn tại")?
            .timestamp_millis(),
    ))
}

/// Bound expansion for very long overlapping appointments instead of silently truncating them.
pub fn occurrences<T: TimeZone>(
    task: &PersonalTask,
    start_ms: i64,
    end_ms: i64,
    zone: &T,
) -> Result<Vec<i64>> {
    task.validate()?;
    if start_ms < 0 || end_ms <= start_ms {
        bail!("Khoảng lịch không hợp lệ");
    }
    if task.content.kind == TaskKind::Work && task.content.due_at_ms.is_none() {
        return Ok(Vec::new());
    }
    let Some(anchor) = task.anchor_ms() else {
        return Ok(Vec::new());
    };
    if task.content.repeat == TaskRepeat::Once || task.content.state.terminal() {
        return Ok(if intersects(task, start_ms, end_ms) {
            vec![anchor]
        } else {
            Vec::new()
        });
    }
    let duration = if task.content.kind == TaskKind::Appointment {
        task.content
            .due_at_ms
            .and_then(|end| {
                task.content
                    .start_at_ms
                    .and_then(|start| end.checked_sub(start))
            })
            .context("Khoảng lịch hẹn không hợp lệ")?
    } else {
        0
    };
    let mut after = start_ms.saturating_sub(duration).saturating_sub(1).max(0);
    let mut result = Vec::new();
    if anchor == 0 && start_ms.saturating_sub(duration) == 0 && intersects(task, start_ms, end_ms) {
        result.push(0);
    }
    for _ in 0..512 {
        let Some(at) = next_occurrence_validated(task, after, zone)? else {
            return Ok(result);
        };
        if at >= end_ms {
            return Ok(result);
        }
        if intersects(&project(task, at)?, start_ms, end_ms) {
            result.push(at);
        }
        after = at;
    }
    bail!("Khoảng lịch có quá nhiều kỳ chồng nhau. Hãy rút ngắn lịch hẹn hoặc khoảng xem")
}

pub fn display_occurrence<T: TimeZone>(
    task: &PersonalTask,
    date: NaiveDate,
    zone: &T,
) -> Result<Option<i64>> {
    if task.content.repeat == TaskRepeat::Once || task.content.state.terminal() {
        return Ok(task.anchor_ms());
    }
    let (start, end) = day_bounds(date, zone)?;
    if let Some(at) = occurrences(task, start, end, zone)?.first() {
        return Ok(Some(*at));
    }
    next_occurrence(task, start.saturating_sub(1).max(0), zone)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskBucket {
    Overdue,
    Today,
    Tomorrow,
    Upcoming,
    NoDeadline,
}

pub fn bucket<T: TimeZone>(task: &PersonalTask, now_ms: i64, zone: &T) -> Result<TaskBucket> {
    if now_ms < 0 {
        bail!("Thời gian hiện tại không hợp lệ");
    }
    if task.overdue(now_ms) {
        return Ok(TaskBucket::Overdue);
    }
    let Some(time) = (match task.content.kind {
        TaskKind::Work => task.content.due_at_ms,
        TaskKind::Appointment => task.content.start_at_ms,
    }) else {
        return Ok(TaskBucket::NoDeadline);
    };
    let date = zone
        .timestamp_millis_opt(time)
        .single()
        .context("Ngày giờ không hợp lệ")?
        .date_naive();
    let today = zone
        .timestamp_millis_opt(now_ms)
        .single()
        .context("Ngày giờ không hợp lệ")?
        .date_naive();
    if date <= today {
        return Ok(TaskBucket::Today);
    }
    if Some(date) == today.checked_add_days(Days::new(1)) {
        return Ok(TaskBucket::Tomorrow);
    }
    Ok(TaskBucket::Upcoming)
}

/// Half-open calendar interval; an appointment ending at midnight stays on the preceding day.
pub fn intersects(task: &PersonalTask, start_ms: i64, end_ms: i64) -> bool {
    if start_ms < 0 || end_ms <= start_ms {
        return false;
    }
    let c = &task.content;
    match (c.kind, c.start_at_ms, c.due_at_ms) {
        (TaskKind::Appointment, Some(start), Some(end)) => start < end_ms && end > start_ms,
        (TaskKind::Work, _, due) => due.is_some_and(|t| t >= start_ms && t < end_ms),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarView {
    Day,
    Week,
    Month,
}

pub fn visible_dates(selected: NaiveDate, view: CalendarView) -> Result<Vec<NaiveDate>> {
    let (start, count) = match view {
        CalendarView::Day => (selected, 1),
        CalendarView::Week => (
            selected
                .checked_sub_days(Days::new(u64::from(
                    selected.weekday().num_days_from_monday(),
                )))
                .context("Ngày ngoài phạm vi hỗ trợ")?,
            7,
        ),
        CalendarView::Month => {
            let first = selected.with_day(1).context("Ngày ngoài phạm vi hỗ trợ")?;
            (
                first
                    .checked_sub_days(Days::new(u64::from(first.weekday().num_days_from_monday())))
                    .context("Ngày ngoài phạm vi hỗ trợ")?,
                42,
            )
        }
    };
    (0..count)
        .map(|day| {
            start
                .checked_add_days(Days::new(day))
                .context("Ngày ngoài phạm vi hỗ trợ")
        })
        .collect()
}
