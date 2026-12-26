//! What the Tasks page shows: the open list or "Việc của tôi" entry, filters, grouping, sorting,
//! columns and saved views.

use std::collections::BTreeSet;

use chrono::{Days, Local, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::labels::Label;
use crate::personal_tasks::{TaskFilter, TaskPriority, TaskState};
use crate::task_calendar::CalendarView;
use crate::task_lists::{TaskList, TaskView};
use crate::task_work::TaskPatch;
use crate::ui_core::task_board::{QuickView, TaskColumns, TaskGrouping, TaskSort, TimelineScale, TimelineSpan};

/// Page layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageView {
    #[default]
    List,
    Board,
    Calendar,
    Timeline,
}

impl PageView {
    /// The layouts in the order of their tabs, which is also how saved views number them.
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::List, "Danh sách"),
        (Self::Board, "Bảng"),
        (Self::Calendar, "Lịch"),
        (Self::Timeline, "Dòng thời gian"),
    ];
}

/// One row of the list: the task (series) and the occurrence it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowKey {
    pub id: i64,
    pub at: Option<i64>,
}

/// Which part of a timeline bar is dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarPart {
    Whole,
    Start,
    End,
}

/// A timeline bar being dragged and how far, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineDrag {
    pub id: i64,
    pub part: BarPart,
    pub dx: f32,
}

impl TimelineDrag {
    /// How many days the drag moves the bar.
    pub fn days(&self, day_width: f32) -> i64 {
        (self.dx / day_width).round() as i64
    }
}

/// The change behind dragging `part` of a bar by `days`.
pub fn bar_patch(part: BarPart, span: Option<TimelineSpan>, days: i64) -> Option<TaskPatch> {
    if days == 0 {
        return None;
    }
    let moved = chrono::Duration::days(days);
    match (part, span) {
        (BarPart::Whole, _) => Some(TaskPatch::Shift(days)),
        (BarPart::Start, Some(span)) => Some(TaskPatch::Start(span.start + moved)),
        (BarPart::End, Some(span)) => Some(TaskPatch::Due(Some(span.end + moved))),
        _ => None,
    }
}

/// The "Gửi vào hội thoại" picker: the message to fill in and the search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendPick {
    pub text: String,
    pub query: String,
}

/// A name being typed: for a new thing (`None`) or the one being renamed.
pub type NameBox = Option<(Option<i64>, String)>;

/// A saved view as stored: indexes into the choice lists, so renaming a choice keeps it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ViewPayload {
    quick: usize,
    list: Option<i64>,
    grouping: usize,
    sort: usize,
    page: u8,
    columns: [bool; 5],
    /// Bắt đầu, Nhắc, Địa điểm (views saved before these columns existed have none).
    #[serde(default)]
    more_columns: [bool; 3],
    states: Vec<TaskState>,
    priorities: Vec<TaskPriority>,
    labels: Vec<i64>,
    thread: Option<String>,
    query: String,
}

fn position<T: PartialEq, N>(all: &[(T, N)], value: &T) -> usize {
    all.iter().position(|(other, _)| other == value).unwrap_or(0)
}

/// State of the page besides the tasks themselves.
pub struct TasksView {
    pub filter: TaskFilter,
    /// Search for the conversation to filter by.
    pub thread_query: String,
    pub page_view: PageView,
    pub calendar: CalendarView,
    /// Day chosen in the calendar.
    pub selected: NaiveDate,
    /// The list shows only that day.
    pub date_only: bool,
    pub page: usize,
    /// The "Việc của tôi" entry; [`Self::scope`] takes its place while a task list is open.
    pub quick: QuickView,
    pub scope: Option<i64>,
    pub grouping: TaskGrouping,
    pub sort: TaskSort,
    pub done_open: bool,
    /// Row the keyboard is on, and whether to scroll to it.
    pub cursor: Option<RowKey>,
    pub scroll_cursor: bool,
    /// Rows of the list page as last shown, for the keyboard and "Chọn cả trang".
    pub visible_keys: Vec<RowKey>,
    /// Put the cursor in the search field.
    pub focus_search: bool,
    /// Tasks ticked for the bulk bar.
    pub picked: BTreeSet<i64>,
    /// The left column is open.
    pub nav_open: bool,
    pub columns: TaskColumns,
    /// Account whose stored column widths are in [`Self::columns`].
    widths_for: Option<String>,
    /// Rows per "Việc của tôi" entry, in `QuickView::ALL` order.
    pub counts: [usize; 7],
    pub list_name: NameBox,
    pub section_name: NameBox,
    pub view_name: NameBox,
    /// The list "Xóa danh sách…" asks about.
    pub delete_list: Option<i64>,
    pub show_archived: bool,
    /// Parents whose subtasks are folded away.
    pub folded: BTreeSet<i64>,
    /// The saved view last applied.
    pub active_view: Option<i64>,
    pub timeline_scale: TimelineScale,
    /// First day of the timeline; `None` follows today.
    pub timeline_first: Option<NaiveDate>,
    pub timeline_drag: Option<TimelineDrag>,
    pub send: Option<SendPick>,
}

