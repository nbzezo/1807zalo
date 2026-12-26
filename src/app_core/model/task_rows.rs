//! The tasks as rows of the list, cards of the board and bars of the timeline.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use chrono::Local;

use super::task_view::{RowKey, TasksView};
use crate::chat::Thread;
use crate::labels::Label;
use crate::personal_tasks::{PersonalTask, TaskRepeat, TaskState};
use crate::task_calendar::{active_occurrence, project};
use crate::task_lists::TaskSection;
use crate::task_work::{occurrence_rows, visible_indices, TaskJob};
use crate::ui_core::task_board::{
    board_column, compare_groups, compare_tasks, deadline_group, group_key, section_key, timeline_span, GroupKey,
    QuickView, TaskGroup, TaskGrouping, TaskSort, TimelineSpan, BOARD_COLUMNS,
};

/// A task as shown: its index, the occurrence of a repeating one and that occurrence's task.
#[derive(Clone, Debug)]
pub struct Shown {
    pub index: usize,
    pub at: Option<i64>,
    projected: Option<PersonalTask>,
    pub deadline: TaskGroup,
    from_message: bool,
}

impl Shown {
    /// Task `index` of `tasks`, or its occurrence `at`.
    pub fn new(tasks: &[PersonalTask], index: usize, at: Option<i64>, now: i64) -> Self {
        let projected = at.and_then(|at| project(&tasks[index], at).ok());
        let deadline = deadline_group(projected.as_ref().unwrap_or(&tasks[index]), now, &Local);
        Self { index, at, projected, deadline, from_message: tasks[index].content.source.is_some() }
    }

    /// The occurrence, or the task itself when it does not repeat.
    pub fn task<'a>(&'a self, tasks: &'a [PersonalTask]) -> &'a PersonalTask {
        self.projected.as_ref().unwrap_or(&tasks[self.index])
    }

    /// Made from a message ("Từ tin nhắn").
    pub fn is_from_message(&self) -> bool {
        self.from_message
    }

    fn key(&self, tasks: &[PersonalTask]) -> Option<RowKey> {
        tasks[self.index].id.map(|id| RowKey { id, at: self.at })
    }
}

/// One row of the list with the group it is listed under.
#[derive(Clone, Debug)]
pub struct TaskRow {
    pub shown: Shown,
    pub key: GroupKey,
}

impl TaskRow {
    pub fn is_done(&self) -> bool {
        self.key.group == Some(TaskGroup::Done)
    }
}

/// The rows of the list, before they are split into pages.
#[derive(Default)]
pub struct ListRows {
    pub rows: Vec<TaskRow>,
    /// Subtasks to show under each parent.
    pub children: HashMap<i64, Vec<TaskRow>>,
    /// Subtasks are nested; otherwise each is a row of its own.
    pub nest: bool,
    /// Sections of the open list, when the rows are grouped by them.
    pub sections: Option<Vec<(i64, String)>>,
    /// Finished rows, also while "Đã xong" is closed and leaves them out.
    pub done_count: usize,
    pub done_open: bool,
}

/// Every task the filter keeps, with the active occurrence of repeating ones.
pub fn shown_tasks(tasks: &[PersonalTask], view: &TasksView, now: i64) -> Vec<Shown> {
    visible_indices(tasks, &view.filter, None, now, &Local)
        .into_iter()
        .map(|index| Shown::new(tasks, index, active_occurrence(&tasks[index], &Local).ok().flatten(), now))
        .collect()
}

/// Of those, the ones in the open task list or "Việc của tôi" entry.
pub fn tasks_in_view(tasks: &[PersonalTask], view: &TasksView, now: i64) -> Vec<Shown> {
    let mut shown = shown_tasks(tasks, view, now);
    shown.retain(|row| in_scope(tasks, view, row) && in_quick(view.effective_quick(), row));
    shown
}

fn in_scope(tasks: &[PersonalTask], view: &TasksView, row: &Shown) -> bool {
    view.scope.is_none_or(|list| tasks[row.index].content.list_id == Some(list))
}

fn in_quick(quick: QuickView, row: &Shown) -> bool {
    quick.matches(row.deadline, row.from_message)
}

/// Split `rows` into top rows and the subtasks of each listed parent; a subtask whose parent is
/// not listed stays a top row.
fn nest_subtasks(tasks: &[PersonalTask], rows: Vec<TaskRow>) -> (Vec<TaskRow>, HashMap<i64, Vec<TaskRow>>) {
    let listed: HashSet<i64> = rows.iter().filter_map(|row| tasks[row.shown.index].id).collect();
    let mut children: HashMap<i64, Vec<TaskRow>> = HashMap::new();
    let mut top = Vec::with_capacity(rows.len());
    for row in rows {
        match tasks[row.shown.index].content.parent_id.filter(|parent| listed.contains(parent)) {
            Some(parent) => children.entry(parent).or_default().push(row),
            None => top.push(row),
        }
    }
    (top, children)
}

/// Done and total subtasks of task `id` (cancelled ones count as done).
pub fn subtask_progress(tasks: &[PersonalTask], id: i64) -> Option<(usize, usize)> {
    let kids = tasks.iter().filter(|task| task.content.parent_id == Some(id));
    let (done, total) =
        kids.fold((0, 0), |(done, total), task| (done + usize::from(task.content.state.terminal()), total + 1));
    (total > 0).then_some((done, total))
}

