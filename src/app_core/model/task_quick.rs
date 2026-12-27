//! Adding a task from one line: the "Thêm công việc" boxes of the list, the Ctrl+J box and the
//! "Thêm việc con" box.

use std::collections::HashSet;

use chrono::{NaiveDate, NaiveDateTime};

use crate::labels::Label;
use crate::personal_tasks::{PersonalTask, RelatedParty, TaskKind};
use crate::task_editor::TaskEditor;
use crate::ui_core::date_pick::format_field;
use crate::ui_core::put_aside::PutAside;
use crate::ui_core::task_board::TaskGroup;
use crate::ui_core::task_quick_add::{parse_at, QuickTask};
use crate::ui_core::task_words::quick_due;

/// Told of a line that was put aside while its task was being stored.
const MAY_BE_STORED: &str = "Công việc này có thể đã được lưu. Hãy xem danh sách trước khi thêm lại.";

/// Where a quick-added task goes: list, section and parent task.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskPlace {
    pub list: Option<i64>,
    pub section: Option<i64>,
    pub parent: Option<i64>,
}

/// Which "Thêm công việc" box is open: one of a deadline group (`None`: above the list) or one
/// of a section of the open list (`None`: "Chưa xếp mục").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickSlot {
    Group(Option<TaskGroup>),
    Section(Option<i64>),
}

impl QuickSlot {
    /// The deadline day a task added here gets when its line names none.
    pub fn date(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Group(group) => group.and_then(|group| group.quick_date(today)),
            Self::Section(_) => None,
        }
    }

    /// Where a task added here goes while task list `scope` is open.
    pub fn place(self, scope: Option<i64>) -> TaskPlace {
        let section = match self {
            Self::Section(section) => section,
            Self::Group(_) => None,
        };
        TaskPlace { list: scope, section, parent: None }
    }

    pub fn key(self) -> String {
        match self {
            Self::Group(group) => group.map_or("top", TaskGroup::name).to_owned(),
            Self::Section(section) => format!("section-{section:?}"),
        }
    }
}

/// One line to add as a task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuickLine {
    pub text: String,
    /// Deadline day of the box it was typed in.
    pub date: Option<NaiveDate>,
    /// Open the task in the detail pane once it is stored.
    pub open: bool,
    /// False keeps date and time words in the title.
    pub read_when: bool,
    pub related: Vec<RelatedParty>,
    pub place: TaskPlace,
}

/// What a line is understood as, for the chips below it.
pub struct QuickRead {
    pub parsed: QuickTask,
    pub due: Option<NaiveDateTime>,
    /// The line has date or time words, also when they are not read as such.
    pub names_when: bool,
}

fn parse(text: &str, now: NaiveDateTime, labels: &[Label], read_when: bool) -> QuickTask {
    let names: Vec<(i64, &str)> = labels.iter().map(|label| (label.id, label.name.as_str())).collect();
    parse_at(text, now, &names, read_when)
}

impl QuickRead {
    pub fn of(text: &str, date: Option<NaiveDate>, now: NaiveDateTime, labels: &[Label], read_when: bool) -> Self {
        let parsed = parse(text, now, labels, read_when);
        let due = quick_due(&parsed, date, now);
        Self { parsed, due, names_when: parse(text, now, labels, true).has_when() }
    }
}

impl QuickLine {
    /// The task to store and the token of its save.
    ///
    /// # Errors
    /// What the user is told when the line makes no task.
    pub fn task(&self, account: &str, now: NaiveDateTime, labels: &[Label]) -> Result<(String, PersonalTask), String> {
        let parsed = parse(&self.text, now, labels, self.read_when);
        if parsed.title.is_empty() {
            return Err("Nhập tiêu đề công việc, rồi thêm ngày giờ, #nhãn hoặc !ưu tiên nếu cần.".into());
        }
        let due = quick_due(&parsed, self.date, now);
        let mut task = PersonalTask::new(account, TaskKind::Work).map_err(|error| error.to_string())?;
        task.content.title = parsed.title;
        task.label_ids = parsed.label_ids;
        task.related.clone_from(&self.related);
        task.content.list_id = self.place.list;
        task.content.section_id = self.place.section;
        task.content.parent_id = self.place.parent;
        if let Some(priority) = parsed.priority {
            task.content.priority = priority;
        }
        let mut editor = TaskEditor::new(task);
        if let Some(due) = due {
            editor.due = format_field(due);
        }
        editor.prepare_save().map_err(|error| error.to_string())
    }
}

