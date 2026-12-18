//! Account-bound task reads and edits on the existing blocking worker.
use anyhow::{bail, Context, Result};

use crate::{
    note_image_work::{ImagePermit, ImageWork},
    personal_tasks::{PersonalTask, PersonalTasks, TaskState},
    store::MessageStore,
};

pub fn on_date<T: chrono::TimeZone>(
    task: &PersonalTask,
    date: chrono::NaiveDate,
    zone: &T,
) -> bool {
    use chrono::Days;
    let bounds = date.and_hms_opt(0, 0, 0).and_then(|start| {
        let end = date.checked_add_days(Days::new(1))?.and_hms_opt(0, 0, 0)?;
        Some((
            zone.from_local_datetime(&start)
                .earliest()?
                .timestamp_millis(),
            zone.from_local_datetime(&end)
                .earliest()?
                .timestamp_millis(),
        ))
    });
    bounds.is_some_and(|(start, end)| {
        crate::task_calendar::occurrences(task, start, end, zone)
            .is_ok_and(|items| !items.is_empty())
    })
}

pub fn display_task<T: chrono::TimeZone>(
    task: &PersonalTask,
    date: Option<chrono::NaiveDate>,
    zone: &T,
) -> Result<PersonalTask> {
    let at = match date {
        Some(date) => crate::task_calendar::display_occurrence(task, date, zone)?,
        None => crate::task_calendar::active_occurrence(task, zone)?,
    };
    match at {
        Some(at) => crate::task_calendar::project(task, at),
        None => Ok(task.clone()),
    }
}

pub fn occurrence_rows<T: chrono::TimeZone>(
    tasks: &[PersonalTask],
    filter: &crate::personal_tasks::TaskFilter,
    date: chrono::NaiveDate,
    zone: &T,
) -> Result<Vec<(usize, i64)>> {
    let (start, end) = crate::task_calendar::day_bounds(date, zone)?;
    let mut rows = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        for at in crate::task_calendar::occurrences(task, start, end, zone)? {
            if filter.matches(&crate::task_calendar::project(task, at)?) {
                rows.push((index, at));
            }
        }
    }
    rows.sort_by_key(|(index, at)| (*at, tasks[*index].id));
    Ok(rows)
}

/// Sort indices only; the account snapshot remains intact while filters and dates change.
pub fn visible_indices<T: chrono::TimeZone>(
    tasks: &[PersonalTask],
    filter: &crate::personal_tasks::TaskFilter,
    date: Option<chrono::NaiveDate>,
    now_ms: i64,
    zone: &T,
) -> Vec<usize> {
    let mut indices: Vec<_> = tasks
        .iter()
        .enumerate()
        .filter(|(_, task)| {
            let item = display_task(task, date, zone).ok();
            filter.matches(item.as_ref().unwrap_or(task))
                && date.is_none_or(|date| on_date(task, date, zone))
        })
        .map(|(index, _)| index)
        .collect();
    indices.sort_by_key(|index| {
        let original = &tasks[*index];
        let projected = display_task(original, date, zone).ok();
        let task = projected.as_ref().unwrap_or(original);
        let rank = match crate::task_calendar::bucket(task, now_ms, zone).ok() {
            Some(crate::task_calendar::TaskBucket::Overdue) => 0,
            Some(crate::task_calendar::TaskBucket::Today) => 1,
            Some(crate::task_calendar::TaskBucket::Tomorrow) => 2,
            Some(crate::task_calendar::TaskBucket::Upcoming) => 3,
            _ => 4,
        };
        (
            rank,
            task.content.due_at_ms.or(task.content.start_at_ms),
            std::cmp::Reverse(task.updated_at_ms),
            task.id,
        )
    });
    indices
}

#[derive(Default)]
pub struct TaskWork {
    work: ImageWork,
    sequence: u64,
}

#[derive(Clone)]
pub struct TaskRequest {
    pub account: String,
    pub epoch: u64,
    sequence: u64,
    pub permit: ImagePermit,
}

#[derive(Clone, Debug)]
pub enum TaskJob {
    Cleanup {
        candidates: Vec<crate::personal_notes::NoteAttachment>,
        protected: Vec<crate::personal_notes::NoteAttachment>,
    },
    List,
    Open {
        id: i64,
    },
    Save {
        task: Box<PersonalTask>,
        token: String,
    },
    Complete {
        id: i64,
        revision: i64,
        completed: bool,
    },
    Period {
        id: i64,
        revision: i64,
        at_ms: i64,
        state: Option<TaskState>,
    },
    /// Undo of a quick add: remove the task just created.
    Delete {
        id: i64,
        revision: i64,
    },
}

pub enum TaskReply {
    Cleaned(Vec<crate::personal_notes::NoteAttachment>, Vec<String>),
    Listed(Vec<PersonalTask>),
    Opened(PersonalTask),
    SaveRejected(String),
    Saved(PersonalTask),
    /// The task with this id was removed; its attachments may need cleanup.
    Deleted(i64, Vec<crate::personal_notes::NoteAttachment>),
}

impl TaskWork {
    pub fn cancel(&mut self) {
        self.work.reset();
    }

    pub fn begin(&mut self, account: &str, epoch: u64) -> TaskRequest {
        self.work.reset();
        self.sequence = self.sequence.wrapping_add(1);
        TaskRequest {
            account: account.into(),
            epoch,
            sequence: self.sequence,
            permit: self.work.permit(),
        }
    }