impl ListRows {
    /// The rows of the list, grouped and sorted.
    ///
    /// # Errors
    /// The chosen day is out of range.
    pub fn build(
        tasks: &[PersonalTask],
        sections: &[TaskSection],
        view: &TasksView,
        labels: &[Label],
        threads: &[Thread],
        now: i64,
    ) -> Result<Self, String> {
        let shown = if view.date_only {
            let rows =
                occurrence_rows(tasks, &view.filter, view.selected, &Local).map_err(|error| error.to_string())?;
            rows.into_iter().map(|(index, at)| Shown::new(tasks, index, Some(at), now)).collect()
        } else {
            shown_tasks(tasks, view, now)
        };
        let grouping = view.effective_grouping();
        let quick = view.effective_quick();
        let sections: Option<Vec<(i64, String)>> =
            view.scope.filter(|_| grouping == TaskGrouping::Section).map(|list| {
                sections
                    .iter()
                    .filter(|section| section.list_id == list)
                    .map(|section| (section.id, section.name.clone()))
                    .collect()
            });
        let thread_name = |id: &str| threads.iter().find(|thread| thread.id == id).map(|thread| thread.name.clone());
        let mut rows: Vec<TaskRow> = shown
            .into_iter()
            .filter(|row| in_scope(tasks, view, row) && in_quick(quick, row))
            .map(|shown| {
                let mut key = group_key(shown.task(tasks), grouping, now, &Local, labels, &thread_name);
                if let Some(sections) = sections.as_ref().filter(|_| key.group != Some(TaskGroup::Done)) {
                    key = section_key(tasks[shown.index].content.section_id, sections);
                }
                TaskRow { shown, key }
            })
            .collect();
        rows.sort_by(|a, b| {
            compare_groups(&a.key, &b.key)
                .then_with(|| compare_tasks(a.shown.task(tasks), b.shown.task(tasks), view.sort))
        });
        let nest = quick == QuickView::All;
        let (mut rows, children) = if nest { nest_subtasks(tasks, rows) } else { (rows, HashMap::new()) };
        let done_count = rows.iter().filter(|row| row.is_done()).count();
        let done_open = view.done_open || quick == QuickView::Done;
        rows.retain(|row| done_open || !row.is_done());
        Ok(Self { rows, children, nest, sections, done_count, done_open })
    }

    /// Keys of the rows of page `range` with their unfolded subtasks, as the keyboard steps.
    pub fn keys(&self, tasks: &[PersonalTask], range: Range<usize>, view: &TasksView) -> Vec<RowKey> {
        self.rows[range]
            .iter()
            .flat_map(|row| {
                let id = tasks[row.shown.index].id.filter(|id| !view.folded.contains(id));
                let kids = id.and_then(|id| self.children.get(&id));
                std::iter::once(row).chain(kids.into_iter().flatten())
            })
            .filter_map(|row| row.shown.key(tasks))
            .collect()
    }
}

/// The board: each column's state and name with its cards, by deadline.
pub fn board(tasks: &[PersonalTask], view: &TasksView, now: i64) -> Vec<(TaskState, &'static str, Vec<Shown>)> {
    let cards = tasks_in_view(tasks, view, now);
    let column = |(state, name)| {
        let mut column: Vec<Shown> =
            cards.iter().filter(|card| board_column(card.task(tasks).content.state) == state).cloned().collect();
        column.sort_by(|a, b| compare_tasks(a.task(tasks), b.task(tasks), TaskSort::Deadline));
        (state, name, column)
    };
    BOARD_COLUMNS.into_iter().map(column).collect()
}

/// Rows of the timeline: indices of the tasks with the days they cover, the ones without a day
/// last.
pub fn timeline(
    tasks: &[PersonalTask],
    sections: &[TaskSection],
    view: &TasksView,
    now: i64,
) -> Vec<(usize, Option<TimelineSpan>)> {
    let mut rows: Vec<(usize, Option<TimelineSpan>)> = tasks_in_view(tasks, view, now)
        .into_iter()
        .filter(|row| tasks[row.index].content.state != TaskState::Cancelled)
        .map(|row| (row.index, timeline_span(&tasks[row.index], &Local)))
        .collect();
    let section_rank = |task: &PersonalTask| {
        let at = task.content.section_id.and_then(|id| sections.iter().position(|section| section.id == id));
        at.map_or(0, |at| at + 1)
    };
    rows.sort_by_cached_key(|(index, span)| {
        let task = &tasks[*index];
        (span.is_none(), section_rank(task), span.map(|span| span.start), task.content.title.to_lowercase())
    });
    rows
}

/// Job for ticking (or unticking) a row: the occurrence of a repeating task, else the task.
/// `None` for a cancelled task or a repeating one listed without an occurrence.
pub fn completion_job(series: &PersonalTask, at_ms: Option<i64>, completed: bool) -> Option<TaskJob> {
    let (id, revision) = (series.id?, series.revision);
    if series.content.state == TaskState::Cancelled {
        return None;
    }
    if series.content.repeat == TaskRepeat::Once {
        return Some(TaskJob::Complete { id, revision, completed });
    }
    Some(TaskJob::Period { id, revision, at_ms: at_ms?, state: completed.then_some(TaskState::Completed) })
}
