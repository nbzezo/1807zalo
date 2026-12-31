//! Wording of the Tasks page: when a task is due, the line under its title, the table cells and
//! the small lists of choices.

use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime};

use super::date_pick::{day_word, default_time};
use super::note_board::preview;
use super::task_board::{
    deadline_word, priority_name, remind_text, state_name, DeadlineTone, TaskColumn, TaskColumns, TaskGroup,
};
use super::task_quick_add::QuickTask;
use crate::labels::Label;
use crate::personal_tasks::{PersonalTask, TaskKind, TaskPriority, TaskRepeat, TaskState};

/// Names of `task_lists::LIST_COLORS`.
pub const LIST_COLOR_NAMES: [&str; 6] = ["Cam", "Xanh dương", "Xanh lá", "Tím", "Đỏ", "Xanh ngọc"];
/// Narrowest title column of the list table before optional columns are dropped.
const TITLE_MIN_WIDTH: f32 = 240.0;
/// Bulk box, round check, row padding and gaps before a row's title.
const ROW_LEAD_WIDTH: f32 = 18.0 + 22.0 + 16.0 + 20.0;
pub const WEEKDAY_NAMES: [&str; 7] = ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"];
const NOTHING: &str = "—";

/// The choices of priority, the most urgent first.
pub const PRIORITIES: [TaskPriority; 4] =
    [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low];
pub const OPEN_STATES: [TaskState; 3] = [TaskState::Todo, TaskState::Doing, TaskState::Waiting];
pub const CLOSED_STATES: [TaskState; 2] = [TaskState::Completed, TaskState::Cancelled];

fn local(ms: i64) -> Option<NaiveDateTime> {
    chrono::DateTime::from_timestamp_millis(ms).map(|time| time.with_timezone(&chrono::Local).naive_local())
}

pub fn repeat_name(repeat: TaskRepeat) -> &'static str {
    match repeat {
        TaskRepeat::Once => "Một lần",
        TaskRepeat::Daily => "Hằng ngày",
        TaskRepeat::Weekly => "Hằng tuần",
        TaskRepeat::Monthly => "Hằng tháng",
    }
}

/// "Thứ Bảy, 26/12/2026".
pub fn long_date(date: NaiveDate) -> String {
    format!("{}, {}", WEEKDAY_NAMES[date.weekday().num_days_from_monday() as usize], date.format("%d/%m/%Y"))
}

/// "T7 26/12".
pub fn date_label(date: NaiveDate) -> String {
    let day = super::date_pick::WEEKDAYS[date.weekday().num_days_from_monday() as usize];
    format!("{day} {}", date.format("%d/%m"))
}

/// Deadline shortcuts of the row menu and the bulk bar.
pub fn due_presets(today: NaiveDate) -> [(&'static str, Option<NaiveDate>); 4] {
    let monday = today.checked_add_days(Days::new(u64::from(7 - today.weekday().num_days_from_monday())));
    [("Hôm nay", Some(today)), ("Ngày mai", today.succ_opt()), ("Thứ 2 tới", monday), ("Bỏ hạn", None)]
}

/// Deadline of a quick-added task: what the line says (a typed time without a day that has
/// passed means tomorrow), else the group's date (today at 17:00, or 23:59 once 17:00 has
/// passed, so it stays in "Hôm nay"; other days at 09:00).
pub fn quick_due(parsed: &QuickTask, group_date: Option<NaiveDate>, now: NaiveDateTime) -> Option<NaiveDateTime> {
    if parsed.has_when() {
        return match (parsed.date, group_date) {
            (None, Some(date)) => Some(date.and_time(parsed.time.unwrap_or_else(default_time))),
            _ => parsed.due_at(now, default_time()),
        };
    }
    let date = group_date?;
    let clock = |hour, minute| NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or(NaiveTime::MIN);
    let time = if date != now.date() {
        default_time()
    } else if now.time() < clock(17, 0) {
        clock(17, 0)
    } else {
        clock(23, 59)
    };
    Some(date.and_time(time))
}

/// When a row is due or happens: "Quá hạn 2 ngày", "17:00", "09:30 – 10:30", with its tone.
pub fn when_text(
    task: &PersonalTask,
    deadline: TaskGroup,
    closed: bool,
    now: NaiveDateTime,
) -> Option<(String, DeadlineTone)> {
    let today = now.date();
    let when = |moment: NaiveDateTime| {
        if deadline == TaskGroup::Today && moment.date() == today {
            moment.format("%H:%M").to_string()
        } else {
            format!("{}, {}", day_word(moment.date(), today), moment.format("%H:%M"))
        }
    };
    let late = deadline == TaskGroup::Overdue && !closed;
    let tone = if late { DeadlineTone::Late } else { DeadlineTone::Normal };
    let content = &task.content;
    match (content.kind, content.start_at_ms.and_then(local), content.due_at_ms.and_then(local)) {
        (TaskKind::Appointment, Some(start), Some(end)) => {
            let end = if end.date() == start.date() { end.format("%H:%M").to_string() } else { when(end) };
            Some((format!("{} – {end}", when(start)), tone))
        }
        (TaskKind::Work, _, Some(due)) if !closed => Some(deadline_word(due, now)),
        (_, _, Some(due)) => Some((when(due), tone)),
        (_, Some(start), None) => Some((format!("Bắt đầu {}", when(start)), tone)),
        _ => None,
    }
}

/// How a row sits among subtasks: "1/3 việc con" of a parent, or the parent of a subtask that is
/// listed on its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct RowFamily<'a> {
    pub subtasks: Option<(usize, usize)>,
    pub parent_title: Option<&'a str>,
}

