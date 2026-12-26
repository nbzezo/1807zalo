//! How the Tasks page arranges rows: deadline groups (with "Sau 7 ngày" and a collapsed
//! "Đã xong"), the "Nhóm theo" and "Sắp xếp" choices, the relative deadline word
//! ("Quá hạn 2 ngày", "Còn 3 ngày"), board columns, keyboard row stepping and reminder snooze
//! times. Pure chrono code with no UI framework dependency, so the regression suite can check it.

use std::cmp::Ordering;

use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

use crate::labels::Label;
use crate::personal_tasks::{PersonalTask, TaskKind, TaskPriority, TaskState};
use crate::task_calendar::TaskBucket;

/// Deadline group of a row in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TaskGroup {
    Overdue,
    Today,
    Tomorrow,
    /// Two to seven days ahead.
    ThisWeek,
    /// More than seven days ahead.
    Later,
    NoDeadline,
    /// Completed or cancelled, shown last and collapsed.
    Done,
}

impl TaskGroup {
    pub fn name(self) -> &'static str {
        match self {
            TaskGroup::Overdue => "Quá hạn",
            TaskGroup::Today => "Hôm nay",
            TaskGroup::Tomorrow => "Ngày mai",
            TaskGroup::ThisWeek => "Sắp tới",
            TaskGroup::Later => "Sau 7 ngày",
            TaskGroup::NoDeadline => "Chưa có hạn",
            TaskGroup::Done => "Đã xong",
        }
    }

    /// Date a "Thêm công việc" box in this group fills in.
    pub fn quick_date(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            TaskGroup::Today => Some(today),
            TaskGroup::Tomorrow => today.succ_opt(),
            _ => None,
        }
    }

    /// Groups that end in a "Thêm công việc" box.
    pub fn takes_quick_add(self) -> bool {
        !matches!(self, TaskGroup::Overdue | TaskGroup::Done)
    }
}

/// Deadline group of `task` (an occurrence already projected) at `now_ms`.
pub fn deadline_group<T: TimeZone>(task: &PersonalTask, now_ms: i64, zone: &T) -> TaskGroup {
    if task.content.state.terminal() {
        return TaskGroup::Done;
    }
    match crate::task_calendar::bucket(task, now_ms, zone) {
        Ok(TaskBucket::Overdue) => TaskGroup::Overdue,
        Ok(TaskBucket::Today) => TaskGroup::Today,
        Ok(TaskBucket::Tomorrow) => TaskGroup::Tomorrow,
        Ok(TaskBucket::Upcoming) => {
            let date = |at: i64| zone.timestamp_millis_opt(at).single().map(|t| t.date_naive());
            let anchor = match task.content.kind {
                TaskKind::Work => task.content.due_at_ms,
                TaskKind::Appointment => task.content.start_at_ms,
            };
            match (anchor.and_then(date), date(now_ms)) {
                (Some(day), Some(today)) if today.checked_add_days(Days::new(7)).is_some_and(|week| day > week) => TaskGroup::Later,
                _ => TaskGroup::ThisWeek,
            }
        }
        Ok(TaskBucket::NoDeadline) | Err(_) => TaskGroup::NoDeadline,
    }
}

/// "Nhóm theo" choice of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskGrouping {
    #[default]
    Deadline,
    State,
    Priority,
    Label,
    Conversation,
    None,
    /// Sections ("Mục") of the open task list.
    Section,
}

impl TaskGrouping {
    pub const ALL: [(TaskGrouping, &'static str); 7] = [
        (TaskGrouping::Section, "Mục"),
        (TaskGrouping::Deadline, "Hạn"),
        (TaskGrouping::State, "Trạng thái"),
        (TaskGrouping::Priority, "Ưu tiên"),
        (TaskGrouping::Label, "Nhãn"),
        (TaskGrouping::Conversation, "Hội thoại"),
        (TaskGrouping::None, "Không nhóm"),
    ];
}

/// A list group: its order, title, deadline group (for "Hạn") and label color.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupKey {
    pub rank: i64,
    pub name: String,
    pub group: Option<TaskGroup>,
    pub color: Option<[u8; 3]>,
    /// Section ("Mục") the group stands for, when grouped by section.
    pub section: Option<i64>,
}