impl Default for TasksView {
    fn default() -> Self {
        Self {
            filter: TaskFilter::default(),
            thread_query: String::new(),
            page_view: PageView::List,
            calendar: CalendarView::Month,
            selected: Local::now().date_naive(),
            date_only: false,
            page: 0,
            quick: QuickView::All,
            scope: None,
            grouping: TaskGrouping::Deadline,
            sort: TaskSort::Deadline,
            done_open: false,
            cursor: None,
            scroll_cursor: false,
            visible_keys: Vec::new(),
            focus_search: false,
            picked: BTreeSet::new(),
            nav_open: true,
            columns: TaskColumns::default(),
            widths_for: None,
            counts: [0; 7],
            list_name: None,
            section_name: None,
            view_name: None,
            delete_list: None,
            show_archived: false,
            folded: BTreeSet::new(),
            active_view: None,
            timeline_scale: TimelineScale::Day,
            timeline_first: None,
            timeline_drag: None,
            send: None,
        }
    }
}

impl TasksView {
    /// The account changes: forget what names its tasks, and keep how the page looks.
    pub fn leave_account(&mut self) {
        *self = Self {
            page_view: self.page_view,
            calendar: self.calendar,
            grouping: self.grouping,
            sort: self.sort,
            done_open: self.done_open,
            nav_open: self.nav_open,
            columns: self.columns,
            widths_for: self.widths_for.take(),
            show_archived: self.show_archived,
            timeline_scale: self.timeline_scale,
            timeline_first: self.timeline_first,
            ..Self::default()
        };
    }

    /// "Nhóm theo" in effect: "Mục" only applies while a task list is open.
    pub fn effective_grouping(&self) -> TaskGrouping {
        if self.grouping == TaskGrouping::Section && self.scope.is_none() {
            TaskGrouping::Deadline
        } else {
            self.grouping
        }
    }

    /// The entry that narrows the rows: none while a task list is open.
    pub fn effective_quick(&self) -> QuickView {
        if self.scope.is_some() {
            QuickView::All
        } else {
            self.quick
        }
    }

    /// Open task list `id`, grouped by its sections.
    pub fn open_list(&mut self, id: i64) {
        self.scope = Some(id);
        self.grouping = TaskGrouping::Section;
        self.page = 0;
        self.cursor = None;
        self.section_name = None;
    }

    /// Open an entry of "Việc của tôi".
    pub fn open_quick(&mut self, quick: QuickView) {
        self.quick = quick;
        self.scope = None;
        if self.grouping == TaskGrouping::Section {
            self.grouping = TaskGrouping::Deadline;
        }
        self.page = 0;
        self.cursor = None;
    }

    /// Use the column widths stored for `account`. Returns early when they are in use.
    pub fn use_widths(&mut self, account: &str, saved: Option<&Vec<u16>>) {
        if self.widths_for.as_deref() == Some(account) {
            return;
        }
        self.widths_for = Some(account.to_owned());
        self.columns.widths = TaskColumns::default().widths;
        if let Some(saved) = saved {
            self.columns.restore_widths(saved);
        }
    }

