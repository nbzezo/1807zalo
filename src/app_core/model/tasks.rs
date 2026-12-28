//! Personal tasks: what is loaded, the one job that may run at a time and what its answer
//! changes, and the questions asked before a change that carries other tasks along.

use super::task_detail::{Autosave, TaskDetail};
use super::task_files::TaskFiles;
use super::task_quick::{QuickAdd, QuickLine};
use super::task_rows::{shown_tasks, tasks_in_view, ListRows};
use super::task_view::TasksView;
use super::withheld::{FromConversation, Withheld};
use crate::chat::Thread;
use crate::labels::Label;
use crate::personal_notes::NoteAttachment;
use crate::personal_tasks::{PersonalTask, RelatedParty, TaskRepeat, TaskState};
use crate::task_editor::TaskEditor;
use crate::task_lists::{TaskList, TaskSection, TaskView, LIST_COLORS};
use crate::task_work::{duplicate_task, ListOp, TaskJob, TaskPatch, TaskReply, TaskRequest, TaskWork};
use crate::ui_core::note_board::preview;
use crate::ui_core::task_board::{quick_counts, summary_text, QuickView, TaskGrouping};
use std::collections::HashSet;

/// Most tasks one summary message lists.
const SUMMARY_LIMIT: usize = 30;
pub const BUSY: &str = "Đang xử lý công việc khác. Thử lại sau giây lát.";
const NOT_SENT: &str = "Chưa gửi được thao tác công việc. Hãy thử lại.";

/// Id and revision of a task to change.
pub type Target = (i64, i64);

/// Tasks the user asked to delete, kept until the dialog is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteAsk {
    pub targets: Vec<Target>,
    pub body: String,
}

impl DeleteAsk {
    /// The question about `asked`: one task by title or their number, with the attachments and
    /// the subtasks among `tasks` that go with them.
    pub fn new(asked: &[&PersonalTask], tasks: &[PersonalTask]) -> Option<Self> {
        let targets: Vec<Target> = asked.iter().filter_map(|task| task.id.map(|id| (id, task.revision))).collect();
        let name = match asked {
            [] => return None,
            [task] if !task.content.title.trim().is_empty() => format!("“{}”", preview(task.content.title.trim(), 60)),
            [_] => "Công việc này".to_owned(),
            _ => format!("{} công việc", asked.len()),
        };
        let mut body = match asked.iter().map(|task| task.attachments.len()).sum::<usize>() {
            0 => format!("{name} sẽ bị xóa khỏi máy. Không thể khôi phục."),
            files => format!("{name} và {files} tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục."),
        };
        let goes = |task: &&PersonalTask| {
            task.content.parent_id.is_some_and(|parent| targets.iter().any(|(id, _)| *id == parent))
        };
        let children = tasks.iter().filter(goes).count();
        if children > 0 {
            body.push_str(&format!(" Các việc con ({children}) cũng bị xóa."));
        }
        Some(Self { targets, body })
    }

    pub fn title(&self) -> &'static str {
        if self.targets.len() > 1 {
            "Xóa các công việc đã chọn?"
        } else {
            "Xóa công việc này?"
        }
    }
}

/// A change that could carry other tasks along, kept until the user answers.
pub enum FollowAsk {
    /// Saving the detail pane completes a parent whose subtasks are still open.
    Editor { job: TaskJob, auto: bool, title: String, children: Vec<Target> },
    /// Completing a parent whose subtasks are still open.
    Children { target: Target, title: String, children: Vec<Target> },
    /// Moving a task on the timeline that others wait for.
    Dependents { target: Target, days: i64, title: String, dependents: Vec<Target> },
}

/// Wording of a [`FollowAsk`].
#[derive(Debug, PartialEq, Eq)]
pub struct FollowTexts {
    pub title: String,
    pub body: String,
    pub only: &'static str,
    pub all: &'static str,
}

impl FollowAsk {
    pub fn texts(&self) -> FollowTexts {
        match self {
            Self::Children { title, children, .. } | Self::Editor { title, children, .. } => FollowTexts {
                title: format!("Hoàn thành luôn {} việc con?", children.len()),
                body: format!("“{title}” còn {} việc con chưa xong.", children.len()),
                only: "Chỉ việc này",
                all: "Hoàn thành cả việc con",
            },
            Self::Dependents { title, days, dependents, .. } => FollowTexts {
                title: format!("Dời luôn {} việc đang chờ?", dependents.len()),
                body: format!("Các việc chờ “{title}” xong có thể dời theo {days:+} ngày."),
                only: "Chỉ dời việc này",
                all: "Dời cả việc chờ",
            },
        }
    }
}

/// Answer to a [`FollowAsk`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowChoice {
    Neither,
    Only,
    All,
}

/// What a frontend does after an answer of the store, in order.
pub enum Effect {
    Toast(String),
    /// "Đã tạo …", with "Hoàn tác" that removes the task.
    Created {
        text: String,
        account: String,
        id: i64,
        revision: i64,
    },
    /// Show this task in the detail pane.
    Open(Box<TaskEditor>),
    /// The detail pane closed: drop its pictures.
    ClosePane,
    /// Hand this to the worker next.
    Send(TaskJob),
}