impl GroupKey {
    fn with_section(mut self, id: i64) -> Self {
        self.section = Some(id);
        self
    }

    fn plain(rank: i64, name: impl Into<String>) -> Self {
        Self { rank, name: name.into(), group: None, color: None, section: None }
    }
}

/// Rank of the "Đã xong" group in every grouping but "Trạng thái": always last.
const DONE_RANK: i64 = i64::MAX;

/// Group of `task` under `grouping`. `labels` is the label catalog in its display order;
/// `thread_name` names a conversation id (for "Hội thoại").
pub fn group_key<T: TimeZone>(
    task: &PersonalTask,
    grouping: TaskGrouping,
    now_ms: i64,
    zone: &T,
    labels: &[Label],
    thread_name: &dyn Fn(&str) -> Option<String>,
) -> GroupKey {
    let deadline = deadline_group(task, now_ms, zone);
    if grouping != TaskGrouping::State && deadline == TaskGroup::Done {
        return GroupKey { rank: DONE_RANK, name: TaskGroup::Done.name().into(), group: Some(TaskGroup::Done), color: None, section: None };
    }
    match grouping {
        TaskGrouping::Deadline => GroupKey { rank: deadline as i64, name: deadline.name().into(), group: Some(deadline), color: None, section: None },
        TaskGrouping::State => GroupKey::plain(state_rank(task.content.state), state_name(task.content.state)),
        TaskGrouping::Priority => GroupKey::plain(priority_rank(task.content.priority), format!("Ưu tiên {}", priority_name(task.content.priority).to_lowercase())),
        TaskGrouping::Label => match labels.iter().enumerate().find(|(_, label)| task.label_ids.contains(&label.id)) {
            Some((position, label)) => GroupKey { rank: position as i64, name: label.name.clone(), group: None, color: Some(label.color), section: None },
            None => GroupKey::plain(DONE_RANK - 1, "Chưa gắn nhãn"),
        },
        TaskGrouping::Conversation => match task.content.source.as_ref() {
            Some(source) => {
                let name = thread_name(&source.thread_id).unwrap_or_else(|| source.display_name.clone());
                // Conversations sort by name; the rank only keeps them before "Không từ hội thoại".
                GroupKey::plain(0, if name.trim().is_empty() { "Hội thoại không tên".to_owned() } else { name })
            }
            None => GroupKey::plain(DONE_RANK - 1, "Không từ hội thoại"),
        },
        TaskGrouping::None => GroupKey::plain(0, "Tất cả"),
        TaskGrouping::Section => section_key(task.content.section_id, &[]),
    }
}

/// Group of a task in section `section` of the open list; `sections` holds that list's sections
/// in order. Tasks without a section come first, as "Chưa xếp mục".
pub fn section_key(section: Option<i64>, sections: &[(i64, String)]) -> GroupKey {
    match section.and_then(|id| sections.iter().position(|(other, _)| *other == id).map(|position| (id, position))) {
        Some((id, position)) => GroupKey { rank: position as i64 + 1, name: sections[position].1.clone(), group: None, color: None, section: None }.with_section(id),
        None => GroupKey::plain(0, "Chưa xếp mục"),
    }
}

/// Order of groups: rank, then title (conversations and same-rank groups alphabetically).
pub fn compare_groups(a: &GroupKey, b: &GroupKey) -> Ordering {
    a.rank.cmp(&b.rank).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
}

/// "Sắp xếp" choice inside each group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskSort {
    #[default]
    Deadline,
    Priority,
    Newest,
    Title,
}

