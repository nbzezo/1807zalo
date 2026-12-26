//! The properties of a task in its detail pane: which are shown, which are offered under "Thêm"
//! and what each one says.

use chrono::NaiveDateTime;

use super::date_pick::{day_word, deadline_text, parse_field, span_pair};
use super::note_board::preview;
use super::task_board::{deadline_group, state_name};
use super::task_words::repeat_name;
use crate::labels::Label;
use crate::personal_tasks::{TaskKind, TaskPriority, TaskRepeat};
use crate::task_editor::TaskEditor;

/// One property, shown as a tile when set and offered as an add control otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Labels,
    Due,
    Start,
    Time,
    State,
    Priority,
    Remind,
    Repeat,
    Location,
    Related,
    Checklist,
    Files,
}

/// A piece of the value in a property's tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PropPart {
    Text(String),
    Label { color: [u8; 3], name: String },
    Priority(TaskPriority),
    Avatar(String),
}

impl Prop {
    /// Popover key, shared by the tile and its add control.
    pub fn key(self) -> &'static str {
        match self {
            Prop::Labels => "task_labels",
            Prop::Due => "task_due",
            Prop::Start => "task_start",
            Prop::Time => "task_time",
            Prop::State => "task_state",
            Prop::Priority => "task_priority",
            Prop::Remind => "task_remind",
            Prop::Repeat => "task_repeat",
            Prop::Location => "task_location",
            Prop::Related => "task_related",
            Prop::Checklist => "task_checklist",
            Prop::Files => "task_files",
        }
    }

    pub fn caption(self, appointment: bool) -> &'static str {
        match self {
            Prop::Labels => "Nhãn",
            Prop::Due if appointment => "Kết thúc",
            Prop::Due => "Hạn",
            Prop::Start => "Bắt đầu",
            Prop::Time => "Thời gian · bắt buộc",
            Prop::State => "Trạng thái",
            Prop::Priority => "Ưu tiên",
            Prop::Remind => "Nhắc",
            Prop::Repeat => "Lặp lại",
            Prop::Location => "Địa điểm",
            Prop::Related => "Liên quan",
            Prop::Checklist => "Checklist",
            Prop::Files => "Tệp",
        }
    }

    pub fn add_name(self) -> &'static str {
        match self {
            Prop::Start => "Ngày bắt đầu",
            Prop::Time => "Thời gian",
            other => other.caption(false),
        }
    }

    /// Whether the property has a value, so it shows as a tile.
    pub fn is_shown(self, editor: &TaskEditor) -> bool {
        let content = &editor.task.content;
        match self {
            Prop::Labels => !editor.task.label_ids.is_empty(),
            Prop::Due => !editor.due.trim().is_empty(),
            Prop::Start => !editor.start.trim().is_empty(),
            Prop::Time | Prop::State => true,
            Prop::Priority => content.kind != TaskKind::Appointment || content.priority != TaskPriority::Medium,
            Prop::Remind => content.remind_before_ms.is_some(),
            Prop::Repeat => content.repeat != TaskRepeat::Once,
            Prop::Location => !content.location.trim().is_empty(),
            Prop::Related => !editor.task.related.is_empty(),
            Prop::Checklist => !content.checklist.is_empty(),
            Prop::Files => false,
        }
    }

    /// The tiles of `editor`, in order.
    pub fn tiles(editor: &TaskEditor) -> Vec<Prop> {
        let order: &[Prop] = if editor.task.content.kind == TaskKind::Appointment {
            &[
                Prop::Time,
                Prop::State,
                Prop::Location,
                Prop::Remind,
                Prop::Related,
                Prop::Labels,
                Prop::Priority,
                Prop::Repeat,
            ]
        } else {
            &[
                Prop::Labels,
                Prop::Due,
                Prop::Start,
                Prop::State,
                Prop::Priority,
                Prop::Remind,
                Prop::Repeat,
                Prop::Location,
                Prop::Related,
            ]
        };
        order.iter().copied().filter(|prop| prop.is_shown(editor)).collect()
    }

    /// The properties offered under "Thêm", in order.
    pub fn missing(editor: &TaskEditor) -> Vec<Prop> {
        let order: &[Prop] = if editor.task.content.kind == TaskKind::Appointment {
            &[
                Prop::Labels,
                Prop::Priority,
                Prop::Repeat,
                Prop::Location,
                Prop::Remind,
                Prop::Related,
                Prop::Checklist,
                Prop::Files,
            ]
        } else {
            &[
                Prop::Labels,
                Prop::Due,
                Prop::Start,
                Prop::Remind,
                Prop::Repeat,
                Prop::Location,
                Prop::Related,
                Prop::Checklist,
                Prop::Files,
            ]
        };
        order.iter().copied().filter(|prop| !prop.is_shown(editor)).collect()
    }

    /// The value inside the tile.
    pub fn parts(self, editor: &TaskEditor, catalog: &[Label], now: NaiveDateTime) -> Vec<PropPart> {
        let text = |text: String| vec![PropPart::Text(text)];
        let content = &editor.task.content;
        let today = now.date();
        let day_time = |moment: NaiveDateTime| format!("{} {}", day_word(moment.date(), today), moment.format("%H:%M"));
        match self {
            Prop::Labels => {
                let attached: Vec<&Label> =
                    catalog.iter().filter(|label| editor.task.label_ids.contains(&label.id)).collect();
                if attached.is_empty() {
                    return text("Nhãn đã xóa".into());
                }
                let shown = attached.iter().take(2);
                let mut parts: Vec<PropPart> =
                    shown.map(|label| PropPart::Label { color: label.color, name: preview(&label.name, 24) }).collect();
                if attached.len() > 2 {
                    parts.push(PropPart::Text(format!("+{}", attached.len() - 2)));
                }
                parts
            }
            Prop::Due => text(match parse_field(&editor.due) {
                Some(moment) if content.kind == TaskKind::Work => deadline_text(moment, now),
                Some(moment) => day_time(moment),
                None => editor.due.clone(),
            }),
            Prop::Start => text(parse_field(&editor.start).map_or_else(|| editor.start.clone(), day_time)),
            Prop::Time => text(match (parse_field(&editor.start), parse_field(&editor.due)) {
                (Some(start), Some(end)) if end >= start => span_pair(start, end, today),
                (Some(start), _) => format!("{} → chọn giờ kết thúc", day_time(start)),
                _ => "Chọn giờ bắt đầu và kết thúc".into(),
            }),
            Prop::State => text(state_name(content.state).into()),
            Prop::Priority => vec![PropPart::Priority(content.priority)],
            Prop::Remind => text(content.remind_before_ms.map(remind_text).unwrap_or_default()),
            Prop::Repeat => text(repeat_name(content.repeat).into()),
            Prop::Location => text(preview(&content.location, 40)),
            Prop::Related => {
                let related = &editor.task.related;
                let mut parts: Vec<PropPart> =
                    related.iter().take(3).map(|party| PropPart::Avatar(party.display_name.clone())).collect();
                match related.as_slice() {
                    [only] => parts.push(PropPart::Text(preview(&only.display_name, 28))),
                    all if all.len() > 3 => parts.push(PropPart::Text(format!("+{}", all.len() - 3))),
                    _ => {}
                }
                parts
            }
            Prop::Checklist | Prop::Files => Vec::new(),
        }
    }
}