fn toast(text: impl Into<String>) -> Effect {
    Effect::Toast(text.into())
}

/// Whether the page can be left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Free,
    /// The detail pane had no changes and closed.
    PaneClosed,
    /// Stay, for this reason.
    Stay(&'static str),
    /// Stay on the Tasks page, which asks about unsaved changes.
    Asks,
}

/// What the user did in the detail pane.
#[derive(Default)]
pub struct PaneInput {
    pub save: bool,
    pub close: bool,
    /// "Bỏ thay đổi" was answered with yes.
    pub discard: bool,
    /// A menu of the pane is open.
    pub menu_open: bool,
}

/// What follows from it.
#[derive(Default)]
pub struct PaneStep {
    pub job: Option<TaskJob>,
    pub closed: bool,
    /// Look again after this many seconds, to save on its own.
    pub wait: Option<f64>,
}

#[derive(Default)]
pub struct Tasks {
    identity: Option<(String, u64)>,
    pub work: TaskWork,
    /// A job is on its way; no other one starts before it is back.
    pub loading: bool,
    pub loaded: bool,
    /// The tasks to show; those of hidden conversations are left out until the PIN is entered.
    pub tasks: Vec<PersonalTask>,
    withheld: Withheld<PersonalTask>,
    pub lists: Vec<TaskList>,
    pub sections: Vec<TaskSection>,
    pub views: Vec<TaskView>,
    pub catalog_loaded: bool,
    pub error: String,
    /// The last job, for "Thử lại".
    pub retry: Option<TaskJob>,
    pub view: TasksView,
    pub detail: TaskDetail,
    pub quick: QuickAdd,
    pub files: TaskFiles,
    pub follow_ask: Option<FollowAsk>,
    /// Subtasks to complete once the save of the detail pane is back.
    then_complete: Vec<Target>,
    pub confirm_delete: Option<DeleteAsk>,
    /// The detail pane closed after a save: put the focus back where it was opened from.
    pub return_focus: bool,
}

fn is_open_once(task: &&PersonalTask) -> bool {
    !task.content.state.terminal() && task.content.repeat == TaskRepeat::Once
}

fn target(task: &PersonalTask) -> Option<Target> {
    task.id.map(|id| (id, task.revision))
}

/// Whether the occurrence of `task` that is due now is late.
fn is_late(task: &PersonalTask, now_ms: i64) -> bool {
    crate::task_work::display_task(task, None, &chrono::Local).is_ok_and(|shown| shown.overdue(now_ms))
}

impl Tasks {
    /// The account changes. An unsaved task stays for its owner.
    pub fn leave_account(&mut self) {
        self.files.clear_images();
        self.detail.leave_account();
        self.view.leave_account();
        self.quick = QuickAdd::default();
        self.invalidate();
        self.identity = None;
        self.return_focus = false;
        self.tasks.clear();
        self.withheld.clear();
        self.lists.clear();
        self.sections.clear();
        self.views.clear();
        self.catalog_loaded = false;
        self.error.clear();
        self.retry = None;
        self.follow_ask = None;
        self.then_complete.clear();
        self.confirm_delete = None;
    }

    /// Tasks changed elsewhere: drop the job on its way and read them again.
    pub fn invalidate(&mut self) {
        self.work.cancel();
        self.quick.open_after = false;
        self.quick.capture_pending = None;
        self.loading = false;
        self.loaded = false;
    }

    /// The app was locked or signed out while a job ran.
    pub fn stop(&mut self) {
        if self.loading {
            self.invalidate();
            self.retry = None;
            self.detail.save_waits = false;
            self.error = "Thao tác đã dừng. Tải lại để xem trạng thái mới nhất.".into();
        }
    }

    /// Whether the tasks belong to another account or session than `account` and `epoch`; the
    /// caller leaves the account then.
    pub fn is_foreign(&self, account: &str, epoch: u64) -> bool {
        !self.identity.as_ref().is_some_and(|(owner, session)| owner == account && *session == epoch)
    }

    pub fn enter_account(&mut self, account: &str, epoch: u64) {
        self.identity = Some((account.to_owned(), epoch));
    }

    /// "Tải lại danh sách".
    pub fn reload(&mut self) {
        self.invalidate();
        self.error.clear();
        self.retry = None;
    }

    /// Whether copies of removed files can be cleaned up now without being asked.
    pub fn cleans_up(&self, account: &str) -> bool {
        !self.loading
            && self.detail.editor.is_none()
            && self.files.cleanup_warning.is_empty()
            && self.files.to_clean(account).is_some()
    }

    /// The job that removes copies of `account`, except those a note uses (`in_notes`).
    pub fn cleanup_job(&mut self, account: &str, in_notes: Vec<NoteAttachment>) -> Option<TaskJob> {
        if self.detail.editor.is_some() || self.files.any_picking() {
            return None;
        }
        let candidates = self.files.to_clean(account)?.clone();
        let mut protected = in_notes;
        protected.extend(self.detail.recovery.live_files(account));
        self.files.cleanup_warning.clear();
        Some(TaskJob::Cleanup { candidates, protected })
    }