impl TaskSort {
    pub const ALL: [(TaskSort, &'static str); 4] = [
        (TaskSort::Deadline, "Hạn gần nhất"),
        (TaskSort::Priority, "Ưu tiên cao trước"),
        (TaskSort::Newest, "Mới tạo"),
        (TaskSort::Title, "Tên A–Z"),
    ];
}

fn anchor(task: &PersonalTask) -> Option<i64> {
    match task.content.kind {
        TaskKind::Work => task.content.due_at_ms.or(task.content.start_at_ms),
        TaskKind::Appointment => task.content.start_at_ms,
    }
}

/// Order of two rows (occurrences already projected) under `sort`; ties fall back to the
/// deadline, then the most recently changed, then the id, so the order never flickers.
pub fn compare_tasks(a: &PersonalTask, b: &PersonalTask, sort: TaskSort) -> Ordering {
    let by_deadline = || match (anchor(a), anchor(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    let primary = match sort {
        TaskSort::Deadline => by_deadline(),
        TaskSort::Priority => priority_rank(a.content.priority).cmp(&priority_rank(b.content.priority)).then_with(by_deadline),
        TaskSort::Newest => b.created_at_ms.cmp(&a.created_at_ms),
        TaskSort::Title => a.content.title.to_lowercase().cmp(&b.content.title.to_lowercase()),
    };
    primary
        .then_with(by_deadline)
        .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        .then_with(|| a.id.cmp(&b.id))
}

/// How urgent a deadline looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineTone {
    Late,
    Soon,
    Normal,
}

/// Relative deadline for a row: "Quá hạn 2 ngày", "Quá hạn · 09:00" (earlier today),
/// "17:00 · còn 2 giờ", "Ngày mai, 09:00", "T4, 23/12 · còn 5 ngày", else the plain day.
pub fn deadline_word(due: NaiveDateTime, now: NaiveDateTime) -> (String, DeadlineTone) {
    let today = now.date();
    let clock = due.format("%H:%M").to_string();
    if due < now {
        let days = (today - due.date()).num_days();
        let text = if days >= 1 { format!("Quá hạn {days} ngày") } else { format!("Quá hạn · {clock}") };
        return (text, DeadlineTone::Late);
    }
    let days = (due.date() - today).num_days();
    match days {
        0 => {
            let minutes = (due - now).num_minutes();
            let left = if minutes < 60 { format!("còn {} phút", minutes.max(1)) } else { format!("còn {} giờ", minutes / 60) };
            (format!("{clock} · {left}"), DeadlineTone::Soon)
        }
        1 => (format!("Ngày mai, {clock}"), DeadlineTone::Soon),
        2..=7 => (format!("{}, {clock} · còn {days} ngày", super::date_pick::day_word(due.date(), today)), DeadlineTone::Normal),
        _ => (format!("{}, {clock}", super::date_pick::day_word(due.date(), today)), DeadlineTone::Normal),
    }
}

/// Columns of the board view, left to right.
pub const BOARD_COLUMNS: [(TaskState, &str); 4] = [
    (TaskState::Todo, "Chưa làm"),
    (TaskState::Doing, "Đang làm"),
    (TaskState::Waiting, "Chờ xử lý"),
    (TaskState::Completed, "Đã xong"),
];

/// Board column of a task: cancelled tasks sit with the finished ones.
pub fn board_column(state: TaskState) -> TaskState {
    match state {
        TaskState::Cancelled => TaskState::Completed,
        other => other,
    }
}

/// Row `delta` steps from `current` among `rows` (keyboard ↑/↓), stopping at both ends;
/// with nothing selected yet, ↓ picks the first row and ↑ the last.
pub fn step<K: PartialEq + Clone>(rows: &[K], current: Option<&K>, delta: isize) -> Option<K> {
    if rows.is_empty() {
        return None;
    }
    let position = current.and_then(|key| rows.iter().position(|row| row == key));
    let next = match position {
        Some(position) => position.saturating_add_signed(delta).min(rows.len() - 1),
        None if delta < 0 => rows.len() - 1,
        None => 0,
    };
    rows.get(next).cloned()
}

/// "Để sau" choices of the reminder popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snooze {
    Minutes10,
    Minutes30,
    Hour1,
    TomorrowMorning,
}

impl Snooze {
    pub const ALL: [(Snooze, &'static str); 4] = [
        (Snooze::Minutes10, "10 phút"),
        (Snooze::Minutes30, "30 phút"),
        (Snooze::Hour1, "1 giờ"),
        (Snooze::TomorrowMorning, "Sáng mai"),
    ];

    /// When to remind again, from `now` (local); "Sáng mai" is 09:00 tomorrow.
    pub fn until(self, now: NaiveDateTime) -> NaiveDateTime {
        let minutes = match self {
            Snooze::Minutes10 => 10,
            Snooze::Minutes30 => 30,
            Snooze::Hour1 => 60,
            Snooze::TomorrowMorning => {
                let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or(NaiveTime::MIN);
                return now.date().succ_opt().map_or(now, |day| day.and_time(nine));
            }
        };
        now + chrono::Duration::minutes(minutes)
    }
}

pub fn state_rank(state: TaskState) -> i64 {
    match state {
        TaskState::Todo => 0,
        TaskState::Doing => 1,
        TaskState::Waiting => 2,
        TaskState::Completed => 3,
        TaskState::Cancelled => 4,
    }
}

pub fn priority_rank(priority: TaskPriority) -> i64 {
    match priority {
        TaskPriority::Urgent => 0,
        TaskPriority::High => 1,
        TaskPriority::Medium => 2,
        TaskPriority::Low => 3,
    }
}

pub fn state_name(state: TaskState) -> &'static str {
    match state {
        TaskState::Todo => "Chưa làm",
        TaskState::Doing => "Đang làm",
        TaskState::Waiting => "Chờ xử lý",
        TaskState::Completed => "Hoàn thành",
        TaskState::Cancelled => "Đã hủy",
    }
}

pub fn priority_name(priority: TaskPriority) -> &'static str {
    match priority {
        TaskPriority::Urgent => "Khẩn cấp",
        TaskPriority::High => "Cao",
        TaskPriority::Medium => "Trung bình",
        TaskPriority::Low => "Thấp",
    }
}

