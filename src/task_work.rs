//! Account-bound task reads and edits on the existing blocking worker.
use anyhow::{bail, Context, Result};

use crate::{
    note_image_work::{ImagePermit, ImageWork},
    personal_tasks::{PersonalTask, PersonalTasks, TaskKind, TaskPriority, TaskRepeat, TaskState},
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

/// "Nhân bản": a new unsaved task with the same content, labels and related people. It starts
/// over (not done, checklist unticked, no per-period states) and leaves the attachments behind,
/// since their files belong to the original; a conversation one came from is kept as the source.
pub fn duplicate_task(task: &PersonalTask) -> PersonalTask {
    let mut copy = task.clone();
    copy.id = None;
    copy.revision = 0;
    copy.created_at_ms = 0;
    copy.updated_at_ms = 0;
    if copy.content.source.is_none() {
        copy.content.source = task.attachments.iter().find_map(|file| file.source()).cloned();
    }
    copy.attachments.clear();
    copy.content.state = TaskState::Todo;
    copy.content.periods.clear();
    for item in &mut copy.content.checklist {
        item.checked = false;
    }
    let title = task.content.title.trim();
    copy.content.title = if title.is_empty() { "Bản sao".into() } else { format!("{title} (bản sao)") };
    copy
}

/// "Sao chép nội dung": title, description and checklist as plain text for the clipboard.
pub fn task_as_text(task: &PersonalTask) -> String {
    let mut lines = vec![task.content.title.trim().to_owned()];
    let description = task.content.description.trim();
    if !description.is_empty() {
        lines.push(String::new());
        lines.push(description.to_owned());
    }
    let items: Vec<String> = task
        .content
        .checklist
        .iter()
        .filter(|item| !item.text.trim().is_empty())
        .map(|item| format!("{} {}", if item.checked { "[x]" } else { "[ ]" }, item.text.trim()))
        .collect();
    if !items.is_empty() {
        lines.push(String::new());
        lines.extend(items);
    }
    lines.join("\n")
}

/// One change applied from a row menu, the board or the bulk bar, to one or many tasks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskPatch {
    Complete(bool),
    State(TaskState),
    Priority(TaskPriority),
    /// New deadline day (the time of day is kept); `None` removes the deadline.
    Due(Option<chrono::NaiveDate>),
    AddLabel(i64),
    /// Move the start and the deadline by this many days (a timeline bar dragged whole).
    Shift(i64),
    /// New start day of a task (the time of day is kept, 08:00 when it had none).
    Start(chrono::NaiveDate),
    /// Move a task to another section of its list; `None` takes it out of every section.
    Section(Option<i64>),
}

