//! How the Tasks page arranges rows: deadline groups (with "Sau 7 ngày" and a collapsed
//! "Đã xong"), the "Nhóm theo" and "Sắp xếp" choices, the relative deadline word
//! ("Quá hạn 2 ngày", "Còn 3 ngày"), board columns, keyboard row stepping and reminder snooze
//! times. Pure chrono code with no egui dependency, so the regression suite can check it.

use std::cmp::Ordering;

use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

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
}

impl TaskGrouping {
    pub const ALL: [(TaskGrouping, &'static str); 6] = [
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
}

impl GroupKey {
    fn plain(rank: i64, name: impl Into<String>) -> Self {
        Self { rank, name: name.into(), group: None, color: None }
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
        return GroupKey { rank: DONE_RANK, name: TaskGroup::Done.name().into(), group: Some(TaskGroup::Done), color: None };
    }
    match grouping {
        TaskGrouping::Deadline => GroupKey { rank: deadline as i64, name: deadline.name().into(), group: Some(deadline), color: None },
        TaskGrouping::State => GroupKey::plain(state_rank(task.content.state), state_name(task.content.state)),
        TaskGrouping::Priority => GroupKey::plain(priority_rank(task.content.priority), format!("Ưu tiên {}", priority_name(task.content.priority).to_lowercase())),
        TaskGrouping::Label => match labels.iter().enumerate().find(|(_, label)| task.label_ids.contains(&label.id)) {
            Some((position, label)) => GroupKey { rank: position as i64, name: label.name.clone(), group: None, color: Some(label.color) },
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