/// Entry of the "Việc của tôi" section in the Tasks page's left column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum QuickView {
    #[default]
    All,
    Today,
    /// Today and the next seven days.
    Week,
    Overdue,
    /// Made from a message (has a source message).
    FromMessage,
    NoDeadline,
    /// Completed or cancelled.
    Done,
}

impl QuickView {
    pub const ALL: [(QuickView, &'static str); 7] = [
        (QuickView::All, "Tất cả"),
        (QuickView::Today, "Hôm nay"),
        (QuickView::Week, "7 ngày tới"),
        (QuickView::Overdue, "Quá hạn"),
        (QuickView::FromMessage, "Từ tin nhắn"),
        (QuickView::NoDeadline, "Chưa có hạn"),
        (QuickView::Done, "Đã hoàn thành"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(view, _)| *view == self).map_or("Tất cả", |(_, name)| name)
    }

    /// Whether a row in deadline group `group` belongs here; `from_message` says the task has a
    /// source message. Only "Tất cả" and "Đã hoàn thành" keep finished rows.
    pub fn matches(self, group: TaskGroup, from_message: bool) -> bool {
        match self {
            QuickView::All => true,
            QuickView::Today => group == TaskGroup::Today,
            QuickView::Week => matches!(group, TaskGroup::Today | TaskGroup::Tomorrow | TaskGroup::ThisWeek),
            QuickView::Overdue => group == TaskGroup::Overdue,
            QuickView::FromMessage => from_message && group != TaskGroup::Done,
            QuickView::NoDeadline => group == TaskGroup::NoDeadline,
            QuickView::Done => group == TaskGroup::Done,
        }
    }

    /// Group a quick-add box in an empty view fills in ("Hôm nay" adds for today).
    pub fn quick_group(self) -> Option<TaskGroup> {
        match self {
            QuickView::Today | QuickView::Week => Some(TaskGroup::Today),
            QuickView::NoDeadline => Some(TaskGroup::NoDeadline),
            _ => None,
        }
    }
}

/// Count of rows per "Việc của tôi" entry, in `QuickView::ALL` order.
pub fn quick_counts(rows: &[(TaskGroup, bool)]) -> [usize; 7] {
    let mut counts = [0; 7];
    for (slot, (view, _)) in counts.iter_mut().zip(QuickView::ALL) {
        *slot = rows.iter().filter(|(group, from_message)| view.matches(*group, *from_message)).count();
    }
    counts
}

/// Optional columns of the list table ("Cột"); the title column is always shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskColumns {
    pub related: bool,
    pub due: bool,
    pub priority: bool,
    pub state: bool,
    pub labels: bool,
    pub start: bool,
    pub remind: bool,
    pub location: bool,
    /// Width of each column in pixels, by [`TaskColumn::index`]; dragged in the header.
    pub widths: [u16; TaskColumn::COUNT],
}