    /// What still has to be read: the tasks, the lists, then the events of the open task.
    pub fn wanted_read(&self) -> Option<TaskJob> {
        if self.loading || !self.error.is_empty() {
            return None;
        }
        if !self.loaded {
            return Some(TaskJob::List);
        }
        if !self.catalog_loaded {
            return Some(TaskJob::Lists);
        }
        let id = self.detail.open_id()?;
        let stale = self.detail.events.as_ref().is_none_or(|(shown, _)| *shown != id);
        stale.then_some(TaskJob::Events { id })
    }

    /// Whether `job` can change which reminders are due.
    pub fn moves_reminders(job: &TaskJob) -> bool {
        matches!(job, TaskJob::Save { .. } | TaskJob::Complete { .. } | TaskJob::Period { .. } | TaskJob::Patch { .. })
    }

    /// The request for the next job; `None` while one is on its way.
    pub fn begin(&mut self, account: &str, epoch: u64) -> Option<TaskRequest> {
        if self.loading {
            return None;
        }
        self.quick.open_after = false;
        self.quick.capture_pending = None;
        Some(self.work.begin(account, epoch))
    }

    /// `job` was handed to the worker, or could not be (`sent`).
    pub fn started(&mut self, job: TaskJob, sent: bool) {
        self.retry = Some(job);
        self.loading = sent;
        if !sent {
            self.error = NOT_SENT.into();
        }
    }

    /// Show `editor` in the detail pane.
    pub fn open_editor(&mut self, editor: TaskEditor) {
        if !self.detail.wrote_for(editor.task.id) {
            self.quick.subtask_text.clear();
        }
        if let Some(replaced) = self.detail.editor.take() {
            self.detail.recovery.retain(replaced);
        }
        self.detail.install(editor);
    }

    /// The save of a line typed in one of the boxes.
    ///
    /// # Errors
    /// What the user is told when there is nothing to save, or another job runs.
    pub fn quick_job(&mut self, line: &QuickLine, account: &str, labels: &[Label]) -> Result<TaskJob, String> {
        if self.loading {
            return Err(BUSY.into());
        }
        let (token, task) = line.task(account, chrono::Local::now().naive_local(), labels)?;
        self.error.clear();
        Ok(TaskJob::Save { task: Box::new(task), token })
    }

    /// The save of `line` was started.
    ///
    /// # Errors
    /// It could not be sent.
    pub fn quick_started(&mut self, line: &QuickLine) -> Result<(), String> {
        if !self.loading {
            return Err(NOT_SENT.into());
        }
        self.quick.open_after = line.open;
        self.quick.sent.clone_from(&line.text);
        Ok(())
    }

    /// Whether a task was asked for that is not shown yet.
    pub fn is_opening(&self) -> bool {
        self.detail.editor.is_none() && matches!(self.retry, Some(TaskJob::Open { .. }))
    }

    /// Whether the page may be left; `exiting` when the app closes. `busy_elsewhere` is what a
    /// dialog over the pane (a chooser or image) has to say.
    pub fn may_leave(&mut self, account: &str, exiting: bool, busy_elsewhere: Option<&'static str>) -> Leave {
        if self.is_opening() {
            self.work.cancel();
            self.loading = false;
            self.retry = None;
        }
        if let Some(reason) = busy_elsewhere {
            return Leave::Stay(reason);
        }
        if self.is_picking(account) || (exiting && self.files.any_picking()) {
            return Leave::Stay("Đang xử lý tệp công việc. Hãy chờ hoàn tất rồi thử lại.");
        }
        if self.files.image_loading.is_some() {
            return Leave::Stay("Hãy đóng ảnh hoặc chờ tải ảnh trước khi rời công việc.");
        }
        if let Some(editor) = &self.detail.editor {
            if editor.dirty() || self.loading {
                self.detail.confirm_discard = true;
                return Leave::Asks;
            }
            self.detail.editor = None;
            return Leave::PaneClosed;
        }
        if exiting && self.detail.recovery.has_pending() {
            return Leave::Stay(
                "Còn bản nháp công việc. Đăng nhập đúng tài khoản, hoặc mở hội thoại đang ẩn bằng mã PIN, rồi vào trang Công việc để lưu hoặc bỏ thay đổi trước khi thoát.",
            );
        }
        Leave::Free
    }

    /// Whether files are being picked or copied for the open task.
    pub fn is_picking(&self, account: &str) -> bool {
        self.files.is_picking(account, self.detail.nonce)
    }