/// The Ctrl+J box.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capture {
    pub text: String,
    /// "Không phải ngày giờ": keep date and time words in the title.
    pub when_off: bool,
    /// The conversation open when the box was opened, and whether to attach it.
    pub thread: Option<RelatedParty>,
    pub link: bool,
    pub error: String,
    pub refocus: bool,
}

impl Capture {
    pub fn new(thread: Option<RelatedParty>) -> Self {
        Self { link: thread.is_some(), thread, refocus: true, ..Self::default() }
    }

    /// Whether the conversation it is about is one of `threads`.
    pub fn is_about(&self, threads: &HashSet<String>) -> bool {
        self.thread.as_ref().is_some_and(|thread| threads.contains(&thread.id))
    }

    pub fn line(&self) -> QuickLine {
        QuickLine {
            text: self.text.trim().to_owned(),
            read_when: !self.when_off,
            related: self.thread.iter().filter(|_| self.link).cloned().collect(),
            ..QuickLine::default()
        }
    }
}

/// The boxes. A line is cleared only once its task is stored.
#[derive(Default)]
pub struct QuickAdd {
    pub slot: Option<QuickSlot>,
    pub text: String,
    pub when_off: bool,
    pub refocus: bool,
    /// Open the task in the detail pane once the save on its way is back.
    pub(super) open_after: bool,
    /// The line on its way. What was typed after it stays in its box.
    pub(super) sent: String,
    pub capture: Option<Capture>,
    /// A save of the Ctrl+J box is on its way; `true` keeps the box open after it.
    pub capture_pending: Option<bool>,
    /// Lines of the Ctrl+J box that the lock or a hidden conversation closed.
    captures_aside: PutAside<Capture>,
    pub subtask_text: String,
    pub subtask_refocus: bool,
}

impl QuickAdd {
    /// Open the box of `slot`.
    pub fn open(&mut self, slot: QuickSlot) {
        self.close();
        self.slot = Some(slot);
        self.refocus = true;
    }

    /// Open the Ctrl+J box with a line that was put aside, unless its conversation is one of `hidden`,
    /// or empty and about `thread`.
    pub(super) fn open_capture(&mut self, thread: Option<RelatedParty>, hidden: &HashSet<String>) {
        let back = self.captures_aside.take(true, |_| true, |capture| capture.is_about(hidden));
        self.capture = Some(back.unwrap_or_else(|| Capture::new(thread)));
    }

    /// Close the Ctrl+J box. The line comes back when it is opened again.
    pub fn put_capture_aside(&mut self) {
        if let Some(capture) = self.capture.take().filter(|capture| !capture.text.trim().is_empty()) {
            let on_its_way = self.capture_pending.is_some() && capture.text.trim() == self.sent;
            let error = if on_its_way { MAY_BE_STORED.to_owned() } else { capture.error };
            self.captures_aside.push(Capture { refocus: true, error, ..capture });
        }
    }

    pub fn close(&mut self) {
        self.slot = None;
        self.clear_line();
    }

    fn clear_line(&mut self) {
        self.text.clear();
        self.when_off = false;
    }

    /// The line typed in `slot`; `open` opens its task afterwards.
    pub fn line(&self, slot: QuickSlot, scope: Option<i64>, open: bool, today: NaiveDate) -> QuickLine {
        QuickLine {
            text: self.text.trim().to_owned(),
            date: slot.date(today),
            open,
            read_when: !self.when_off,
            related: Vec::new(),
            place: slot.place(scope),
        }
    }

    /// The task of a line is stored: empty its box, or close it.
    pub(super) fn stored(&mut self, subtask: bool) {
        let open_after = std::mem::take(&mut self.open_after);
        let capture = self.capture_pending.take();
        let sent = std::mem::take(&mut self.sent);
        let is_sent = |text: &str| text.trim() == sent;
        if subtask {
            if is_sent(&self.subtask_text) {
                self.subtask_text.clear();
            }
            self.subtask_refocus = true;
            return;
        }
        if capture.is_some() {
            self.captures_aside.drop_if(|capture| is_sent(&capture.text));
        }
        match capture {
            Some(keep) if keep || self.capture.as_ref().is_some_and(|capture| !is_sent(&capture.text)) => {
                if let Some(capture) = self.capture.as_mut() {
                    if is_sent(&capture.text) {
                        capture.text.clear();
                    }
                    capture.when_off = false;
                    capture.error.clear();
                    capture.refocus = true;
                }
            }
            Some(_) => self.capture = None,
            None => {
                if is_sent(&self.text) {
                    self.clear_line();
                }
                self.refocus = !open_after;
                if open_after {
                    self.slot = None;
                }
            }
        }
    }
}