impl Default for TaskColumns {
    fn default() -> Self {
        Self {
            related: true,
            due: true,
            priority: true,
            state: true,
            labels: false,
            start: false,
            remind: false,
            location: false,
            widths: TaskColumn::ALL.map(|(column, _)| column.default_width()),
        }
    }
}

impl TaskColumns {
    pub const RELATED_WIDTH: f32 = 120.0;
    pub const DUE_WIDTH: f32 = 116.0;
    pub const PRIORITY_WIDTH: f32 = 84.0;
    pub const STATE_WIDTH: f32 = 96.0;
    pub const LABELS_WIDTH: f32 = 110.0;
    /// Gap between two cells.
    pub const GAP: f32 = 10.0;
    /// Narrowest and widest a dragged column gets.
    pub const MIN_WIDTH: f32 = 56.0;
    pub const MAX_WIDTH: f32 = 360.0;

    /// Shown columns with their header and width, left to right after the title.
    pub fn shown(self) -> Vec<(TaskColumn, &'static str, f32)> {
        TaskColumn::ALL.into_iter().filter(|(column, _)| self.get(*column)).map(|(column, name)| (column, name, self.column_width(column))).collect()
    }

    /// Current width of `column`.
    pub fn column_width(self, column: TaskColumn) -> f32 {
        f32::from(self.widths[column.index()])
    }

    /// Set the width of `column`, kept between [`Self::MIN_WIDTH`] and [`Self::MAX_WIDTH`].
    pub fn set_width(&mut self, column: TaskColumn, width: f32) {
        let width = width.clamp(Self::MIN_WIDTH.min(Self::MAX_WIDTH), Self::MAX_WIDTH);
        self.widths[column.index()] = width.round() as u16;
    }

    /// Take widths saved by an earlier run (by [`TaskColumn::index`]); a list of another
    /// length (from another version) is ignored, each width is kept within the limits.
    pub fn restore_widths(&mut self, saved: &[u16]) {
        if saved.len() != TaskColumn::COUNT {
            return;
        }
        for (column, _) in TaskColumn::ALL {
            self.set_width(column, f32::from(saved[column.index()]));
        }
    }

    /// Width taken by the shown cells, gaps included.
    pub fn width(self) -> f32 {
        self.shown().iter().map(|(_, _, width)| width + Self::GAP).sum()
    }