fn remind_text(offset_ms: i64) -> String {
    match offset_ms {
        0 => "Đúng giờ".to_owned(),
        ms if ms % 3_600_000 == 0 => format!("{} giờ trước", ms / 3_600_000),
        ms => format!("{} phút trước", ms / 60_000),
    }
}

/// "Lịch hẹn" or "Công việc".
pub fn kind_name(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Appointment => "Lịch hẹn",
        TaskKind::Work => "Công việc",
    }
}

/// Title of the detail pane.
pub fn pane_title(editor: &TaskEditor) -> String {
    let title = editor.task.content.title.trim();
    let kind = kind_name(editor.task.content.kind);
    match (title.is_empty(), editor.task.id.is_none()) {
        (false, _) => title.to_owned(),
        (true, true) => format!("{kind} mới"),
        (true, false) => format!("{kind} chưa đặt tên"),
    }
}

/// The line under the pane's title: the deadline group, and the message it was made from.
pub fn pane_context(editor: &TaskEditor, now_ms: i64) -> String {
    let task = &editor.task;
    if task.id.is_none() {
        return format!("{} mới · chưa lưu", kind_name(task.content.kind));
    }
    let mut line = format!("trong nhóm {}", deadline_group(task, now_ms, &chrono::Local).name());
    if task.content.source.is_some() {
        if let Some(created) = chrono::DateTime::from_timestamp_millis(task.created_at_ms) {
            let created = created.with_timezone(&chrono::Local).format("%d/%m");
            line.push_str(&format!(" · tạo từ tin nhắn {created}"));
        }
    }
    line
}

/// What the bottom of the pane says about saving; `loading` while a job runs.
pub fn pane_status(editor: &TaskEditor, loading: bool) -> &'static str {
    match (editor.dirty(), editor.task.id.is_some()) {
        _ if loading => "Đang lưu…",
        _ if editor.saving() => "Chờ kiểm tra lần lưu trước",
        (true, true) => "Sẽ tự lưu khi bạn ngừng gõ",
        (true, false) => "Có thay đổi chưa lưu",
        (false, true) => "Đã lưu · thay đổi được lưu tự động",
        (false, false) => "Ctrl+S để lưu · Esc để đóng",
    }
}

/// Text of the button that saves.
pub fn save_label(editor: &TaskEditor) -> &'static str {
    match (editor.saving(), editor.task.id.is_none(), editor.task.content.kind) {
        (true, ..) => "Thử lưu lại",
        (false, true, TaskKind::Appointment) => "Tạo lịch hẹn",
        (false, true, TaskKind::Work) => "Tạo công việc",
        (false, false, _) => "Lưu",
    }
}

/// The question before unsaved changes are dropped.
pub fn discard_question(editor: &TaskEditor) -> String {
    let title = editor.task.content.title.trim();
    if title.is_empty() {
        let kind = kind_name(editor.task.content.kind);
        return format!("{kind} này có thay đổi chưa lưu. Lần lưu đã gửi vẫn có thể hoàn tất.");
    }
    format!("“{}” có thay đổi chưa lưu. Lần lưu đã gửi vẫn có thể hoàn tất.", preview(title, 60))
}