/// The parts of the line under a row's title that follow its time, such as "2/5", "2 tệp" and
/// "Hằng tuần". `tasks` name the ones it waits for; `table` rows show time and state in cells.
pub fn row_notes(
    series: &PersonalTask,
    task: &PersonalTask,
    family: RowFamily,
    tasks: &[PersonalTask],
    has_time: bool,
    table: bool,
) -> Vec<String> {
    let mut notes = Vec::new();
    let content = &task.content;
    if let Some((done, total)) = family.subtasks {
        notes.push(format!("{done}/{total} việc con"));
    }
    if let Some(parent) = family.parent_title {
        notes.push(format!("Việc con của “{}”", preview(parent, 40)));
    }
    let find = |id: &i64| tasks.iter().find(|other| other.id == Some(*id));
    let waiting: Vec<&PersonalTask> =
        series.content.after.iter().filter_map(find).filter(|other| !other.content.state.terminal()).collect();
    match waiting.as_slice() {
        [] => {}
        [one] => notes.push(format!("Chờ “{}”", preview(&one.content.title, 30))),
        many => notes.push(format!("Chờ {} việc", many.len())),
    }
    let placed = !content.location.trim().is_empty();
    if placed {
        notes.push(preview(&content.location, 40));
    }
    if let Some((checked, total)) = task.progress() {
        notes.push(format!("{checked}/{total}"));
    }
    if !task.attachments.is_empty() {
        notes.push(format!("{} tệp", task.attachments.len()));
    }
    if series.content.repeat != TaskRepeat::Once {
        notes.push(repeat_name(series.content.repeat).to_owned());
    }
    if table {
        if content.source.is_some() {
            notes.push("Từ tin nhắn".to_owned());
        }
        return notes;
    }
    if matches!(content.state, TaskState::Doing | TaskState::Waiting | TaskState::Cancelled) {
        notes.push(state_name(content.state).to_owned());
    }
    if content.kind == TaskKind::Appointment && !placed && !has_time {
        notes.push("Lịch hẹn".to_owned());
    }
    notes
}

/// Ink of a table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellTone {
    Muted,
    Normal,
    Accent,
    Warning,
    Danger,
}

impl From<DeadlineTone> for CellTone {
    fn from(tone: DeadlineTone) -> Self {
        match tone {
            DeadlineTone::Late => Self::Danger,
            DeadlineTone::Soon => Self::Warning,
            DeadlineTone::Normal => Self::Normal,
        }
    }
}

/// One cell of the list table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub tone: CellTone,
    /// Color of the label the cell names.
    pub dot: Option<[u8; 3]>,
}

impl Cell {
    fn new(text: impl Into<String>, tone: impl Into<CellTone>) -> Self {
        Self { text: text.into(), tone: tone.into(), dot: None }
    }

    /// `text`, or a dash when there is none.
    fn or_dash(text: Option<String>) -> Self {
        text.map_or_else(|| Self::new(NOTHING, CellTone::Muted), |text| Self::new(text, CellTone::Normal))
    }

    pub fn of(
        column: TaskColumn,
        task: &PersonalTask,
        labels: &[Label],
        deadline: TaskGroup,
        closed: bool,
        now: NaiveDateTime,
    ) -> Self {
        let content = &task.content;
        match column {
            TaskColumn::Related => Self::or_dash(match task.related.as_slice() {
                [] => None,
                [one] => Some(one.display_name.clone()),
                [one, rest @ ..] => Some(format!("{} +{}", one.display_name, rest.len())),
            }),
            TaskColumn::Labels => {
                let label = labels.iter().find(|label| task.label_ids.contains(&label.id));
                Self { dot: label.map(|label| label.color), ..Self::or_dash(label.map(|label| label.name.clone())) }
            }
            TaskColumn::Start => {
                Self::or_dash(content.start_at_ms.map(|start| crate::task_editor::format_time(Some(start))))
            }
            TaskColumn::Remind => {
                let tone = if content.remind_before_ms.is_some() { CellTone::Normal } else { CellTone::Muted };
                Self::new(remind_text(content.remind_before_ms), tone)
            }
            TaskColumn::Location => {
                let place = content.location.trim();
                Self::or_dash((!place.is_empty()).then(|| place.to_owned()))
            }
            TaskColumn::Due => match when_text(task, deadline, closed, now) {
                Some((time, tone)) => Self::new(time, tone),
                None => Self::or_dash(None),
            },
            TaskColumn::Priority => {
                let tone = match content.priority {
                    TaskPriority::Urgent => CellTone::Danger,
                    TaskPriority::High => CellTone::Warning,
                    TaskPriority::Medium => CellTone::Normal,
                    TaskPriority::Low => CellTone::Muted,
                };
                Self::new(priority_name(content.priority), tone)
            }
            TaskColumn::State => {
                let tone = match content.state {
                    TaskState::Doing => CellTone::Accent,
                    TaskState::Waiting => CellTone::Warning,
                    TaskState::Completed | TaskState::Cancelled => CellTone::Muted,
                    TaskState::Todo => CellTone::Normal,
                };
                Self::new(state_name(content.state), tone)
            }
        }
    }
}

/// Columns that fit beside a title in a row of `width`; `None` when none fit.
pub fn table_columns(columns: TaskColumns, width: f32) -> Option<TaskColumns> {
    let fitted = columns.fit(width - ROW_LEAD_WIDTH, TITLE_MIN_WIDTH);
    fitted.any().then_some(fitted)
}