    /// Drop columns from the right until the title keeps `min_title` of `available`.
    pub fn fit(mut self, available: f32, min_title: f32) -> Self {
        for column in [TaskColumn::Location, TaskColumn::Remind, TaskColumn::Start, TaskColumn::Labels, TaskColumn::Related, TaskColumn::State, TaskColumn::Priority, TaskColumn::Due] {
            if available - self.width() >= min_title {
                break;
            }
            self.set(column, false);
        }
        self
    }

    pub fn get(self, column: TaskColumn) -> bool {
        match column {
            TaskColumn::Related => self.related,
            TaskColumn::Due => self.due,
            TaskColumn::Priority => self.priority,
            TaskColumn::State => self.state,
            TaskColumn::Labels => self.labels,
            TaskColumn::Start => self.start,
            TaskColumn::Remind => self.remind,
            TaskColumn::Location => self.location,
        }
    }

    pub fn set(&mut self, column: TaskColumn, on: bool) {
        match column {
            TaskColumn::Related => self.related = on,
            TaskColumn::Due => self.due = on,
            TaskColumn::Priority => self.priority = on,
            TaskColumn::State => self.state = on,
            TaskColumn::Labels => self.labels = on,
            TaskColumn::Start => self.start = on,
            TaskColumn::Remind => self.remind = on,
            TaskColumn::Location => self.location = on,
        }
    }

    pub fn any(self) -> bool {
        TaskColumn::ALL.iter().any(|(column, _)| self.get(*column))
    }
}

/// One optional column of the list table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskColumn {
    Related,
    Due,
    Priority,
    State,
    Labels,
    Start,
    Remind,
    Location,
}

impl TaskColumn {
    pub const COUNT: usize = 8;
    /// Every column, in table order (left to right after the title).
    pub const ALL: [(TaskColumn, &'static str); TaskColumn::COUNT] = [
        (TaskColumn::Related, "Liên quan"),
        (TaskColumn::Labels, "Nhãn"),
        (TaskColumn::Location, "Địa điểm"),
        (TaskColumn::Start, "Bắt đầu"),
        (TaskColumn::Due, "Hạn"),
        (TaskColumn::Remind, "Nhắc"),
        (TaskColumn::Priority, "Ưu tiên"),
        (TaskColumn::State, "Trạng thái"),
    ];

    /// Position in [`TaskColumns::widths`].
    pub fn index(self) -> usize {
        match self {
            TaskColumn::Related => 0,
            TaskColumn::Labels => 1,
            TaskColumn::Location => 2,
            TaskColumn::Start => 3,
            TaskColumn::Due => 4,
            TaskColumn::Remind => 5,
            TaskColumn::Priority => 6,
            TaskColumn::State => 7,
        }
    }

    /// Width before the user drags it.
    pub fn default_width(self) -> u16 {
        match self {
            TaskColumn::Related => 120,
            TaskColumn::Labels => 110,
            TaskColumn::Location => 120,
            TaskColumn::Start => 116,
            TaskColumn::Due => 116,
            TaskColumn::Remind => 96,
            TaskColumn::Priority => 84,
            TaskColumn::State => 96,
        }
    }
}

/// "Nhắc" cell text: how long before the start or deadline the reminder rings.
pub fn remind_text(before_ms: Option<i64>) -> String {
    let Some(minutes) = before_ms.map(|ms| ms / 60_000) else { return "—".into() };
    match minutes {
        0 => "Đúng giờ".into(),
        m if m % 1440 == 0 => format!("Trước {} ngày", m / 1440),
        m if m % 60 == 0 => format!("Trước {} giờ", m / 60),
        m => format!("Trước {m} phút"),
    }
}

/// Zoom of the timeline view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimelineScale {
    #[default]
    Day,
    Week,
    Month,
}