/// Apply `patch` to `task` in `zone`. Refuses what the detail window must do instead: closing
/// or moving a repeating series, and a deadline-free appointment.
pub fn apply_patch<T: chrono::TimeZone>(task: &mut PersonalTask, patch: &TaskPatch, zone: &T) -> Result<()> {
    let repeating = task.content.repeat != TaskRepeat::Once;
    match patch {
        TaskPatch::Complete(done) => {
            if repeating {
                bail!("Việc lặp lại: đánh dấu từng kỳ ngay trên dòng của kỳ đó.");
            }
            if task.content.state == TaskState::Cancelled {
                bail!("Công việc đã hủy không thể đánh dấu hoàn thành.");
            }
            task.content.state = if *done { TaskState::Completed } else { TaskState::Todo };
        }
        TaskPatch::State(state) => {
            if repeating && state.terminal() {
                bail!("Việc lặp lại: hoàn thành hoặc hủy từng kỳ ngay trên dòng của kỳ đó.");
            }
            task.content.state = *state;
        }
        TaskPatch::Priority(priority) => task.content.priority = *priority,
        TaskPatch::Section(section) => {
            if section.is_some() && task.content.list_id.is_none() {
                bail!("Công việc chưa thuộc danh sách nào nên không xếp vào mục được.");
            }
            task.content.section_id = *section;
        }
        TaskPatch::AddLabel(label) => {
            if !task.label_ids.contains(label) {
                task.label_ids.push(*label);
            }
        }
        TaskPatch::Shift(days) => {
            if repeating {
                bail!("Việc lặp lại: đổi lịch trong cửa sổ chi tiết.");
            }
            let shift = |at: i64| -> Result<i64> {
                let local = zone.timestamp_millis_opt(at).single().map(|t| t.naive_local()).context("Ngày giờ không hợp lệ")?;
                let moved = local.checked_add_signed(chrono::Duration::days(*days)).context("Ngày giờ không hợp lệ")?;
                zone.from_local_datetime(&moved).earliest().map(|t| t.timestamp_millis()).context("Ngày giờ không hợp lệ")
            };
            task.content.start_at_ms = task.content.start_at_ms.map(shift).transpose()?;
            task.content.due_at_ms = task.content.due_at_ms.map(shift).transpose()?;
        }
        TaskPatch::Start(day) => {
            if repeating || task.content.kind == TaskKind::Appointment {
                bail!("Đổi giờ bắt đầu của lịch hẹn hoặc việc lặp lại trong cửa sổ chi tiết.");
            }
            let local = |at: i64| zone.timestamp_millis_opt(at).single().map(|t| t.naive_local());
            let time = task.content.start_at_ms.and_then(local).map(|start| start.time()).unwrap_or_else(|| chrono::NaiveTime::from_hms_opt(8, 0, 0).unwrap_or(chrono::NaiveTime::MIN));
            let start = zone.from_local_datetime(&day.and_time(time)).earliest().map(|t| t.timestamp_millis()).context("Ngày giờ không hợp lệ")?;
            if task.content.due_at_ms.is_some_and(|due| start > due) {
                bail!("Ngày bắt đầu không được sau hạn hoàn thành.");
            }
            task.content.start_at_ms = Some(start);
        }
        TaskPatch::Due(day) => {
            if repeating {
                bail!("Việc lặp lại: đổi lịch trong cửa sổ chi tiết.");
            }
            let local = |at: i64| zone.timestamp_millis_opt(at).single().map(|t| t.naive_local());
            let to_ms = |at: chrono::NaiveDateTime| {
                zone.from_local_datetime(&at).earliest().map(|t| t.timestamp_millis()).context("Ngày giờ không hợp lệ")
            };
            match (task.content.kind, day) {
                (TaskKind::Appointment, None) => bail!("Lịch hẹn cần có thời gian, không bỏ hạn được."),
                (TaskKind::Appointment, Some(day)) => {
                    let start = task.content.start_at_ms.and_then(local).context("Lịch hẹn chưa có giờ bắt đầu.")?;
                    let shift = *day - start.date();
                    task.content.start_at_ms = Some(to_ms(start + shift)?);
                    if let Some(end) = task.content.due_at_ms.and_then(local) {
                        task.content.due_at_ms = Some(to_ms(end + shift)?);
                    }
                }
                (TaskKind::Work, None) => task.content.due_at_ms = None,
                (TaskKind::Work, Some(day)) => {
                    let time = task
                        .content
                        .due_at_ms
                        .and_then(local)
                        .map(|due| due.time())
                        .unwrap_or_else(|| chrono::NaiveTime::from_hms_opt(17, 0, 0).unwrap_or(chrono::NaiveTime::MIN));
                    let due = to_ms(day.and_time(time))?;
                    if task.content.start_at_ms.is_some_and(|start| start > due) {
                        task.content.start_at_ms = None;
                    }
                    task.content.due_at_ms = Some(due);
                }
            }
        }
    }
    task.validate()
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
    /// One change to every listed `(id, revision)`; a task that cannot take it is skipped.
    Patch {
        targets: Vec<(i64, i64)>,
        patch: TaskPatch,
    },
    /// Undo of a quick add: remove the task just created.
    Delete {
        id: i64,
        revision: i64,
    },
    /// "Xóa công việc": remove every listed `(id, revision)`; a task that changed is skipped.
    Remove {
        targets: Vec<(i64, i64)>,
    },
    /// Task lists and sections of the account (left column, "Danh sách · Mục").
    Lists,
    /// One change to the lists or sections; replies with the new catalog.
    ListOp(ListOp),
    /// Comments and activity of one task ("Bình luận", "Hoạt động").
    Events {
        id: i64,
    },
    /// Add a comment to a task.
    Comment {
        id: i64,
        text: String,
    },
    /// Remove one of a task's comments.
    DeleteComment {
        id: i64,
        event: i64,
    },
}