    /// Move the calendar one day, week or month.
    pub fn shift_date(&mut self, forward: bool) {
        let days = |count| {
            let days = Days::new(count);
            if forward {
                self.selected.checked_add_days(days)
            } else {
                self.selected.checked_sub_days(days)
            }
        };
        let next = match self.calendar {
            CalendarView::Day => days(1),
            CalendarView::Week => days(7),
            CalendarView::Month if forward => self.selected.checked_add_months(Months::new(1)),
            CalendarView::Month => self.selected.checked_sub_months(Months::new(1)),
        };
        if let Some(date) = next {
            self.selected = date;
            self.page = 0;
        }
    }

    /// Move the timeline about one screen.
    pub fn shift_timeline(&mut self, forward: bool, today: NaiveDate) {
        let days = match self.timeline_scale {
            TimelineScale::Day => 7,
            TimelineScale::Week => 28,
            TimelineScale::Month => 90,
        };
        let step = chrono::Duration::days(if forward { days } else { -days });
        self.timeline_first = Some(self.timeline_first.unwrap_or(today) + step);
    }

    /// How many filters are on, without the search.
    pub fn active_filters(&self) -> usize {
        let filter = &self.filter;
        usize::from(!filter.states.is_empty())
            + usize::from(!filter.priorities.is_empty())
            + usize::from(!filter.labels.is_empty())
            + usize::from(filter.thread_id.is_some())
    }

    /// Stop asking for labels that are gone from `catalog`.
    pub fn keep_labels(&mut self, catalog: &[Label]) {
        self.filter.labels.retain(|id| catalog.iter().any(|label| label.id == *id));
    }

    pub fn toggle_picked(&mut self, id: i64) {
        if !self.picked.remove(&id) {
            self.picked.insert(id);
        }
    }

    pub fn toggle_folded(&mut self, id: i64) {
        if !self.folded.remove(&id) {
            self.folded.insert(id);
        }
    }

    /// Filter, grouping, sorting, columns and layout as the payload of a saved view.
    pub fn payload(&self) -> String {
        let columns = &self.columns;
        let payload = ViewPayload {
            quick: position(&QuickView::ALL, &self.quick),
            list: self.scope,
            grouping: position(&TaskGrouping::ALL, &self.grouping),
            sort: position(&TaskSort::ALL, &self.sort),
            page: position(&PageView::ALL, &self.page_view) as u8,
            columns: [columns.related, columns.due, columns.priority, columns.state, columns.labels],
            more_columns: [columns.start, columns.remind, columns.location],
            states: self.filter.states.clone(),
            priorities: self.filter.priorities.clone(),
            labels: self.filter.labels.clone(),
            thread: self.filter.thread_id.clone(),
            query: self.filter.query.clone(),
        };
        serde_json::to_string(&payload).unwrap_or_default()
    }

    /// Put a saved view back; a list that is not in `lists` falls back to "Việc của tôi".
    ///
    /// # Errors
    /// What the user is told when the view cannot be read.
    pub fn apply(&mut self, view: &TaskView, lists: &[TaskList]) -> Result<(), &'static str> {
        let payload: ViewPayload =
            serde_json::from_str(&view.payload).map_err(|_| "Không đọc được bộ lọc này. Hãy lưu lại.")?;
        self.quick = QuickView::ALL.get(payload.quick).map_or(QuickView::All, |(view, _)| *view);
        self.scope = payload.list.filter(|id| lists.iter().any(|list| list.id == *id));
        self.grouping =
            TaskGrouping::ALL.get(payload.grouping).map_or(TaskGrouping::Deadline, |(grouping, _)| *grouping);
        self.grouping = self.effective_grouping();
        self.sort = TaskSort::ALL.get(payload.sort).map_or(TaskSort::Deadline, |(sort, _)| *sort);
        self.page_view = PageView::ALL.get(usize::from(payload.page)).map_or(PageView::List, |(view, _)| *view);
        let [related, due, priority, state, labels] = payload.columns;
        let [start, remind, location] = payload.more_columns;
        let widths = self.columns.widths;
        self.columns = TaskColumns { related, due, priority, state, labels, start, remind, location, widths };
        self.filter = TaskFilter {
            query: payload.query,
            states: payload.states,
            priorities: payload.priorities,
            labels: payload.labels,
            thread_id: payload.thread,
        };
        self.active_view = Some(view.id);
        self.page = 0;
        self.cursor = None;
        Ok(())
    }
}