    pub fn accepts(
        &self,
        request: &TaskRequest,
        account: &str,
        epoch: u64,
        logged_in: bool,
        switching: bool,
    ) -> bool {
        logged_in
            && !switching
            && request.account == account
            && request.epoch == epoch
            && request.sequence == self.sequence
            && !request.permit.is_cancelled()
    }
}

impl TaskJob {
    pub fn execute(
        &self,
        store: &MessageStore,
        request: &TaskRequest,
        now_ms: i64,
    ) -> Result<TaskReply> {
        if store
            .backup_account
            .as_deref()
            .is_some_and(|owner| owner != request.account)
        {
            bail!("Dữ liệu công việc thuộc tài khoản khác.");
        }
        if request.permit.is_cancelled() {
            bail!("Đã dừng xử lý công việc.");
        }
        let tasks = PersonalTasks::new(&store.conn, &request.account)?;
        match self {
            Self::Period {
                id,
                revision,
                at_ms,
                state,
            } => {
                let mut task = tasks.load(*id)?.context("Công việc không còn khả dụng")?;
                if task.revision != *revision
                    || task.content.repeat == crate::personal_tasks::TaskRepeat::Once
                    || task.content.state.terminal()
                    || state.is_some_and(|state| !state.terminal())
                    || *at_ms < 0
                    || (if *at_ms == 0 {
                        task.anchor_ms()
                    } else {
                        crate::task_calendar::next_occurrence(
                            &task,
                            at_ms.saturating_sub(1),
                            &chrono::Local,
                        )?
                    }) != Some(*at_ms)
                {
                    bail!("Kỳ lặp đã thay đổi hoặc không hợp lệ. Hãy tải lại");
                }
                task.content.periods.retain(|period| period.at_ms != *at_ms);
                if let Some(state) = state {
                    task.content
                        .periods
                        .push(crate::personal_tasks::TaskPeriod {
                            at_ms: *at_ms,
                            state: *state,
                        });
                }
                if request.permit.is_cancelled() {
                    bail!("Đã dừng lưu công việc");
                }
                Ok(TaskReply::Saved(tasks.save(&task, now_ms)?))
            }
            Self::Cleanup {
                candidates,
                protected,
            } => {
                let notes =
                    crate::personal_notes::PersonalNotes::new(&store.conn, &request.account)?;
                let errors = crate::note_files::NoteFiles::new(
                    &crate::account_manager::accounts_dir(),
                    &request.account,
                )?
                .cleanup_candidates_except(&notes, candidates, protected)?;
                Ok(TaskReply::Cleaned(candidates.clone(), errors))
            }
            Self::Open { id } => Ok(TaskReply::Opened(
                tasks
                    .load(*id)?
                    .context("Công việc không còn khả dụng. Hãy tải lại.")?,
            )),
            Self::Save { task, token } => match (|| -> Result<PersonalTask> {
                if !tasks.operation_committed(token)?
                    && task.content.repeat != crate::personal_tasks::TaskRepeat::Once
                    && task.content.state.terminal()
                {
                    let previous = task.id.map(|id| tasks.load(id)).transpose()?.flatten();
                    if previous.is_none_or(|previous| previous.content.state != task.content.state)
                    {
                        bail!("Chưa hỗ trợ hoàn thành hoặc hủy riêng từng kỳ lặp.");
                    }
                }
                tasks.save_once(task, now_ms, token)
            })() {
                Ok(saved) => Ok(TaskReply::Saved(saved)),
                Err(error) => {
                    if tasks.operation_committed(token)? {
                        return Err(error);
                    }
                    Ok(TaskReply::SaveRejected(error.to_string()))
                }
            },
            Self::Delete { id, revision } => {
                if request.permit.is_cancelled() {
                    bail!("Đã dừng hoàn tác.");
                }
                Ok(TaskReply::Deleted(*id, tasks.delete(*id, *revision)?))
            }
            Self::List => {
                let tasks = tasks.list()?;
                if request.permit.is_cancelled() {
                    bail!("Đã dừng tải công việc.");
                }
                Ok(TaskReply::Listed(tasks))
            }
            Self::Complete {
                id,
                revision,
                completed,
            } => {
                let mut task = tasks
                    .load(*id)?
                    .context("Công việc không còn khả dụng. Hãy tải lại.")?;
                if task.revision != *revision {
                    bail!("Công việc đã thay đổi. Hãy tải lại trước khi đánh dấu.");
                }
                if task.content.state == TaskState::Cancelled {
                    bail!("Công việc đã hủy không thể đánh dấu hoàn thành.");
                }
                if task.content.repeat != crate::personal_tasks::TaskRepeat::Once {
                    bail!("Chưa hỗ trợ đánh dấu hoàn thành riêng từng kỳ lặp.");
                }
                let state = if *completed {
                    TaskState::Completed
                } else {
                    TaskState::Todo
                };
                if task.content.state == state {
                    return Ok(TaskReply::Saved(task));
                }
                task.content.state = state;
                if request.permit.is_cancelled() {
                    bail!("Đã dừng lưu công việc.");
                }
                Ok(TaskReply::Saved(tasks.save(&task, now_ms)?))
            }
        }
    }
}