impl TimelineScale {
    pub const ALL: [(TimelineScale, &'static str); 3] = [
        (TimelineScale::Day, "Ngày"),
        (TimelineScale::Week, "Tuần"),
        (TimelineScale::Month, "Tháng"),
    ];

    /// Width of one day on the grid, in points.
    pub fn day_width(self) -> f32 {
        match self {
            TimelineScale::Day => 36.0,
            TimelineScale::Week => 14.0,
            TimelineScale::Month => 5.0,
        }
    }

    /// What the header says over `day`: every day with its weekday below, else only the first day
    /// of a week or month.
    pub fn label(self, day: NaiveDate) -> Option<String> {
        let weekday = day.weekday();
        match self {
            Self::Day => {
                let name = super::date_pick::WEEKDAYS[weekday.num_days_from_monday() as usize];
                Some(format!("{}\n{name}", day.day()))
            }
            Self::Week => (weekday == chrono::Weekday::Mon).then(|| day.format("%d/%m").to_string()),
            Self::Month => (day.day() == 1).then(|| format!("Th{}", day.month())),
        }
    }
}

/// Where a task sits on the timeline: first and last day, and whether it is a milestone (a
/// work task with only a deadline).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineSpan {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub milestone: bool,
}

/// The days a task covers on the timeline, or `None` when it has no date.
pub fn timeline_span<T: TimeZone>(task: &PersonalTask, zone: &T) -> Option<TimelineSpan> {
    let day = |at: i64| zone.timestamp_millis_opt(at).single().map(|t| t.naive_local().date());
    let start = task.content.start_at_ms.and_then(day);
    let due = task.content.due_at_ms.and_then(day);
    match (start, due) {
        (Some(start), Some(due)) => Some(TimelineSpan { start: start.min(due), end: due.max(start), milestone: false }),
        (None, Some(due)) => Some(TimelineSpan { start: due, end: due, milestone: task.content.kind == TaskKind::Work }),
        (Some(start), None) => Some(TimelineSpan { start, end: start, milestone: false }),
        (None, None) => None,
    }
}

/// Days from `first` to `day` (negative before it).
pub fn day_offset(first: NaiveDate, day: NaiveDate) -> i64 {
    (day - first).num_days()
}

/// "Hạn 24/12 17:00" for a message, or `None` without a deadline.
fn due_words<T: TimeZone>(task: &PersonalTask, zone: &T) -> Option<String> {
    let due = zone.timestamp_millis_opt(task.content.due_at_ms?).single()?.naive_local();
    Some(format!("Hạn {}", due.format("%d/%m %H:%M")))
}

/// A list of tasks as one message to paste into a conversation: heading, then one line per
/// task with its deadline and state. At most `limit` lines; the rest is counted.
pub fn summary_text<T: TimeZone>(heading: &str, tasks: &[&PersonalTask], zone: &T, limit: usize) -> String {
    let mut lines = vec![format!("Tóm tắt công việc: {heading}")];
    for (index, task) in tasks.iter().take(limit).enumerate() {
        let mut line = format!("{}. {}", index + 1, task.content.title.trim());
        if let Some(due) = due_words(task, zone) {
            line.push_str(&format!(" · {due}"));
        }
        line.push_str(&format!(" · {}", task.content.state.name()));
        lines.push(line);
    }
    if tasks.len() > limit {
        lines.push(format!("… và {} công việc khác", tasks.len() - limit));
    }
    if tasks.is_empty() {
        lines.push("Không có công việc nào.".to_owned());
    }
    lines.join("\n")
}

/// One task as a message: title, deadline and the start of its description.
pub fn task_message<T: TimeZone>(task: &PersonalTask, zone: &T) -> String {
    let mut lines = vec![task.content.title.trim().to_owned()];
    let mut meta = Vec::new();
    if let Some(due) = due_words(task, zone) {
        meta.push(due);
    }
    meta.push(format!("Trạng thái: {}", task.content.state.name()));
    lines.push(meta.join(" · "));
    let description: String = crate::note_blocks::plain(task.content.description.trim()).chars().take(280).collect();
    if !description.is_empty() {
        lines.push(description);
    }
    lines.join("\n")
}