/// A change to task lists or sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListOp {
    CreateList { name: String, color: [u8; 3] },
    RenameList { id: i64, name: String },
    ColorList { id: i64, color: [u8; 3] },
    ArchiveList { id: i64, archived: bool },
    /// Delete a list; its tasks move to `move_to` or out of every list.
    DeleteList { id: i64, move_to: Option<i64> },
    CreateSection { list: i64, name: String },
    RenameSection { id: i64, name: String },
    /// Move a section before another one of its list (or to the end).
    MoveSection { id: i64, before: Option<i64> },
    /// Delete a section; its tasks stay in the list without one.
    DeleteSection { id: i64 },
    /// Save the current filter, grouping, sort and columns under a name.
    SaveView { name: String, payload: String },
    RenameView { id: i64, name: String },
    DeleteView { id: i64 },
}

impl ListOp {
    /// Whether the change moved tasks, so the task list must be read again.
    pub fn moves_tasks(&self) -> bool {
        matches!(self, Self::DeleteList { .. } | Self::DeleteSection { .. })
    }
}

pub enum TaskReply {
    Cleaned(Vec<crate::personal_notes::NoteAttachment>, Vec<String>),
    Listed(Vec<PersonalTask>),
    Opened(PersonalTask),
    SaveRejected(String),
    Saved(PersonalTask),
    /// Tasks a [`TaskJob::Patch`] stored, and why the others were left as they were.
    Patched {
        saved: Vec<PersonalTask>,
        skipped: Vec<String>,
    },
    /// The task with this id was removed; its attachments may need cleanup.
    Deleted(i64, Vec<crate::personal_notes::NoteAttachment>),
    /// Tasks a [`TaskJob::Remove`] deleted, their attachments to clean up, and why the others
    /// were kept.
    Removed {
        deleted: Vec<i64>,
        files: Vec<crate::personal_notes::NoteAttachment>,
        skipped: Vec<String>,
    },
    /// Lists and sections; `created` is the list or section a [`ListOp`] just made.
    Catalog {
        lists: Vec<crate::task_lists::TaskList>,
        sections: Vec<crate::task_lists::TaskSection>,
        created: Option<i64>,
        moved_tasks: bool,
        views: Vec<crate::task_lists::TaskView>,
    },
    /// Comments and activity of task `id`, newest first.
    Events(i64, Vec<crate::task_lists::TaskEvent>),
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
            Self::Patch { targets, patch } => {
                let mut saved = Vec::new();
                let mut skipped = Vec::new();
                for (id, revision) in targets {
                    if request.permit.is_cancelled() {
                        bail!("Đã dừng lưu công việc.");
                    }
                    let outcome = (|| -> Result<PersonalTask> {
                        let mut task = tasks.load(*id)?.context("Công việc không còn khả dụng.")?;
                        if task.revision != *revision {
                            bail!("“{}” đã thay đổi. Hãy tải lại.", task.content.title);
                        }
                        let before = task.clone();
                        apply_patch(&mut task, patch, &chrono::Local)
                            .with_context(|| format!("“{}”", task.content.title))?;
                        if task == before {
                            return Ok(task);
                        }
                        tasks.save(&task, now_ms)
                    })();
                    match outcome {
                        Ok(task) => saved.push(task),
                        Err(error) => skipped.push(format!("{error:#}")),
                    }
                }
                Ok(TaskReply::Patched { saved, skipped })
            }
            Self::Delete { id, revision } => {
                if request.permit.is_cancelled() {
                    bail!("Đã dừng hoàn tác.");
                }
                Ok(TaskReply::Deleted(*id, tasks.delete(*id, *revision)?))
            }
            Self::Remove { targets } => {
                let mut deleted = Vec::new();
                let mut files = Vec::new();
                let mut skipped = Vec::new();
                for (id, revision) in targets {
                    if request.permit.is_cancelled() {
                        bail!("Đã dừng xóa công việc.");
                    }
                    let outcome = (|| -> Result<Vec<crate::personal_notes::NoteAttachment>> {
                        let task = tasks.load(*id)?.context("Công việc không còn khả dụng.")?;
                        if task.revision != *revision {
                            bail!("“{}” đã thay đổi. Hãy tải lại.", task.content.title);
                        }
                        tasks.delete(*id, *revision).with_context(|| format!("“{}”", task.content.title))
                    })();
                    match outcome {
                        Ok(removed) => {
                            deleted.push(*id);
                            files.extend(removed);
                        }
                        Err(error) => skipped.push(format!("{error:#}")),
                    }
                }
                Ok(TaskReply::Removed { deleted, files, skipped })
            }
            Self::Lists => {
                let lists = crate::task_lists::TaskLists::new(&store.conn, &request.account)?;
                Ok(TaskReply::Catalog { lists: lists.lists()?, sections: lists.sections()?, created: None, moved_tasks: false, views: lists.views()? })
            }
            Self::ListOp(op) => {
                let lists = crate::task_lists::TaskLists::new(&store.conn, &request.account)?;
                if request.permit.is_cancelled() {
                    bail!("Đã dừng lưu danh sách công việc.");
                }
                let created = match op {
                    ListOp::CreateList { name, color } => Some(lists.create_list(name, *color, now_ms)?.id),
                    ListOp::RenameList { id, name } => lists.rename_list(*id, name).map(|()| None)?,
                    ListOp::ColorList { id, color } => lists.set_list_color(*id, *color).map(|()| None)?,
                    ListOp::ArchiveList { id, archived } => lists.set_list_archived(*id, *archived).map(|()| None)?,
                    ListOp::DeleteList { id, move_to } => lists.delete_list(*id, *move_to, now_ms).map(|_| None)?,
                    ListOp::CreateSection { list, name } => Some(lists.create_section(*list, name)?.id),
                    ListOp::RenameSection { id, name } => lists.rename_section(*id, name).map(|()| None)?,
                    ListOp::MoveSection { id, before } => lists.move_section(*id, *before).map(|()| None)?,
                    ListOp::DeleteSection { id } => lists.delete_section(*id, now_ms).map(|_| None)?,
                    ListOp::SaveView { name, payload } => Some(lists.save_view(name, payload)?.id),
                    ListOp::RenameView { id, name } => lists.rename_view(*id, name).map(|()| None)?,
                    ListOp::DeleteView { id } => lists.delete_view(*id).map(|()| None)?,
                };
                Ok(TaskReply::Catalog { lists: lists.lists()?, sections: lists.sections()?, created, moved_tasks: op.moves_tasks(), views: lists.views()? })
            }
            Self::Events { id } => {
                let lists = crate::task_lists::TaskLists::new(&store.conn, &request.account)?;
                Ok(TaskReply::Events(*id, lists.events(*id)?))
            }
            Self::Comment { id, text } => {
                let lists = crate::task_lists::TaskLists::new(&store.conn, &request.account)?;
                lists.add_comment(*id, text, now_ms)?;
                Ok(TaskReply::Events(*id, lists.events(*id)?))
            }
            Self::DeleteComment { id, event } => {
                let lists = crate::task_lists::TaskLists::new(&store.conn, &request.account)?;
                lists.delete_comment(*event)?;
                Ok(TaskReply::Events(*id, lists.events(*id)?))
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