    /// Whether another task can take the place of the open one.
    ///
    /// # Errors
    /// Why it cannot.
    pub fn leave_for_other(&mut self, account: &str) -> Result<(), &'static str> {
        if self.detail.editor.as_ref().is_some_and(TaskEditor::dirty) {
            return Err("Hãy lưu hoặc bỏ thay đổi trước khi mở công việc khác.");
        }
        if self.loading || self.is_picking(account) {
            return Err(BUSY);
        }
        self.close_pane();
        Ok(())
    }

    /// Show nothing of the conversations `threads`, which wait for their PIN. A task of them that is
    /// open is put aside, with what is not saved, once a save on its way is back. Returns whether the
    /// detail pane closed.
    pub fn set_hidden(&mut self, threads: &HashSet<String>) -> bool {
        if self.withheld.set_threads(threads, &mut self.tasks) {
            if self.follow_ask.is_some() {
                self.answer_follow_up(FollowChoice::Neither);
            }
            (self.confirm_delete, self.view.send) = (None, None);
            if self.quick.capture.as_ref().is_some_and(|capture| capture.is_about(threads)) {
                self.quick.put_capture_aside();
            }
        }
        let covered = |editor: &&TaskEditor| self.withheld.covers(&editor.task);
        let Some(editor) = self.detail.editor.as_ref().filter(covered) else { return false };
        if self.loading && editor.saving() {
            return false;
        }
        if editor.dirty() {
            self.files.clear_images();
            self.detail.put_aside();
        } else {
            self.close_pane();
            self.detail.confirm_discard = false;
        }
        self.detail.events = None;
        true
    }

    /// An unsaved task `account` left behind, unless it waits for the PIN. One that did comes back
    /// once the page is shown (`on_page`).
    pub fn recovered(&mut self, account: &str, on_page: bool) -> Option<TaskEditor> {
        if self.loading && self.is_opening() {
            return None;
        }
        let withheld = &self.withheld;
        self.detail.recovery.take_shown(account, on_page, |editor| withheld.covers(&editor.task))
    }

    /// Open the Ctrl+J box, about `thread` unless a line was left there.
    pub fn open_capture(&mut self, thread: Option<RelatedParty>) {
        self.quick.open_capture(thread, self.withheld.threads());
    }

    /// Whether `task` must not be shown before the PIN is entered.
    pub fn is_hidden(&self, task: &PersonalTask) -> bool {
        self.withheld.covers(task)
    }

    /// Ask before tasks are deleted. The question also tells of subtasks that are not shown.
    pub fn ask_to_delete(&mut self, ask: Option<DeleteAsk>) {
        let Some(mut ask) = ask else { return };
        let goes = |task: &&PersonalTask| ask.targets.iter().any(|(id, _)| task.parent() == Some(*id));
        let unseen = self.withheld.iter().filter(goes).count();
        if unseen > 0 {
            ask.body.push_str(&format!(" {unseen} việc con từ hội thoại đang ẩn cũng bị xóa."));
        }
        self.confirm_delete = Some(ask);
    }

    /// Name and state of task `id` that another one waits for.
    pub fn waited_for(&self, id: i64) -> (String, bool) {
        match self.tasks.iter().find(|task| task.id == Some(id)) {
            Some(task) => (preview(&task.content.title, 30), task.content.state.terminal()),
            None if self.withheld.holds(Some(id)) => ("Công việc của hội thoại đang ẩn".to_owned(), false),
            None => ("Công việc đã xóa".to_owned(), false),
        }
    }

    /// Close the detail pane, and queue the copies it leaves behind.
    fn close_pane(&mut self) {
        if let Some(editor) = self.detail.editor.take() {
            self.files.queue_cleanup(&editor.task.account_id, editor.file_candidates);
        }
        self.files.clear_images();
    }

    /// Decide what the detail pane does after the user worked in `editor`, which was taken out
    /// of [`TaskDetail::editor`] to draw it and goes back in unless the pane closes. A save asked for
    /// while another job runs waits for its end, unless that job is the same save.
    pub fn settle_pane(&mut self, account: &str, mut editor: TaskEditor, input: PaneInput, now: f64) -> PaneStep {
        let PaneInput { mut save, close, mut discard, menu_open } = input;
        let mut step = PaneStep::default();
        let busy = self.loading || self.is_picking(account);
        let stored = editor.task.id.is_some();
        if close || discard {
            self.detail.save_waits = false;
        }
        if save && self.loading {
            self.detail.save_waits = !editor.saving() || self.detail.autosaving;
        } else if !busy && self.confirm_delete.is_none() {
            save |= std::mem::take(&mut self.detail.save_waits);
        }
        let close_save = close && stored && editor.dirty() && !editor.saving() && !self.loading;
        save |= close_save;
        let auto = !save && !close && !menu_open && {
            match self.detail.autosave(&editor, busy || self.confirm_delete.is_some(), now) {
                Autosave::Rest => false,
                Autosave::After(wait) => {
                    step.wait = Some(wait);
                    false
                }
                Autosave::Now => true,
            }
        };
        if (save || auto) && !busy {
            step.job = self.save_job(&mut editor, auto);
        }
        let lands = (close || save) && stored && self.detail.autosaving && self.loading && !editor.edited_since_sent();
        if lands {
            self.detail.autosaving = false;
            self.detail.save_waits = false;
        }
        let handled = lands || (close_save && step.job.is_some()) || (close && self.follow_ask.is_some());
        if !handled && close {
            if editor.dirty() {
                self.detail.confirm_discard = true;
            } else if !busy {
                discard = true;
            }
        }
        if discard && step.job.is_none() && !busy {
            self.work.cancel();
            self.retry = None;
            self.detail.confirm_discard = false;
            step.closed = true;
            self.detail.editor = Some(editor);
            self.close_pane();
        } else {
            self.detail.editor = Some(editor);
        }
        step
    }

    /// The save of `editor`; asks first when it completes a parent with open subtasks.
    fn save_job(&mut self, editor: &mut TaskEditor, auto: bool) -> Option<TaskJob> {
        let completes = editor.completes();
        let (token, task) = match editor.prepare_save() {
            Ok(operation) => operation,
            Err(error) => {
                if !auto {
                    editor.error = error.to_string();
                }
                return None;
            }
        };
        editor.error.clear();
        self.detail.pending_dismissed = false;
        let job = TaskJob::Save { task: Box::new(task), token };
        let children = editor.task.id.filter(|_| completes).map(|id| self.open_children(id)).unwrap_or_default();
        if children.is_empty() {
            self.detail.autosaving = auto;
            return Some(job);
        }
        self.detail.pending_dismissed = true;
        let title = preview(&editor.task.content.title, 50);
        self.follow_ask = Some(FollowAsk::Editor { job, auto, title, children });
        None
    }

    /// Open subtasks of task `id` that do not repeat.
    fn open_children(&self, id: i64) -> Vec<Target> {
        let children = self.tasks.iter().filter(|task| task.content.parent_id == Some(id));
        children.filter(is_open_once).filter_map(target).collect()
    }

    fn title_of(&self, id: i64) -> String {
        let task = self.tasks.iter().find(|task| task.id == Some(id));
        task.map_or_else(String::new, |task| preview(&task.content.title, 50))
    }

    /// `job` as it can be sent, or `None` when it asks about related tasks first (see
    /// [`Self::follow_ask`]).
    pub fn ask_follow_ups(&mut self, job: TaskJob) -> Option<TaskJob> {
        let finishing = match &job {
            TaskJob::Complete { id, revision, completed: true } => Some((*id, *revision)),
            TaskJob::Patch { targets, patch: TaskPatch::Complete(true) | TaskPatch::State(TaskState::Completed) } => {
                targets.first().copied().filter(|_| targets.len() == 1)
            }
            _ => None,
        };
        if let Some(target) = finishing {
            let children = self.open_children(target.0);
            if !children.is_empty() {
                self.follow_ask = Some(FollowAsk::Children { target, title: self.title_of(target.0), children });
                return None;
            }
        }
        if let TaskJob::Patch { targets, patch: TaskPatch::Shift(days) } = &job {
            if let [moved] = targets.as_slice() {
                let waits = |task: &&PersonalTask| {
                    let content = &task.content;
                    content.after.contains(&moved.0) && (content.due_at_ms.is_some() || content.start_at_ms.is_some())
                };
                let dependents: Vec<Target> =
                    self.tasks.iter().filter(waits).filter(is_open_once).filter_map(target).collect();
                if !dependents.is_empty() {
                    let title = self.title_of(moved.0);
                    self.follow_ask = Some(FollowAsk::Dependents { target: *moved, days: *days, title, dependents });
                    return None;
                }
            }
        }
        Some(job)
    }

    /// The question of [`Self::follow_ask`] was answered.
    pub fn answer_follow_up(&mut self, choice: FollowChoice) -> Option<TaskJob> {
        let with = |target: Target, others: Vec<Target>| -> Vec<Target> {
            let others = others.into_iter().filter(|_| choice == FollowChoice::All);
            std::iter::once(target).chain(others).collect()
        };
        match self.follow_ask.take()? {
            FollowAsk::Editor { .. } if choice == FollowChoice::Neither => {
                if let Some(editor) = self.detail.editor.as_mut() {
                    editor.cancel_save();
                }
                None
            }
            _ if choice == FollowChoice::Neither => None,
            FollowAsk::Editor { job, auto, children, .. } => {
                self.detail.autosaving = auto;
                if choice == FollowChoice::All {
                    self.then_complete = children;
                }
                Some(job)
            }
            FollowAsk::Children { target: (id, revision), .. } if choice == FollowChoice::Only => {
                Some(TaskJob::Complete { id, revision, completed: true })
            }
            FollowAsk::Children { target, children, .. } => {
                Some(TaskJob::Patch { targets: with(target, children), patch: TaskPatch::Complete(true) })
            }
            FollowAsk::Dependents { target, days, dependents, .. } => {
                Some(TaskJob::Patch { targets: with(target, dependents), patch: TaskPatch::Shift(days) })
            }
        }
    }

    /// Whether `job` leaves the open task alone. A bulk change leaves it out; gives back what is
    /// left to send and what the user is told.
    pub fn spare_open_task(&self, job: TaskJob) -> (Option<TaskJob>, Option<&'static str>) {
        let Some(open) = self.detail.open_id() else {
            return (Some(job), None);
        };
        match job {
            TaskJob::Complete { id, .. } | TaskJob::Period { id, .. } if id == open => {
                (None, Some("Công việc này đang mở. Hãy đổi trạng thái trong ngăn chi tiết rồi bấm Lưu."))
            }
            TaskJob::Patch { mut targets, patch } => {
                let before = targets.len();
                targets.retain(|(id, _)| *id != open);
                let told = (targets.len() < before)
                    .then_some("Công việc đang mở được giữ nguyên. Hãy đổi trong cửa sổ chi tiết rồi bấm Lưu.");
                ((!targets.is_empty()).then_some(TaskJob::Patch { targets, patch }), told)
            }
            job => (Some(job), None),
        }
    }

    /// An unsaved copy of the open task.
    ///
    /// # Errors
    /// It has changes that are not saved.
    pub fn duplicate(editor: &TaskEditor) -> Result<PersonalTask, &'static str> {
        if editor.dirty() {
            Err("Hãy lưu thay đổi trước khi nhân bản.")
        } else {
            Ok(duplicate_task(&editor.task))
        }
    }

    // What the page shows.

    /// How many tasks are late, as the badge of the navigation button; empty for none.
    pub fn overdue_badge(&self, now_ms: i64) -> String {
        match self.tasks.iter().filter(|task| is_late(task, now_ms)).count() {
            count if count > 0 && self.loaded => count.to_string(),
            _ => String::new(),
        }
    }

    /// Count the rows of each "Việc của tôi" entry.
    pub fn count_quick(&mut self, now_ms: i64) {
        let rows: Vec<_> = shown_tasks(&self.tasks, &self.view, now_ms)
            .iter()
            .map(|row| (row.deadline, row.is_from_message()))
            .collect();
        self.view.counts = quick_counts(&rows);
    }

    pub fn open_list(&self) -> Option<&TaskList> {
        self.lists.iter().find(|list| Some(list.id) == self.view.scope)
    }

    /// Heading of the page: the open list or entry.
    pub fn heading(&self) -> String {
        match self.open_list() {
            Some(list) => list.name.clone(),
            None if self.view.quick == QuickView::All => "Công việc".to_owned(),
            None => self.view.quick.name().to_owned(),
        }
    }

    /// "8 công việc · 1 quá hạn" beside the heading.
    pub fn view_summary(&self, now_ms: i64) -> String {
        if let Some(list) = self.view.scope {
            let top = |task: &&PersonalTask| task.content.list_id == Some(list) && task.content.parent_id.is_none();
            let tasks: Vec<&PersonalTask> = self.tasks.iter().filter(top).collect();
            let open = tasks.iter().filter(|task| !task.content.state.terminal()).count();
            let late = tasks.iter().filter(|task| is_late(task, now_ms)).count();
            let sections = self.sections.iter().filter(|section| section.list_id == list).count();
            let mut parts = vec![format!("{open} công việc")];
            if sections > 0 {
                parts.push(format!("{sections} mục"));
            }
            if late > 0 {
                parts.push(format!("{late} quá hạn"));
            }
            return parts.join(" · ");
        }
        let count_of = |quick| {
            let at = QuickView::ALL.iter().position(|(view, _)| *view == quick);
            at.map_or(0, |at| self.view.counts[at])
        };
        let count = count_of(self.view.quick);
        let late = count_of(QuickView::Overdue);
        if late > 0 && matches!(self.view.quick, QuickView::All | QuickView::FromMessage) {
            format!("{count} công việc · {late} quá hạn")
        } else {
            format!("{count} công việc")
        }
    }

    /// The tasks shown as one message for a conversation, finished ones only under "Đã xong".
    pub fn summary_message(&self, now_ms: i64) -> String {
        let finished = self.view.effective_quick() == QuickView::Done;
        let shown = tasks_in_view(&self.tasks, &self.view, now_ms);
        let tasks: Vec<&PersonalTask> = shown
            .iter()
            .map(|row| row.task(&self.tasks))
            .filter(|task| finished || !task.content.state.terminal())
            .collect();
        let heading = self.open_list().map_or_else(|| self.view.quick.name().to_owned(), |list| list.name.clone());
        summary_text(&heading, &tasks, &chrono::Local, SUMMARY_LIMIT)
    }

    /// Open top tasks of list `id`, for its count in the left column.
    pub fn list_count(&self, id: i64) -> usize {
        let counts = |task: &&PersonalTask| {
            let content = &task.content;
            content.list_id == Some(id) && content.parent_id.is_none() && !content.state.terminal()
        };
        self.tasks.iter().filter(counts).count()
    }

    /// Color of the next new list.
    pub fn next_list_color(&self) -> [u8; 3] {
        LIST_COLORS[self.lists.len() % LIST_COLORS.len()]
    }

    /// Title and text of the question before list `id` is deleted; `None` when it is gone.
    pub fn delete_list_question(&self, id: i64) -> Option<(String, String)> {
        let list = self.lists.iter().find(|list| list.id == id)?;
        let body = match self.tasks.iter().filter(|task| task.content.list_id == Some(id)).count() {
            0 => "Danh sách chưa có công việc nào.".to_owned(),
            count => format!("{count} công việc sẽ chuyển về Việc của tôi. Không công việc nào bị xóa."),
        };
        Some((format!("Xóa danh sách “{}”?", preview(&list.name, 40)), body))
    }

    /// Rows of the list page.
    ///
    /// # Errors
    /// See [`ListRows::build`].
    pub fn list_rows(&self, labels: &[Label], threads: &[Thread], now_ms: i64) -> Result<ListRows, String> {
        ListRows::build(&self.tasks, &self.sections, &self.view, labels, threads, now_ms)
    }

    /// Put a saved view back.
    ///
    /// # Errors
    /// See [`TasksView::apply`].
    pub fn apply_view(&mut self, view: &TaskView, labels: Option<&[Label]>) -> Result<(), &'static str> {
        self.view.apply(view, &self.lists)?;
        if let Some(labels) = labels {
            self.view.keep_labels(labels);
        }
        Ok(())
    }

    /// The ticked tasks that are still there.
    pub fn picked(&mut self) -> Vec<&PersonalTask> {
        self.view.picked.retain(|id| self.tasks.iter().any(|task| task.id == Some(*id)));
        self.tasks.iter().filter(|task| task.id.is_some_and(|id| self.view.picked.contains(&id))).collect()
    }

    // Answers of the store.

    /// The answer to the last job. `on_page`: the Tasks page is shown. `labels` is the catalog,
    /// once it is read.
    pub fn came(
        &mut self,
        account: &str,
        result: Result<TaskReply, String>,
        on_page: bool,
        labels: Option<&[Label]>,
    ) -> Vec<Effect> {
        self.withheld.put_back(&mut self.tasks);
        let effects = self.answered(account, result, on_page, labels);
        self.withheld.take_out(&mut self.tasks);
        effects
    }

    fn answered(
        &mut self,
        account: &str,
        result: Result<TaskReply, String>,
        on_page: bool,
        labels: Option<&[Label]>,
    ) -> Vec<Effect> {
        self.loading = false;
        self.work.cancel();
        let job = self.retry.take();
        let editor_save = matches!(&job, Some(TaskJob::Save { token, .. }) if self.detail.sent(token));
        let reply = match result {
            Ok(TaskReply::SaveRejected(error)) => {
                self.detail.save_waits = false;
                self.save_failed(&error);
                match self.detail.editor.as_mut().filter(|_| editor_save) {
                    Some(editor) => {
                        editor.error = error;
                        editor.operation = None;
                    }
                    None => self.error = error,
                }
                return Vec::new();
            }
            Err(error) => {
                self.detail.save_waits = false;
                self.save_failed(&error);
                if matches!(job, Some(TaskJob::Cleanup { .. })) {
                    self.files.cleanup_warning =
                        "Chưa dọn được bản sao tệp. Dữ liệu đã lưu được giữ nguyên; bấm Thử dọn tệp lại.".into();
                    return Vec::new();
                }
                match self.detail.editor.as_mut().filter(|_| editor_save) {
                    Some(editor) => editor.error.clone_from(&error),
                    None => self.retry = job,
                }
                self.error = error;
                return Vec::new();
            }
            Ok(reply) => reply,
        };
        if !matches!(reply, TaskReply::Cleaned(..)) && (on_page || !matches!(reply, TaskReply::Opened(_))) {
            self.error.clear();
        }
        match reply {
            TaskReply::SaveRejected(_) => Vec::new(),
            TaskReply::Cleaned(files, errors) => {
                self.files.cleaned(account, &files, errors.is_empty());
                Vec::new()
            }
            TaskReply::Opened(task) if on_page => vec![Effect::Open(Box::new(TaskEditor::new(task)))],
            TaskReply::Opened(_) => Vec::new(),
            TaskReply::Listed(tasks) => {
                self.tasks = tasks;
                self.loaded = true;
                if let Some(labels) = labels {
                    self.view.keep_labels(labels);
                }
                Vec::new()
            }
            TaskReply::Events(id, events) => {
                if matches!(job, Some(TaskJob::Comment { .. })) {
                    self.detail.comment_text.clear();
                }
                self.detail.events = Some((id, events));
                Vec::new()
            }
            TaskReply::Patched { saved, skipped } => {
                let bulk = matches!(&job, Some(TaskJob::Patch { targets, .. }) if targets.len() > 1);
                self.patched(saved, &skipped, bulk).into_iter().map(toast).collect()
            }
            TaskReply::Deleted(id, files) => {
                self.tasks.retain(|task| task.id != Some(id));
                self.files.queue_cleanup(account, files);
                vec![toast("Đã hoàn tác: công việc vừa tạo đã được xóa.")]
            }
            TaskReply::Removed { deleted, files, skipped } => self.removed(account, &deleted, files, &skipped),
            TaskReply::Catalog { lists, sections, created, moved_tasks, views } => {
                (self.lists, self.sections, self.views) = (lists, sections, views);
                self.catalog_loaded = true;
                let op = match job {
                    Some(TaskJob::ListOp(op)) => Some(op),
                    _ => None,
                };
                let told = self.catalog_changed(op, created);
                if self.view.scope.is_some() && self.open_list().is_none() {
                    self.view.scope = None;
                    self.view.grouping = TaskGrouping::Deadline;
                }
                if moved_tasks {
                    self.invalidate();
                }
                told.into_iter().map(Effect::Toast).collect()
            }
            TaskReply::Saved(task) => self.saved(task, editor_save),
        }
    }

    /// A save did not happen: what was to follow it does not either.
    fn save_failed(&mut self, error: &str) {
        self.then_complete.clear();
        self.detail.autosaving = false;
        self.quick.open_after = false;
        if self.quick.capture_pending.take().is_some() {
            if let Some(capture) = self.quick.capture.as_mut() {
                error.clone_into(&mut capture.error);
            }
        }
    }

    fn patched(&mut self, saved: Vec<PersonalTask>, skipped: &[String], bulk: bool) -> Option<String> {
        let count = saved.len();
        for task in saved {
            if let Some(current) = self.tasks.iter_mut().find(|current| current.id == task.id) {
                *current = task;
            }
        }
        if bulk {
            self.view.picked.clear();
        }
        match skipped.first() {
            Some(reason) if !bulk => Some(reason.clone()),
            Some(reason) => Some(format!("Đã cập nhật {count} công việc, bỏ qua {}. {reason}", skipped.len())),
            None => bulk.then(|| format!("Đã cập nhật {count} công việc.")),
        }
    }

    fn removed(
        &mut self,
        account: &str,
        deleted: &[i64],
        files: Vec<NoteAttachment>,
        skipped: &[String],
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.tasks.retain(|task| task.id.is_none_or(|id| !deleted.contains(&id)));
        self.view.picked.retain(|id| !deleted.contains(id));
        if self.detail.open_id().is_some_and(|id| deleted.contains(&id)) {
            self.close_pane();
            effects.push(Effect::ClosePane);
        }
        self.files.queue_cleanup(account, files);
        let count = deleted.len();
        effects.push(Effect::Toast(match skipped.first() {
            Some(reason) if count == 0 => reason.clone(),
            Some(reason) => format!("Đã xóa {count} công việc, giữ lại {}. {reason}", skipped.len()),
            None if count == 1 => "Đã xóa công việc.".into(),
            None => format!("Đã xóa {count} công việc."),
        }));
        effects
    }

    /// The lists, sections or saved views changed through `op`, which made `created`.
    fn catalog_changed(&mut self, op: Option<ListOp>, created: Option<i64>) -> Option<String> {
        match op? {
            ListOp::CreateList { .. } => {
                self.view.list_name = None;
                if let Some(id) = created {
                    self.open_task_list(id);
                }
            }
            ListOp::RenameList { .. } => self.view.list_name = None,
            ListOp::CreateSection { .. } | ListOp::RenameSection { .. } => self.view.section_name = None,
            ListOp::DeleteList { .. } => return Some("Đã xóa danh sách. Công việc của nó được giữ lại.".into()),
            ListOp::DeleteSection { .. } => {
                return Some("Đã xóa mục. Công việc của nó được giữ lại trong danh sách.".into())
            }
            ListOp::SaveView { name, .. } => {
                self.view.view_name = None;
                self.view.active_view = created;
                return Some(format!("Đã lưu bộ lọc “{name}”."));
            }
            ListOp::RenameView { .. } => self.view.view_name = None,
            _ => {}
        }
        None
    }

    /// Open task list `id` in the main area.
    pub fn open_task_list(&mut self, id: i64) {
        self.view.open_list(id);
        self.quick.slot = None;
    }

    /// A task is stored: by the detail pane, or from one of the boxes.
    fn saved(&mut self, task: PersonalTask, by_editor: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.detail.events.as_ref().is_some_and(|(shown, _)| Some(*shown) == task.id) {
            self.detail.events = None;
        }
        match self.tasks.iter_mut().find(|current| current.id == task.id) {
            Some(current) => current.clone_from(&task),
            None => self.tasks.push(task.clone()),
        }
        if by_editor {
            let typed_on = self.detail.editor.as_ref().is_some_and(TaskEditor::edited_since_sent);
            if std::mem::take(&mut self.detail.autosaving) || typed_on {
                if let Some(editor) = self.detail.editor.as_mut() {
                    editor.accept_saved(task);
                }
            } else {
                self.close_pane();
                self.detail.confirm_discard = false;
                self.return_focus = true;
                effects.push(Effect::ClosePane);
            }
            let children = std::mem::take(&mut self.then_complete);
            if !children.is_empty() {
                let patch = TaskPatch::Complete(true);
                effects.push(Effect::Send(TaskJob::Patch { targets: children, patch }));
            }
            return effects;
        }
        let subtask = task.content.parent_id.is_some();
        let open_after = self.quick.open_after;
        self.quick.stored(subtask);
        if self.withheld.covers(&task) {
            return vec![Effect::Toast("Đã lưu công việc.".into())];
        }
        let title = preview(&task.content.title, 60);
        if subtask {
            return vec![Effect::Toast(format!("Đã thêm việc con “{title}”."))];
        }
        if let Some(id) = task.id {
            let (account, revision) = (task.account_id.clone(), task.revision);
            effects.push(Effect::Created { text: format!("Đã tạo “{title}”."), account, id, revision });
        }
        if open_after && self.detail.editor.is_none() {
            effects.push(Effect::Open(Box::new(TaskEditor::new(task))));
        }
        effects
    }
}
