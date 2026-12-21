#[path = "personal_task_editor.rs"]
mod editor;
#[path = "personal_task_files.rs"]
mod files;
use super::*;
use crate::personal_tasks::{PersonalTask, TaskFilter, TaskKind, TaskPriority, TaskState};
use crate::task_calendar::CalendarView;
use crate::task_work::{TaskJob, TaskPatch, TaskReply, TaskRequest, TaskWork};
use super::task_board::{self as board, GroupKey, TaskGroup, TaskGrouping, TaskSort};
use crate::personal_tasks::{RelatedKind, RelatedParty, TaskRepeat};
use std::collections::BTreeSet;

pub(super) struct TasksUi {
    pub menu_open: bool,
    identity: Option<(String, u64)>,
    work: TaskWork,
    loading: bool,
    loaded: bool,
    tasks: Vec<PersonalTask>,
    filter: TaskFilter,
    thread_query: String,
    selected: chrono::NaiveDate,
    date_only: bool,
    page_view: PageView,
    view: CalendarView,
    page: usize,
    quick: QuickView,
    error: String,
    retry: Option<TaskJob>,
    pub(super) editor: Option<crate::task_editor::TaskEditor>,
    recovery: crate::task_editor::TaskRecovery,
    confirm_discard: bool,
    focus_editor: bool,
    opener: Option<Id>,
    return_focus: bool,
    editor_nonce: u64,
    related_query: String,
    pending_source: Option<crate::personal_notes::MessageSource>,
    files: files::TaskFilesUi,
    /// Text of the one-line composer above the list.
    quick_text: String,
    /// A composer save is in flight; its text is cleared only once it is stored.
    quick_pending: bool,
    quick_refocus: bool,
    /// Group whose "Thêm công việc" box is open (`Some(None)`: the no-deadline group).
    quick_slot: Option<Option<TaskGroup>>,
    /// Open the quick-added task in the detail pane once it is stored (Shift+Enter).
    quick_open_after: bool,
    /// Checklist line to focus next frame (a new line from Enter or "Thêm mục").
    focus_check: Option<usize>,
    /// "Ẩn mục đã xong" in the detail pane's checklist.
    hide_done: bool,
    label_query: String,
    /// The "Lần lưu trước chưa có kết quả" dialog was closed for the current attempt.
    pending_dismissed: bool,
    /// "Nhóm theo" and "Sắp xếp" of the list, and whether "Đã xong" is expanded.
    grouping: TaskGrouping,
    sort: TaskSort,
    done_open: bool,
    /// Row the keyboard is on (↑/↓), and whether to scroll it into view this frame.
    cursor: Option<RowKey>,
    scroll_cursor: bool,
    /// Rows of the list page as last drawn, for keyboard stepping.
    visible_keys: Vec<RowKey>,
    /// Put the cursor in the search field next frame ("/").
    focus_search: bool,
    /// Tasks ticked for the bulk bar (series ids).
    picked: BTreeSet<i64>,
    /// "Không phải ngày giờ" in the composer: keep date and time words in the title.
    quick_when_off: bool,
    /// The Ctrl+J box for adding a task from anywhere.
    capture: Option<CaptureUi>,
    /// A Ctrl+J save is in flight; `true` keeps the box open for the next one.
    capture_pending: Option<bool>,
    /// "Xóa công việc…" waiting for confirmation: targets and the dialog's wording.
    pub(super) confirm_delete: Option<DeleteAsk>,
}

/// Tasks the user asked to delete, kept until the dialog is answered.
#[derive(Clone)]
pub(super) struct DeleteAsk {
    pub targets: Vec<(i64, i64)>,
    pub body: String,
}

impl DeleteAsk {
    /// Wording for one task (by title) or a count, with how many attachments go with them.
    pub(super) fn new(tasks: &[&PersonalTask]) -> Option<Self> {
        let targets: Vec<(i64, i64)> = tasks.iter().filter_map(|task| task.id.map(|id| (id, task.revision))).collect();
        let files: usize = tasks.iter().map(|task| task.attachments.len()).sum();
        let name = match tasks {
            [] => return None,
            [task] if !task.content.title.trim().is_empty() => format!("“{}”", note_board::preview(task.content.title.trim(), 60)),
            [_] => "Công việc này".to_owned(),
            _ => format!("{} công việc", tasks.len()),
        };
        let body = if files > 0 {
            format!("{name} và {files} tệp đính kèm sẽ bị xóa khỏi máy. Không thể khôi phục.")
        } else {
            format!("{name} sẽ bị xóa khỏi máy. Không thể khôi phục.")
        };
        Some(Self { targets, body })
    }
}

/// Page layout: list, board by state, or calendar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PageView {
    List,
    Board,
    Calendar,
}

/// One row of the list: the task (series) id and the occurrence it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowKey {
    id: i64,
    at: Option<i64>,
}

/// The Ctrl+J box.
struct CaptureUi {
    text: String,
    when_off: bool,
    /// Attach the conversation that was open when the box was opened.
    link: bool,
    thread: Option<RelatedParty>,
    error: String,
    refocus: bool,
}

impl Default for TasksUi {
    fn default() -> Self {
        Self {
            menu_open: false,
            identity: None,
            work: TaskWork::default(),
            loading: false,
            loaded: false,
            tasks: Vec::new(),
            filter: TaskFilter::default(),
            thread_query: String::new(),
            selected: chrono::Local::now().date_naive(),
            date_only: false,
            page_view: PageView::List,
            view: CalendarView::Month,
            page: 0,
            quick: QuickView::All,
            error: String::new(),
            retry: None,
            editor: None,
            recovery: crate::task_editor::TaskRecovery::default(),
            confirm_discard: false,
            focus_editor: false,
            opener: None,
            return_focus: false,
            editor_nonce: 0,
            related_query: String::new(),
            pending_source: None,
            files: files::TaskFilesUi::default(),
            quick_text: String::new(),
            quick_pending: false,
            quick_refocus: false,
            quick_slot: None,
            quick_open_after: false,
            focus_check: None,
            hide_done: false,
            label_query: String::new(),
            pending_dismissed: false,
            grouping: TaskGrouping::Deadline,
            sort: TaskSort::Deadline,
            done_open: false,
            cursor: None,
            scroll_cursor: false,
            visible_keys: Vec::new(),
            focus_search: false,
            picked: BTreeSet::new(),
            quick_when_off: false,
            capture: None,
            capture_pending: None,
            confirm_delete: None,
        }
    }
}

impl ZaloGuiApp {
    pub(in crate::gui) fn open_reminded_task(&mut self, task: PersonalTask) {
        if self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.task.id == task.id && editor.task.account_id == task.account_id) {
            self.page = Page::Tasks;
        } else { self.install_task_editor(crate::task_editor::TaskEditor::new(task)); }
    }

    pub(super) fn close_tasks_for_identity_change(&mut self) {
        self.close_task_history();
        self.clear_task_images();
        if let Some(editor) = self.tasks_ui.editor.take() {
            self.tasks_ui.recovery.retain(editor);
        }
        self.tasks_ui.confirm_discard = false;
        self.tasks_ui.pending_source = None;
        self.tasks_ui.opener = None;
        self.tasks_ui.return_focus = false;
        self.tasks_ui.work.cancel();
        self.tasks_ui.quick_pending = false;
        self.tasks_ui.quick_open_after = false;
        self.tasks_ui.quick_slot = None;
        self.tasks_ui.quick_text.clear();
        self.tasks_ui.quick_when_off = false;
        self.tasks_ui.picked.clear();
        self.tasks_ui.cursor = None;
        self.tasks_ui.visible_keys.clear();
        self.tasks_ui.capture = None;
        self.tasks_ui.capture_pending = None;
        self.tasks_ui.identity = None;
        self.leave_page(Page::Tasks);
        self.tasks_ui.loading = false;
        self.tasks_ui.loaded = false;
        self.tasks_ui.tasks.clear();
        self.tasks_ui.filter = TaskFilter::default();
        self.tasks_ui.thread_query.clear();
        self.tasks_ui.selected = chrono::Local::now().date_naive();
        self.tasks_ui.date_only = false;
        self.tasks_ui.page = 0;
        self.tasks_ui.quick = QuickView::All;
        self.tasks_ui.error.clear();
        self.tasks_ui.retry = None;
    }

    pub(super) fn invalidate_tasks(&mut self) {
        self.tasks_ui.work.cancel();
        self.tasks_ui.quick_pending = false;
        self.tasks_ui.loading = false;
        self.tasks_ui.loaded = false;
    }

    pub(super) fn task_overdue_badge(&self) -> String {
        if !self.tasks_ui.loaded {
            return String::new();
        }
        let count = self
            .tasks_ui
            .tasks
            .iter()
            .filter(|t| crate::task_work::display_task(t, None, &chrono::Local).is_ok_and(|item| item.overdue(chrono::Utc::now().timestamp_millis())))
            .count();
        if count == 0 {
            String::new()
        } else {
            count.to_string()
        }
    }

    fn task_request_current(&self, request: &TaskRequest) -> bool {
        !self.app_locked
            && self.tasks_ui.work.accepts(
                request,
                &self.user_uin,
                self.active_account_epoch,
                self.is_logged_in,
                self.account_switch_in_flight,
            )
            && request.account == crate::account_manager::active_uin()
            && request.epoch == crate::account_manager::account_epoch()
    }

    fn send_task_job(&mut self, job: TaskJob) {
        if self.tasks_ui.loading
            || !self.is_logged_in
            || self.account_switch_in_flight
            || self.app_locked
        {
            return;
        }
        self.tasks_ui.quick_pending = false;
        self.tasks_ui.quick_open_after = false;
        self.tasks_ui.capture_pending = None;
        if matches!(job, TaskJob::Save { .. } | TaskJob::Complete { .. } | TaskJob::Period { .. } | TaskJob::Patch { .. }) { self.invalidate_note_reminder_reads(); }
        let request = self
            .tasks_ui
            .work
            .begin(&self.user_uin, self.active_account_epoch);
        if !self.task_request_current(&request) {
            return;
        }
        self.tasks_ui.retry = Some(job.clone());
        self.tasks_ui.loading = WORKER_TX
            .get()
            .is_some_and(|tx| tx.send(WorkerCmd::PersonalTask { request, job }).is_ok());
        if !self.tasks_ui.loading {
            self.tasks_ui.error = "Chưa gửi được thao tác công việc. Hãy thử lại.".into();
        }
    }

    pub(super) fn tick_personal_tasks(&mut self) {
        if !self.is_logged_in || self.account_switch_in_flight || self.app_locked {
            self.clear_task_images();
            if self.tasks_ui.loading {
                self.invalidate_tasks();
                self.tasks_ui.retry = None;
                self.tasks_ui.error =
                    "Thao tác đã dừng. Tải lại để xem trạng thái mới nhất.".into();
            }
            return;
        }
        let identity = (self.user_uin.clone(), self.active_account_epoch);
        if self.tasks_ui.identity.as_ref() != Some(&identity) {
            self.close_tasks_for_identity_change();
            self.tasks_ui.identity = Some(identity);
        }
        if self.tasks_ui.editor.is_none() {
            if let Some(editor) = self.tasks_ui.recovery.take(&self.user_uin) {
                self.install_task_editor(editor);
            }
        }
        if !self.tasks_ui.loading && self.tasks_ui.editor.is_none()
            && self.tasks_ui.files.cleanup_warning.is_empty()
            && self.tasks_ui.files.pending.contains_key(&self.user_uin) {
            self.start_task_file_cleanup();
            return;
        }
        if !self.tasks_ui.loaded && !self.tasks_ui.loading && self.tasks_ui.error.is_empty() {
            self.send_task_job(TaskJob::List);
        }
    }

    pub(super) fn accept_personal_task(
        &mut self,
        request: TaskRequest,
        result: Result<TaskReply, String>,
    ) {
        if !self.task_request_current(&request) {
            return;
        }
        self.tasks_ui.loading = false;
        self.tasks_ui.work.cancel();
        let quick = std::mem::take(&mut self.tasks_ui.quick_pending);
        let open_after = std::mem::take(&mut self.tasks_ui.quick_open_after);
        let capture = self.tasks_ui.capture_pending.take();
        if let (Some(box_), Err(error) | Ok(TaskReply::SaveRejected(error))) = (self.tasks_ui.capture.as_mut(), &result) {
            if capture.is_some() {
                box_.error = error.clone();
            }
        }
        match result {
            Ok(TaskReply::Cleaned(candidates, errors)) => {
                if errors.is_empty() {
                    if let Some(pending) = self.tasks_ui.files.pending.get_mut(&request.account) {
                        pending.retain(|file| !candidates.contains(file));
                        if pending.is_empty() { self.tasks_ui.files.pending.remove(&request.account); }
                    }
                    self.tasks_ui.files.cleanup_warning.clear();
                } else {
                    self.tasks_ui.files.cleanup_warning = "Chưa dọn được một số bản sao tệp. Bấm Thử dọn tệp lại.".into();
                }
                self.tasks_ui.retry = None;
            }
            Ok(TaskReply::SaveRejected(error)) => {
                match self.tasks_ui.editor.as_mut() {
                    Some(editor) if !quick => {
                        editor.error = error;
                        editor.operation = None;
                    }
                    _ => self.tasks_ui.error = error,
                }
                self.tasks_ui.retry = None;
            }
            Ok(TaskReply::Opened(task)) => {
                self.tasks_ui.retry = None;
                if self.page != Page::Tasks { return; }
                self.tasks_ui.error.clear();
                self.install_task_editor(crate::task_editor::TaskEditor::new(task));
            }
            Ok(TaskReply::Patched { saved, skipped }) => {
                let bulk = matches!(&self.tasks_ui.retry, Some(TaskJob::Patch { targets, .. }) if targets.len() > 1);
                let count = saved.len();
                for task in saved {
                    if let Some(current) = self.tasks_ui.tasks.iter_mut().find(|t| t.id == task.id) {
                        *current = task;
                    }
                }
                if bulk {
                    self.tasks_ui.picked.clear();
                }
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
                match skipped.first() {
                    Some(reason) if !bulk => self.show_toast(reason.clone()),
                    Some(reason) => self.show_toast(format!("Đã cập nhật {count} công việc, bỏ qua {}. {reason}", skipped.len())),
                    None if bulk => self.show_toast(format!("Đã cập nhật {count} công việc.")),
                    None => {}
                }
            }
            Ok(TaskReply::Deleted(id, files)) => {
                self.tasks_ui.tasks.retain(|task| task.id != Some(id));
                self.queue_task_file_cleanup(&request.account, files);
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
                self.show_toast("Đã hoàn tác: công việc vừa tạo đã được xóa.");
            }
            Ok(TaskReply::Removed { deleted, files, skipped }) => {
                self.tasks_ui.tasks.retain(|task| task.id.is_none_or(|id| !deleted.contains(&id)));
                for id in &deleted {
                    self.tasks_ui.picked.remove(id);
                }
                if self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.task.id.is_some_and(|id| deleted.contains(&id))) {
                    if let Some(editor) = self.tasks_ui.editor.take() {
                        self.queue_task_file_cleanup(&editor.task.account_id, editor.file_candidates.clone());
                    }
                    self.clear_task_images();
                }
                self.queue_task_file_cleanup(&request.account, files);
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
                let count = deleted.len();
                match skipped.first() {
                    Some(reason) if count == 0 => self.show_toast(reason.clone()),
                    Some(reason) => self.show_toast(format!("Đã xóa {count} công việc, giữ lại {}. {reason}", skipped.len())),
                    None if count == 1 => self.show_toast("Đã xóa công việc."),
                    None => self.show_toast(format!("Đã xóa {count} công việc.")),
                }
            }
            Ok(TaskReply::Listed(tasks)) => {
                self.tasks_ui.tasks = tasks;
                if self.acct.profile.shared_labels.ready {
                    self.tasks_ui.filter.labels.retain(|id| {
                        self.acct.profile.shared_labels
                            .catalog
                            .iter()
                            .any(|label| label.id == *id)
                    });
                }
                self.tasks_ui.loaded = true;
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
            }
            Ok(TaskReply::Saved(task)) => {
                let editor_save = matches!(self.tasks_ui.retry, Some(TaskJob::Save { .. })) && !quick;
                if quick {
                    match capture {
                        Some(true) => {
                            if let Some(box_) = self.tasks_ui.capture.as_mut() {
                                box_.text.clear();
                                box_.when_off = false;
                                box_.error.clear();
                                box_.refocus = true;
                            }
                        }
                        Some(false) => self.tasks_ui.capture = None,
                        None => {
                            self.tasks_ui.quick_text.clear();
                            self.tasks_ui.quick_when_off = false;
                            self.tasks_ui.quick_refocus = !open_after;
                            if open_after {
                                self.tasks_ui.quick_slot = None;
                            }
                        }
                    }
                    if let Some(id) = task.id {
                        let text = format!("Đã tạo “{}”.", note_board::preview(&task.content.title, 60));
                        self.show_toast_with_undo(text, super::UndoAction::DeleteTask { account: task.account_id.clone(), id, revision: task.revision });
                    }
                    if open_after && self.tasks_ui.editor.is_none() {
                        self.install_task_editor(crate::task_editor::TaskEditor::new(task.clone()));
                    }
                }
                if let Some(current) = self.tasks_ui.tasks.iter_mut().find(|t| t.id == task.id) {
                    *current = task;
                } else {
                    self.tasks_ui.tasks.push(task);
                }
                if editor_save {
                    if let Some(editor) = self.tasks_ui.editor.take() {
                        self.queue_task_file_cleanup(&editor.task.account_id, editor.file_candidates);
                    }
                    self.clear_task_images();
                    self.tasks_ui.confirm_discard = false;
                    self.tasks_ui.return_focus = true;
                }
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
            }
            Err(error) => {
                if matches!(self.tasks_ui.retry, Some(TaskJob::Cleanup { .. })) {
                    self.tasks_ui.files.cleanup_warning = "Chưa dọn được bản sao tệp. Dữ liệu đã lưu được giữ nguyên; bấm Thử dọn tệp lại.".into();
                    self.tasks_ui.retry = None;
                    return;
                }
                if matches!(self.tasks_ui.retry, Some(TaskJob::Save { .. })) && !quick {
                    if let Some(editor) = self.tasks_ui.editor.as_mut() {
                        editor.error = error.clone();
                    }
                    self.tasks_ui.retry = None;
                }
                self.tasks_ui.error = error;
            }
        }
    }

    /// Whether the Ctrl+J quick-add window is open.
    pub(super) fn task_capture_open(&self) -> bool {
        self.tasks_ui.capture.is_some()
    }

    /// Close the Ctrl+J quick-add window (Esc through the overlay stack).
    pub(super) fn close_task_capture(&mut self) {
        self.tasks_ui.capture = None;
    }

    pub(super) fn nav_open_tasks(&mut self) {
        if !self.flush_personal_note() {
            return;
        }
        self.page = Page::Tasks;
    }

    pub(super) fn render_personal_tasks(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let mut actions = TaskActions::default();
        let now = chrono::Utc::now().timestamp_millis();
        self.render_task_editor(ctx, pal);
        let list_enabled = self.tasks_ui.editor.is_none() || !controls::pane_modal(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_app).inner_margin(Margin::symmetric(20.0, 16.0)))
            .show(ctx, |ui| {
                let salt = ("tasks", self.user_uin.clone(), self.active_account_epoch);
                ui.push_id(salt, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.add_enabled_ui(
                        !self.account_switch_in_flight && list_enabled,
                        |ui| {
                            self.tasks_header(ui, pal, &mut actions);
                            self.tasks_notices(ui, pal, &mut actions);
                            if self.tasks_toolbar(ui, pal, now) {
                                self.tasks_ui.page = 0;
                            }
                            match self.tasks_ui.page_view {
                                PageView::Calendar => self.tasks_calendar(ui, pal, now, &mut actions),
                                PageView::Board => self.tasks_board(ui, pal, now, &mut actions),
                                PageView::List => self.tasks_list(ui, pal, now, &mut actions),
                            }
                        },
                    );
                });
            });
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) && !self.tasks_ui.loading {
            actions.create = Some(TaskKind::Work);
        }
        self.tasks_ui.picked.retain(|id| self.tasks_ui.tasks.iter().any(|task| task.id == Some(*id)));
        if self.tasks_ui.page_view != PageView::Calendar && !self.tasks_ui.picked.is_empty() {
            self.task_bulk_bar(ctx, pal, &mut actions);
        }
        if list_enabled && self.tasks_ui.page_view == PageView::List {
            self.task_list_keys(ctx, &mut actions);
        }
        if let Some(id) = actions.pick {
            if !self.tasks_ui.picked.remove(&id) {
                self.tasks_ui.picked.insert(id);
            }
        }
        if let Some(key) = actions.cursor_to {
            self.tasks_ui.cursor = Some(key);
        }
        if let (Some((targets, _)), Some(editor)) = (&mut actions.patch, &self.tasks_ui.editor) {
            let before = targets.len();
            targets.retain(|(id, _)| editor.task.id != Some(*id));
            if targets.len() < before {
                self.show_toast("Công việc đang mở được giữ nguyên. Hãy đổi trong cửa sổ chi tiết rồi bấm Lưu.");
            }
            if targets.is_empty() {
                actions.patch = None;
            }
        }
        let opens_editor = actions.quick.as_ref().is_some_and(|quick| quick.open);
        if (actions.create.is_some() || actions.edit.is_some() || actions.duplicate.is_some() || opens_editor) && self.tasks_ui.editor.is_some() && !self.guard_task_editor(false) {
            if opens_editor { actions.quick = None; }
            actions.create = None;
            actions.edit = None;
            actions.duplicate = None;
        }
        if actions.copied {
            self.show_toast("Đã sao chép nội dung công việc.");
        }
        if let Some(ask) = actions.delete.take() {
            self.tasks_ui.confirm_delete = Some(ask);
        }
        self.render_task_delete_confirm(ctx, pal);
        if let (Some(TaskJob::Complete { id, .. } | TaskJob::Period { id, .. }), Some(editor)) = (&actions.completion, &self.tasks_ui.editor) {
            if editor.task.id == Some(*id) {
                actions.completion = None;
                self.show_toast("Công việc này đang mở. Hãy đổi trạng thái trong ngăn chi tiết rồi bấm Lưu.");
            }
        }
        if actions.cleanup {
            self.start_task_file_cleanup();
        } else if let Some(kind) = actions.create {
            match PersonalTask::new(&self.user_uin, kind) {
                Ok(task) => self.install_task_editor(crate::task_editor::TaskEditor::new(task)),
                Err(error) => self.tasks_ui.error = error.to_string(),
            }
        } else if let Some((id, opener)) = actions.edit {
            self.tasks_ui.opener = Some(opener);
            self.send_task_job(TaskJob::Open { id });
        } else if actions.reload {
            self.invalidate_tasks();
            self.tasks_ui.error.clear();
            self.tasks_ui.retry = None;
        } else if let Some(quick) = actions.quick {
            if let Err(error) = self.save_quick_task(&quick.text, quick.date, quick.open, quick.read_when, Vec::new()) {
                self.tasks_ui.error = error;
            }
        } else if let Some(copy) = actions.duplicate {
            self.install_task_editor(crate::task_editor::TaskEditor::new(copy));
            self.show_toast("Đã tạo bản sao. Bấm Lưu để giữ.");
        } else if let Some(source) = actions.source {
            self.jump_to_task_source(&source);
        } else if let Some((targets, patch)) = actions.patch {
            self.send_task_job(TaskJob::Patch { targets, patch });
        } else if let Some(job) = actions.retry.or(actions.completion) {
            self.send_task_job(job);
        }
        if self.tasks_ui.return_focus {
            self.tasks_ui.return_focus = false;
            if let Some(opener) = self.tasks_ui.opener.take() {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
        }
    }

    /// Store a task typed in a group's "Thêm công việc" box or the Ctrl+J box; the text stays
    /// until the save succeeds. A line without a date takes `group_date` (the group the box sits
    /// in). `open_after` opens the new task in the detail pane once stored (Shift+Enter);
    /// `read_when: false` keeps date and time words in the title; `related` links conversations.
    fn save_quick_task(&mut self, text: &str, group_date: Option<chrono::NaiveDate>, open_after: bool, read_when: bool, related: Vec<RelatedParty>) -> Result<(), String> {
        if self.tasks_ui.loading {
            return Err("Đang xử lý công việc khác. Thử lại sau giây lát.".into());
        }
        let now = chrono::Local::now().naive_local();
        let labels: Vec<(i64, &str)> = self.acct.profile.shared_labels.catalog.iter().map(|label| (label.id, label.name.as_str())).collect();
        let parsed = super::task_quick_add::parse_at(text, now, &labels, read_when);
        if parsed.title.is_empty() {
            return Err("Nhập tiêu đề công việc, rồi thêm ngày giờ, #nhãn hoặc !ưu tiên nếu cần.".into());
        }
        let mut task = PersonalTask::new(&self.user_uin, TaskKind::Work).map_err(|error| error.to_string())?;
        task.content.title = parsed.title.clone();
        task.label_ids = parsed.label_ids.clone();
        task.related = related;
        if let Some(priority) = parsed.priority {
            task.content.priority = priority;
        }
        let mut editor = crate::task_editor::TaskEditor::new(task);
        if let Some(due) = quick_due(&parsed, group_date, now) {
            editor.due = super::date_pick::format_field(due);
        }
        let (token, task) = editor.prepare_save().map_err(|error| error.to_string())?;
        self.tasks_ui.error.clear();
        self.send_task_job(TaskJob::Save { task: Box::new(task), token });
        if !self.tasks_ui.loading {
            return Err("Chưa gửi được thao tác công việc. Hãy thử lại.".into());
        }
        self.tasks_ui.quick_pending = true;
        self.tasks_ui.quick_open_after = open_after;
        Ok(())
    }

    /// Undo of a quick add from its toast: remove the task again.
    pub(super) fn undo_task_create(&mut self, account: &str, id: i64, revision: i64) {
        if account != self.user_uin {
            return;
        }
        if self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.task.id == Some(id)) {
            self.show_toast("Công việc đang mở trong ngăn chi tiết. Đóng ngăn rồi xóa nếu cần.");
            return;
        }
        self.send_task_job(TaskJob::Delete { id, revision });
    }

    /// "Thêm công việc" row at the end of a group (or above the list when it is not grouped by
    /// deadline); once clicked, the Trello-style box: Enter adds and keeps it open, Shift+Enter
    /// or "Mở chi tiết" adds and opens the detail pane.
    fn task_quick_add(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, slot: Option<TaskGroup>, actions: &mut TaskActions) {
        let now = chrono::Local::now().naive_local();
        let group_date = slot.and_then(|group| group.quick_date(now.date()));
        if self.tasks_ui.quick_slot != Some(slot) {
            let response = ui.add(egui::Button::new(RichText::new(format!("{} Thêm công việc", lucide::PLUS)).role(TextRole::Label).color(pal.text_secondary)).frame(false))
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                self.tasks_ui.quick_slot = Some(slot);
                self.tasks_ui.quick_text.clear();
                self.tasks_ui.quick_when_off = false;
                self.tasks_ui.quick_refocus = true;
            }
            return;
        }
        let enabled = !self.tasks_ui.loading;
        let id = Id::new(("task_quick_add", &self.user_uin, slot.map_or("top", TaskGroup::name)));
        let focused = ui.memory(|memory| memory.has_focus(id));
        let mut submit = None;
        let mut cancel = false;
        egui::Frame::none()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, if focused { pal.primary } else { pal.border }))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let response = ui
                    .add_enabled(
                        enabled,
                        egui::TextEdit::singleline(&mut self.tasks_ui.quick_text)
                            .id(id)
                            .frame(false)
                            .hint_text("Nhập tiêu đề… vd: Gọi khách mai 9h #khách !cao")
                            .desired_width(ui.available_width()),
                    )
                    .named("Tiêu đề công việc mới");
                if self.tasks_ui.quick_refocus && enabled {
                    self.tasks_ui.quick_refocus = false;
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = Some(ui.input(|input| input.modifiers.shift));
                }
                if response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                let text = self.tasks_ui.quick_text.trim().to_owned();
                quick_preview(ui, pal, &self.acct.profile.shared_labels.catalog, &text, group_date, now, &mut self.tasks_ui.quick_when_off);
                ui.horizontal(|ui| {
                    let ready = enabled && !text.is_empty();
                    if controls::primary_button(ui, pal, "Thêm", ready).on_hover_text("Enter").clicked() {
                        submit = Some(false);
                    }
                    if controls::text_button(ui, pal, None, "Mở chi tiết", ready).on_hover_text("Shift+Enter").clicked() {
                        submit = Some(true);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, pal, lucide::X, "Hủy thêm nhanh (Esc)", true).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
        if cancel {
            self.tasks_ui.quick_slot = None;
            self.tasks_ui.quick_text.clear();
            self.tasks_ui.quick_when_off = false;
            return;
        }
        let text = self.tasks_ui.quick_text.trim();
        if let Some(open) = submit.filter(|_| !text.is_empty()) {
            actions.quick = Some(QuickSubmit { text: text.to_owned(), date: group_date, open, read_when: !self.tasks_ui.quick_when_off });
        }
    }

    /// Title and item count, then (right to left) the split "Tạo ▾" button and the view switch.
    fn tasks_header(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let wide = ui.available_width() >= HEADER_ONE_ROW;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Công việc").font(role_font_weighted(TextRole::Heading, Weight::SemiBold)));
            if self.tasks_ui.loaded {
                ui.label(RichText::new(format!("{} mục", self.tasks_ui.tasks.len())).role(TextRole::Label).color(pal.text_muted));
            }
            if self.tasks_ui.loading {
                ui.spinner();
                ui.label(RichText::new("Đang xử lý công việc…").role(TextRole::Label).color(pal.text_secondary));
            }
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.tasks_header_controls(ui, pal, actions));
            }
        });
        if !wide {
            ui.horizontal_wrapped(|ui| self.tasks_header_controls(ui, pal, actions));
        }
    }

    /// "Tạo ▾" (text: new task; arrow: Công việc, Lịch hẹn, Tải lại danh sách) and the view switch.
    fn tasks_header_controls(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let enabled = !self.tasks_ui.loading;
        let (create, menu) = controls::split_button(ui, pal, "Tạo", enabled, |ui| {
            if controls::menu_item(ui, pal, Some(lucide::SQUARE_CHECK), "Công việc", Some("Ctrl+N"), true, false).clicked() {
                actions.create = Some(TaskKind::Work);
                ui.memory_mut(|memory| memory.close_popup());
            }
            if controls::menu_item(ui, pal, Some(lucide::CALENDAR_CLOCK), "Lịch hẹn", None, true, false).clicked() {
                actions.create = Some(TaskKind::Appointment);
                ui.memory_mut(|memory| memory.close_popup());
            }
            ui.separator();
            if controls::menu_item(ui, pal, Some(lucide::REFRESH), "Tải lại danh sách", None, true, false).clicked() {
                actions.reload = true;
                ui.memory_mut(|memory| memory.close_popup());
            }
        });
        let _ = menu;
        if create.on_hover_text("Tạo công việc (Ctrl+N)").clicked() {
            actions.create = Some(TaskKind::Work);
        }
        if actions.create.is_some() {
            self.tasks_ui.opener = Some(Id::new("task_create_button"));
        }
        if controls::segmented(ui, pal, &mut self.tasks_ui.page_view, &[(PageView::List, "Danh sách"), (PageView::Board, "Bảng"), (PageView::Calendar, "Lịch")]) {
            self.tasks_ui.cursor = None;
        }
    }

    fn tasks_notices(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let pending = self.tasks_ui.files.pending.contains_key(&self.user_uin);
        if pending || !self.tasks_ui.files.cleanup_warning.is_empty() {
            let text = if self.tasks_ui.files.cleanup_warning.is_empty() {
                "Còn bản sao tệp chưa dọn. Dữ liệu đã lưu được giữ nguyên."
            } else {
                self.tasks_ui.files.cleanup_warning.as_str()
            };
            let enabled = !self.tasks_ui.loading && self.tasks_ui.editor.is_none();
            let clicked = ui
                .add_enabled_ui(enabled, |ui| controls::notice(ui, pal, controls::Tone::Warning, text, pending.then_some("Thử dọn tệp lại")))
                .inner;
            actions.cleanup |= clicked;
        }
        if !self.tasks_ui.error.is_empty() {
            let action = self.tasks_ui.retry.is_some().then_some("Thử lại");
            let clicked = ui
                .add_enabled_ui(!self.tasks_ui.loading, |ui| controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.error, action))
                .inner;
            if clicked {
                actions.retry = self.tasks_ui.retry.clone();
            }
        }
    }

    /// Search plus one "Bộ lọc" button whose popover holds every filter; the button shows how
    /// many filters are on. Returns true when a filter changed.
    fn tasks_toolbar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64) -> bool {
        let mut changed = false;
        let shown = crate::task_work::visible_indices(&self.tasks_ui.tasks, &self.tasks_ui.filter, None, now, &chrono::Local).len();
        let focus_search = std::mem::take(&mut self.tasks_ui.focus_search);
        let list_view = self.tasks_ui.page_view == PageView::List;
        let grouping = &mut self.tasks_ui.grouping;
        let sort = &mut self.tasks_ui.sort;
        let filter = &mut self.tasks_ui.filter;
        let catalog = &self.acct.profile.shared_labels.catalog;
        let threads = &self.acct.thread_data.threads;
        let thread_query = &mut self.tasks_ui.thread_query;
        let active = usize::from(!filter.states.is_empty())
            + usize::from(!filter.priorities.is_empty())
            + usize::from(!filter.labels.is_empty())
            + usize::from(filter.thread_id.is_some());
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 120.0).clamp(160.0, 420.0);
            let search = controls::search_field(ui, pal, &mut filter.query, "Tìm tiêu đề, mô tả, checklist (/)", "Tìm công việc", width);
            if focus_search {
                search.request_focus();
            }
            changed |= search.changed();
            controls::chip_menu(ui, pal, "Bộ lọc", active, |ui| {
                ui.set_width(300.0);
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                filter_heading(ui, pal, "Trạng thái");
                ui.horizontal_wrapped(|ui| {
                    let open = [TaskState::Todo, TaskState::Doing, TaskState::Waiting];
                    let closed = [TaskState::Completed, TaskState::Cancelled];
                    changed |= filter_group(ui, pal, &mut filter.states, &open, "Chưa xong");
                    for state in open {
                        changed |= filter_toggle(ui, pal, &mut filter.states, state, state_name(state), None);
                    }
                    changed |= filter_group(ui, pal, &mut filter.states, &closed, "Đã xong");
                });
                filter_heading(ui, pal, "Ưu tiên");
                ui.horizontal_wrapped(|ui| {
                    for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
                        changed |= filter_toggle(ui, pal, &mut filter.priorities, priority, priority_name(priority), None);
                    }
                });
                filter_heading(ui, pal, "Nhãn");
                ui.horizontal_wrapped(|ui| {
                    if catalog.is_empty() {
                        ui.label(RichText::new("Chưa có nhãn.").role(TextRole::Caption).color(pal.text_muted));
                    }
                    for label in catalog {
                        changed |= filter_toggle(ui, pal, &mut filter.labels, label.id, &label.name, Some(rgb(label.color)));
                    }
                });
                filter_heading(ui, pal, "Hội thoại");
                controls::search_field(ui, pal, thread_query, "Tìm hội thoại", "Tìm hội thoại để lọc công việc", ui.available_width());
                let query = thread_query.trim().to_lowercase();
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let check = |selected: bool| Some(if selected { lucide::CHECK } else { "" });
                    if controls::menu_item(ui, pal, check(filter.thread_id.is_none()), "Mọi hội thoại", None, true, false).clicked() && filter.thread_id.is_some() {
                        filter.thread_id = None;
                        changed = true;
                    }
                    for thread in threads.iter().filter(|thread| thread.name.to_lowercase().contains(&query)).take(48) {
                        let selected = filter.thread_id.as_deref() == Some(thread.id.as_str());
                        if controls::menu_item(ui, pal, check(selected), &thread.name, None, true, false).clicked() && !selected {
                            filter.thread_id = Some(thread.id.clone());
                            changed = true;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    let any = active > 0 || !filter.query.is_empty();
                    if controls::text_button(ui, pal, None, "Bỏ lọc", any).clicked() {
                        *filter = TaskFilter::default();
                        changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{active} bộ lọc · {shown} công việc")).role(TextRole::Caption).color(pal.text_muted));
                    });
                });
            });
            if list_view {
                let group_name = TaskGrouping::ALL.iter().find(|(value, _)| value == grouping).map_or("Hạn", |(_, name)| name);
                controls::chip_menu(ui, pal, &format!("Nhóm: {group_name}"), 0, |ui| {
                    ui.set_width(180.0);
                    for (value, name) in TaskGrouping::ALL {
                        if controls::menu_item(ui, pal, (*grouping == value).then_some(lucide::CHECK), name, None, true, false).clicked() {
                            *grouping = value;
                            changed = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    }
                });
                let sort_name = TaskSort::ALL.iter().find(|(value, _)| value == sort).map_or("Hạn gần nhất", |(_, name)| name);
                controls::chip_menu(ui, pal, &format!("Sắp xếp: {sort_name}"), 0, |ui| {
                    ui.set_width(180.0);
                    for (value, name) in TaskSort::ALL {
                        if controls::menu_item(ui, pal, (*sort == value).then_some(lucide::CHECK), name, None, true, false).clicked() {
                            *sort = value;
                            changed = true;
                            ui.memory_mut(|memory| memory.close_popup());
                        }
                    }
                });
            }

        });
        changed
    }

    /// Quick views with counts, then the rows in groups ("Nhóm theo"), sorted inside each group
    /// ("Sắp xếp"); by deadline each group ends in its "Thêm công việc" box and finished tasks
    /// collect in a collapsed "Đã xong" group at the end.
    fn tasks_list(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        let date = self.tasks_ui.date_only.then_some(self.tasks_ui.selected);
        let rows: Vec<(usize, Option<i64>)> = if let Some(date) = date {
            match crate::task_work::occurrence_rows(&self.tasks_ui.tasks, &self.tasks_ui.filter, date, &chrono::Local) {
                Ok(rows) => rows.into_iter().map(|(index, at)| (index, Some(at))).collect(),
                Err(error) => {
                    controls::notice(ui, pal, controls::Tone::Danger, &error.to_string(), None);
                    Vec::new()
                }
            }
        } else {
            crate::task_work::visible_indices(&self.tasks_ui.tasks, &self.tasks_ui.filter, None, now, &chrono::Local)
                .into_iter()
                .map(|index| (index, crate::task_calendar::active_occurrence(&self.tasks_ui.tasks[index], &chrono::Local).ok().flatten()))
                .collect()
        };
        let grouping = self.tasks_ui.grouping;
        let sort = self.tasks_ui.sort;
        let rows: Vec<TaskRowRef> = {
            let threads = &self.acct.thread_data.threads;
            let thread_name = |id: &str| threads.iter().find(|thread| thread.id == id).map(|thread| thread.name.clone());
            let tasks = &self.tasks_ui.tasks;
            let mut rows: Vec<TaskRowRef> = rows
                .into_iter()
                .map(|(index, at)| TaskRowRef::new(tasks, index, at, grouping, now, &self.acct.profile.shared_labels.catalog, &thread_name))
                .collect();
            rows.sort_by(|a, b| board::compare_groups(&a.key, &b.key).then_with(|| board::compare_tasks(a.task(tasks), b.task(tasks), sort)));
            rows
        };
        ui.horizontal_wrapped(|ui| {
            for (view, name) in QuickView::ALL {
                let count = rows.iter().filter(|row| view.matches(row.deadline)).count();
                if view != QuickView::All && count == 0 && self.tasks_ui.quick != view {
                    continue;
                }
                if controls::filter_chip(ui, pal, self.tasks_ui.quick == view, &format!("{name} {count}"), None).clicked() {
                    self.tasks_ui.quick = view;
                    self.tasks_ui.page = 0;
                }
            }
        });
        let quick = self.tasks_ui.quick;
        let rows: Vec<TaskRowRef> = rows.into_iter().filter(|row| quick.matches(row.deadline)).collect();
        let done_count = rows.iter().filter(|row| row.key.group == Some(TaskGroup::Done)).count();
        let done_open = self.tasks_ui.done_open;
        let rows: Vec<TaskRowRef> = rows.into_iter().filter(|row| done_open || row.key.group != Some(TaskGroup::Done)).collect();
        let range = note_board::page_range(&mut self.tasks_ui.page, rows.len());
        if rows.len() > note_board::PAGE_SIZE {
            match controls::pager(ui, pal, range.start, range.end, rows.len()) {
                -1 => self.tasks_ui.page = self.tasks_ui.page.saturating_sub(1),
                1 => self.tasks_ui.page = self.tasks_ui.page.saturating_add(1),
                _ => {}
            }
        }
        self.tasks_ui.visible_keys = rows[range.clone()].iter().filter_map(|row| row.row_key(&self.tasks_ui.tasks)).collect();
        if self.tasks_ui.cursor.is_some_and(|cursor| !self.tasks_ui.visible_keys.contains(&cursor)) {
            self.tasks_ui.cursor = None;
        }
        let by_deadline = grouping == TaskGrouping::Deadline;
        let today_missing = by_deadline
            && matches!(quick, QuickView::All | QuickView::Today)
            && range.start == 0
            && !rows.iter().any(|row| row.key.group == Some(TaskGroup::Today));
        let last_page = range.end == rows.len();
        egui::ScrollArea::vertical()
            .id_salt(("task_list", self.tasks_ui.page, date))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if !by_deadline && range.start == 0 && self.tasks_ui.loaded {
                    self.task_quick_add(ui, pal, None, actions);
                    ui.add_space(4.0);
                }
                if today_missing && self.tasks_ui.loaded {
                    let overdue = rows.iter().take_while(|row| row.key.group == Some(TaskGroup::Overdue)).count().min(range.len());
                    self.task_group(ui, pal, &rows[range.start..range.start + overdue], &rows, actions);
                    let today = GroupKey { rank: TaskGroup::Today as i64, name: TaskGroup::Today.name().into(), group: Some(TaskGroup::Today), color: None };
                    group_header(ui, pal, &today, 0, None);
                    self.task_quick_add(ui, pal, Some(TaskGroup::Today), actions);
                    self.task_group(ui, pal, &rows[range.start + overdue..range.end], &rows, actions);
                } else {
                    self.task_group(ui, pal, &rows[range.clone()], &rows, actions);
                }
                if !done_open && done_count > 0 && last_page {
                    let done = GroupKey { rank: i64::MAX, name: TaskGroup::Done.name().into(), group: Some(TaskGroup::Done), color: None };
                    if group_header(ui, pal, &done, done_count, Some(false)) {
                        self.tasks_ui.done_open = true;
                    }
                }
                if rows.is_empty() && done_count == 0 && self.tasks_ui.loaded {
                    controls::empty_state(ui, pal, lucide::CHECK_CHECK, "Không có công việc phù hợp", "Thử bỏ bộ lọc hoặc thêm công việc ở nhóm Hôm nay.");
                }
            });
        self.tasks_ui.scroll_cursor = false;
    }

    /// Rows of one page, a header before each group and, when grouped by deadline,
    /// "Thêm công việc" after it (not after "Quá hạn" or "Đã xong"). `all` gives the full group
    /// counts.
    fn task_group(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, page: &[TaskRowRef], all: &[TaskRowRef], actions: &mut TaskActions) {
        let by_deadline = self.tasks_ui.grouping == TaskGrouping::Deadline;
        let mut previous: Option<&GroupKey> = None;
        for (position, row) in page.iter().enumerate() {
            if previous != Some(&row.key) {
                let count = all.iter().filter(|other| other.key == row.key).count();
                let collapsible = (row.key.group == Some(TaskGroup::Done)).then_some(true);
                if group_header(ui, pal, &row.key, count, collapsible) {
                    self.tasks_ui.done_open = false;
                }
                previous = Some(&row.key);
            }
            let env = self.row_env(pal, true);
            task_row(ui, &env, &self.tasks_ui.tasks[row.index], actions, row.at, row.deadline);
            let last_of_group = page.get(position + 1).is_none_or(|next| next.key != row.key);
            if by_deadline && last_of_group {
                if let Some(group) = row.key.group.filter(|group| group.takes_quick_add()) {
                    self.task_quick_add(ui, pal, Some(group), actions);
                    ui.add_space(6.0);
                }
            }
        }
    }

    /// Inputs every row shares; `pickable` rows show the bulk-selection box.
    fn row_env<'a>(&'a self, pal: &'a ThemePalette, pickable: bool) -> RowEnv<'a> {
        RowEnv {
            pal,
            labels: &self.acct.profile.shared_labels.catalog,
            loading: self.tasks_ui.loading,
            open_id: self.tasks_ui.editor.as_ref().and_then(|editor| editor.task.id),
            picked: &self.tasks_ui.picked,
            pickable,
            cursor: self.tasks_ui.cursor,
            scroll_cursor: self.tasks_ui.scroll_cursor,
        }
    }

    /// Board by state: one column per state; dragging a card to another column changes its state.
    fn tasks_board(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        const GAP: f32 = 10.0;
        const DONE_LIMIT: usize = 50;
        let tasks = &self.tasks_ui.tasks;
        let cards: Vec<BoardCard> = crate::task_work::visible_indices(tasks, &self.tasks_ui.filter, None, now, &chrono::Local)
            .into_iter()
            .map(|index| {
                let at = crate::task_calendar::active_occurrence(&tasks[index], &chrono::Local).ok().flatten();
                (index, at, at.and_then(|at| crate::task_calendar::project(&tasks[index], at).ok()))
            })
            .collect();
        ui.label(RichText::new("Kéo thẻ sang cột khác để đổi trạng thái. Việc lặp lại hoàn thành theo từng kỳ ở Danh sách.").role(TextRole::Caption).color(pal.text_muted));
        let env = self.row_env(pal, false);
        let width = ui.available_width();
        let column_width = ((width - GAP * 3.0) / 4.0).max(220.0);
        let height = ui.available_height().max(240.0);
        let dragging = egui::DragAndDrop::has_payload_of_type::<CardDrag>(ui.ctx());
        egui::ScrollArea::horizontal().id_salt("task_board").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (state, name) in board::BOARD_COLUMNS {
                    let shown = |card: &BoardCard| -> PersonalTask { card.2.clone().unwrap_or_else(|| tasks[card.0].clone()) };
                    let mut column: Vec<(&BoardCard, PersonalTask)> = cards
                        .iter()
                        .map(|card| (card, shown(card)))
                        .filter(|(_, task)| board::board_column(task.content.state) == state)
                        .collect();
                    column.sort_by(|a, b| board::compare_tasks(&a.1, &b.1, TaskSort::Deadline));
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(column_width, height), Sense::hover());
                    let target = dragging && ui.rect_contains_pointer(rect);
                    let stroke = if target { pal.primary } else { pal.border };
                    ui.painter().add(controls::card_shape(rect, 12.0, pal.bg_input_track, stroke));
                    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(8.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    controls::section_header(&mut inner, pal, name, Some(column.len()), None);
                    egui::ScrollArea::vertical().id_salt(("task_board_column", board::state_rank(state))).auto_shrink([false, false]).show(&mut inner, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if column.is_empty() {
                            ui.label(RichText::new("Kéo thẻ vào đây").role(TextRole::Caption).color(pal.text_muted));
                        }
                        let limit = if state == TaskState::Completed { DONE_LIMIT } else { usize::MAX };
                        for ((index, at, _), task) in column.iter().take(limit) {
                            board_card(ui, &env, &tasks[*index], task, *at, now, actions);
                        }
                        if column.len() > limit {
                            ui.label(RichText::new(format!("+{} mục cũ hơn. Dùng Danh sách để xem hết.", column.len() - limit)).role(TextRole::Caption).color(pal.text_muted));
                        }
                    });
                    if target && ui.input(|input| input.pointer.any_released()) {
                        if let Some(card) = egui::DragAndDrop::take_payload::<CardDrag>(ui.ctx()) {
                            if card.state != state {
                                actions.patch = Some((vec![(card.id, card.revision)], TaskPatch::State(state)));
                            }
                        }
                    }
                }
            });
        });
    }

    /// ↑/↓ move between rows (the open detail window follows when it has no unsaved change),
    /// Enter opens, Ctrl+Enter completes, "/" goes to search, Esc clears the bulk selection.
    fn task_list_keys(&mut self, ctx: &egui::Context, actions: &mut TaskActions) {
        if ctx.wants_keyboard_input() || ctx.memory(|memory| memory.any_popup_open()) || self.tasks_ui.capture.is_some() {
            return;
        }
        let picked = !self.tasks_ui.picked.is_empty();
        let (up, down, complete, enter, slash, escape) = ctx.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Slash),
                picked && input.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        let opener = Id::new("task_list_keyboard");
        if up || down {
            if let Some(next) = board::step(&self.tasks_ui.visible_keys, self.tasks_ui.cursor.as_ref(), if up { -1 } else { 1 }) {
                self.tasks_ui.cursor = Some(next);
                self.tasks_ui.scroll_cursor = true;
                let follow = self.tasks_ui.editor.as_ref().is_some_and(|editor| !editor.dirty() && editor.task.id.is_some() && editor.task.id != Some(next.id));
                if follow && actions.edit.is_none() && !self.tasks_ui.loading {
                    actions.edit = Some((next.id, opener));
                }
            }
        }
        if enter {
            if let Some(cursor) = self.tasks_ui.cursor {
                actions.edit = Some((cursor.id, opener));
            }
        }
        if complete {
            if let Some(cursor) = self.tasks_ui.cursor {
                if let Some(series) = self.tasks_ui.tasks.iter().find(|task| task.id == Some(cursor.id)) {
                    let shown = cursor.at.and_then(|at| crate::task_calendar::project(series, at).ok());
                    let done = shown.as_ref().unwrap_or(series).content.state == TaskState::Completed;
                    actions.completion = completion_job(series, cursor.at, !done);
                }
            }
        }
        if slash {
            self.tasks_ui.focus_search = true;
        }
        if escape {
            self.tasks_ui.picked.clear();
        }
    }

    /// Floating bar while tasks are ticked: complete, priority, deadline, label, cancel.
    fn task_bulk_bar(&mut self, ctx: &egui::Context, pal: &ThemePalette, actions: &mut TaskActions) {
        let targets: Vec<(i64, i64)> = self
            .tasks_ui
            .tasks
            .iter()
            .filter_map(|task| task.id.filter(|id| self.tasks_ui.picked.contains(id)).map(|id| (id, task.revision)))
            .collect();
        let enabled = !self.tasks_ui.loading;
        let today = chrono::Local::now().date_naive();
        let mut patch = None;
        let mut delete = false;
        let mut clear = false;
        let mut pick_page = false;
        let catalog = &self.acct.profile.shared_labels.catalog;
        egui::Area::new(Id::new("task_bulk_bar"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -20.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(12.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new(format!("Đã chọn {}", targets.len())).font(role_font_weighted(TextRole::Label, Weight::SemiBold)).color(pal.text_primary));
                            if controls::text_button(ui, pal, None, "Chọn cả trang", enabled).clicked() {
                                pick_page = true;
                            }
                            if controls::secondary_button(ui, pal, "Hoàn thành", enabled).clicked() {
                                patch = Some(TaskPatch::Complete(true));
                            }
                            controls::chip_menu(ui, pal, "Ưu tiên", 0, |ui| {
                                for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
                                    if controls::menu_item(ui, pal, None, priority_name(priority), None, enabled, false).clicked() {
                                        patch = Some(TaskPatch::Priority(priority));
                                        ui.memory_mut(|memory| memory.close_popup());
                                    }
                                }
                            });
                            controls::chip_menu(ui, pal, "Hạn", 0, |ui| {
                                for (name, day) in due_presets(today) {
                                    if controls::menu_item(ui, pal, None, name, None, enabled, false).clicked() {
                                        patch = Some(TaskPatch::Due(day));
                                        ui.memory_mut(|memory| memory.close_popup());
                                    }
                                }
                            });
                            controls::chip_menu(ui, pal, "Gắn nhãn", 0, |ui| {
                                if catalog.is_empty() {
                                    ui.label(RichText::new("Chưa có nhãn.").role(TextRole::Caption).color(pal.text_muted));
                                }
                                for label in catalog {
                                    if controls::menu_item(ui, pal, Some(lucide::TAG), &label.name, None, enabled, false).clicked() {
                                        patch = Some(TaskPatch::AddLabel(label.id));
                                        ui.memory_mut(|memory| memory.close_popup());
                                    }
                                }
                            });
                            if controls::secondary_button(ui, pal, "Hủy công việc", enabled).clicked() {
                                patch = Some(TaskPatch::State(TaskState::Cancelled));
                            }
                            if controls::secondary_button(ui, pal, "Xóa…", enabled).clicked() {
                                delete = true;
                            }
                            if controls::icon_button(ui, pal, lucide::X, "Bỏ chọn (Esc)", true).clicked() {
                                clear = true;
                            }
                        });
                    });
            });
        if clear {
            self.tasks_ui.picked.clear();
        }
        if pick_page {
            self.tasks_ui.picked.extend(self.tasks_ui.visible_keys.iter().map(|key| key.id));
        }
        if delete {
            let picked: Vec<&PersonalTask> = self.tasks_ui.tasks.iter().filter(|task| targets.iter().any(|(id, _)| task.id == Some(*id))).collect();
            actions.delete = DeleteAsk::new(&picked);
        }
        if let Some(patch) = patch {
            actions.patch = Some((targets, patch));
        }
    }

    /// "Xóa công việc?" for the targets in `confirm_delete`; the editor and the list share it.
    pub(super) fn render_task_delete_confirm(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(ask) = self.tasks_ui.confirm_delete.clone() else { return; };
        let title = if ask.targets.len() > 1 { "Xóa các công việc đã chọn?" } else { "Xóa công việc này?" };
        let spec = controls::Confirm { title, body: &ask.body, confirm: "Xóa", cancel: "Hủy", danger: true, enabled: !self.tasks_ui.loading, alternate: None };
        match controls::confirm_dialog(ctx, pal, Id::new(("task_delete", ask.targets.first().copied())), &spec) {
            Some(true) => {
                self.tasks_ui.confirm_delete = None;
                self.send_task_job(TaskJob::Remove { targets: ask.targets });
            }
            Some(false) => self.tasks_ui.confirm_delete = None,
            None => {}
        }
    }

    /// Ctrl+J from anywhere: open (or close) the quick-add box. The conversation open in the
    /// chat, when it is not hidden, is offered as the task's related conversation.
    pub(in crate::gui) fn handle_task_capture_shortcut(&mut self, ctx: &egui::Context) {
        if self.app_locked || !self.is_logged_in || self.account_switch_in_flight || self.ime_active {
            return;
        }
        if !ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::J)) {
            return;
        }
        if self.tasks_ui.capture.take().is_some() {
            return;
        }
        let in_chat = self.page != Page::Tasks && self.page != Page::Notes;
        let thread = self
            .acct.thread_data.threads
            .get(self.acct.thread_data.selected_thread_index)
            .filter(|thread| in_chat && !self.is_thread_hidden(&thread.id, thread.presentation.hidden))
            .map(|thread| RelatedParty {
                kind: if thread.is_group { RelatedKind::Group } else { RelatedKind::Person },
                id: thread.id.clone(),
                display_name: thread.name.clone(),
            });
        self.tasks_ui.capture = Some(CaptureUi { text: String::new(), when_off: false, link: thread.is_some(), thread, error: String::new(), refocus: true });
    }

    /// The Ctrl+J box: one line read the same way as the list's composer. Enter adds and
    /// closes, Shift+Enter adds and keeps it open, Esc closes.
    pub(in crate::gui) fn render_task_capture(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut capture) = self.tasks_ui.capture.take() else {
            return;
        };
        if self.app_locked || !self.is_logged_in {
            return;
        }
        let now = chrono::Local::now().naive_local();
        let busy = self.tasks_ui.capture_pending.is_some();
        let mut open = true;
        let mut submit: Option<bool> = None;
        egui::Window::new("Thêm công việc nhanh")
            .id(Id::new("task_capture"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
            .fixed_size(Vec2::new(520.0, 0.0))
            .frame(egui::Frame::popup(&ctx.style()).fill(pal.bg_elevated).stroke(Stroke::new(1.0_f32, pal.border)).rounding(Rounding::same(12.0)).inner_margin(Margin::same(14.0)))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                let id = Id::new("task_capture_input");
                let response = ui
                    .add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut capture.text)
                            .id(id)
                            .hint_text("vd: Gửi báo giá cho anh Nam chiều mai 3h #khách !cao")
                            .desired_width(ui.available_width()),
                    )
                    .named("Công việc mới");
                if capture.refocus && !busy {
                    capture.refocus = false;
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = Some(ui.input(|input| input.modifiers.shift));
                }
                let text = capture.text.trim().to_owned();
                quick_preview(ui, pal, &self.acct.profile.shared_labels.catalog, &text, None, now, &mut capture.when_off);
                if let Some(thread) = &capture.thread {
                    outlined_checkbox(ui, &mut capture.link, format!("Gắn với hội thoại “{}”", note_board::preview(&thread.display_name, 40)));
                }
                if !capture.error.is_empty() {
                    ui.label(RichText::new(&capture.error).role(TextRole::Label).color(pal.danger_text));
                }
                ui.horizontal(|ui| {
                    let ready = !busy && !text.is_empty();
                    if controls::primary_button(ui, pal, "Thêm", ready).on_hover_text("Enter").clicked() {
                        submit = Some(false);
                    }
                    if controls::text_button(ui, pal, None, "Thêm và tiếp tục", ready).on_hover_text("Shift+Enter").clicked() {
                        submit = Some(true);
                    }
                    if busy {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("Esc để đóng").role(TextRole::Caption).color(pal.text_muted));
                    });
                });
            });
        if !open {
            return;
        }
        let text = capture.text.trim().to_owned();
        if let Some(keep) = submit.filter(|_| !text.is_empty() && !busy) {
            let related = capture.thread.clone().filter(|_| capture.link).into_iter().collect();
            match self.save_quick_task(&text, None, false, !capture.when_off, related) {
                Ok(()) => {
                    capture.error.clear();
                    self.tasks_ui.capture_pending = Some(keep);
                }
                Err(error) => capture.error = error,
            }
        }
        self.tasks_ui.capture = Some(capture);
    }

    /// Month or week grid with an agenda for the selected day; the day view is the agenda alone.
    fn tasks_calendar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        let today = chrono::Local::now().date_naive();
        let dates = crate::task_calendar::visible_dates(self.tasks_ui.selected, self.tasks_ui.view).unwrap_or_default();
        ui.horizontal(|ui| {
            if controls::icon_button(ui, pal, lucide::CHEVRON_LEFT, "Khoảng ngày trước", true).clicked() {
                shift_date(&mut self.tasks_ui, false);
            }
            if controls::icon_button(ui, pal, lucide::CHEVRON_RIGHT, "Khoảng ngày sau", true).clicked() {
                shift_date(&mut self.tasks_ui, true);
            }
            let title = match self.tasks_ui.view {
                CalendarView::Month => super::date_pick::month_title(self.tasks_ui.selected),
                CalendarView::Day => long_date(self.tasks_ui.selected),
                CalendarView::Week => match (dates.first(), dates.last()) {
                    (Some(first), Some(last)) => format!("{} – {}", first.format("%d/%m"), last.format("%d/%m/%Y")),
                    _ => long_date(self.tasks_ui.selected),
                },
            };
            ui.label(RichText::new(title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)));
            if controls::secondary_button(ui, pal, "Hôm nay", self.tasks_ui.selected != today).clicked() {
                self.tasks_ui.selected = today;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                controls::segmented(
                    ui,
                    pal,
                    &mut self.tasks_ui.view,
                    &[(CalendarView::Day, "Ngày"), (CalendarView::Week, "Tuần"), (CalendarView::Month, "Tháng")],
                );
            });
        });
        ui.label(
            RichText::new("Lịch hiển thị từng kỳ lặp. Hoàn thành hoặc hủy chỉ áp dụng cho kỳ đang xem.")
                .role(TextRole::Caption)
                .color(pal.text_muted),
        );
        let env = self.row_env(pal, false);
        let tasks = &self.tasks_ui.tasks;
        let filter = &self.tasks_ui.filter;
        let selected = self.tasks_ui.selected;
        if self.tasks_ui.view == CalendarView::Day {
            egui::ScrollArea::vertical().id_salt("task_calendar").auto_shrink([false, false]).show(ui, |ui| {
                agenda(ui, &env, tasks, filter, selected, now, actions);
            });
            return;
        }
        let width = ui.available_width();
        let side = width >= 900.0;
        let grid_width = if side { width - AGENDA_WIDTH - 16.0 } else { width };
        let height = ui.available_height();
        let mut open_day = None;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(Vec2::new(grid_width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                egui::ScrollArea::vertical().id_salt("task_calendar").auto_shrink([false, false]).show(ui, |ui| {
                    let month = (self.tasks_ui.view == CalendarView::Month).then_some(selected);
                    open_day = calendar_grid(ui, &env, tasks, filter, &dates, (selected, today, month), actions);
                    if !side {
                        ui.add_space(8.0);
                        agenda(ui, &env, tasks, filter, selected, now, actions);
                    }
                });
            });
            if side {
                ui.allocate_ui_with_layout(Vec2::new(AGENDA_WIDTH, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt("task_agenda").auto_shrink([false, false]).show(ui, |ui| {
                        agenda(ui, &env, tasks, filter, selected, now, actions);
                    });
                });
            }
        });
        if let Some(day) = open_day {
            self.tasks_ui.selected = day;
        }
    }
}

fn shift_date(state: &mut TasksUi, forward: bool) {
    use chrono::{Days, Months};
    let calendar = state.page_view == PageView::Calendar;
    let next = if calendar && state.view == CalendarView::Month {
        if forward {
            state.selected.checked_add_months(Months::new(1))
        } else {
            state.selected.checked_sub_months(Months::new(1))
        }
    } else {
        let days = Days::new(if calendar && state.view == CalendarView::Day {
            1
        } else {
            7
        });
        if forward {
            state.selected.checked_add_days(days)
        } else {
            state.selected.checked_sub_days(days)
        }
    };
    if let Some(date) = next {
        state.selected = date;
        state.page = 0;
    }
}

const AGENDA_WIDTH: f32 = 300.0;
/// Below this width the page header puts its controls on a second row.
const HEADER_ONE_ROW: f32 = 640.0;

/// What the user asked for this frame; applied after the panel is drawn.
#[derive(Default)]
struct TaskActions {
    completion: Option<TaskJob>,
    edit: Option<(i64, Id)>,
    create: Option<TaskKind>,
    retry: Option<TaskJob>,
    reload: bool,
    cleanup: bool,
    /// Line submitted from a group's "Thêm công việc" box.
    quick: Option<QuickSubmit>,
    /// A row's bulk-selection box was toggled (series id).
    pick: Option<i64>,
    /// A row was clicked: the keyboard continues from it.
    cursor_to: Option<RowKey>,
    /// A row menu, board drop or bulk bar change to `(id, revision)` targets.
    patch: Option<(Vec<(i64, i64)>, TaskPatch)>,
    /// "Mở tin gốc" from a row menu.
    source: Option<crate::personal_notes::MessageSource>,
    /// "Nhân bản công việc" from a row menu: open an unsaved copy.
    duplicate: Option<PersonalTask>,
    /// "Sao chép nội dung" from a row menu: text already on the clipboard.
    copied: bool,
    /// "Xóa công việc…" from a row menu or the bulk bar.
    delete: Option<DeleteAsk>,
}

/// A quick-add line with the date of the group it was typed in.
struct QuickSubmit {
    text: String,
    date: Option<chrono::NaiveDate>,
    open: bool,
    /// False after "Không phải ngày giờ": date and time words stay in the title.
    read_when: bool,
}

/// Shared inputs of every task row.
struct RowEnv<'a> {
    pal: &'a ThemePalette,
    labels: &'a [crate::labels::Label],
    loading: bool,
    /// Task open in the detail pane, drawn selected.
    open_id: Option<i64>,
    /// Ticked for the bulk bar, and whether rows offer the box at all.
    picked: &'a BTreeSet<i64>,
    pickable: bool,
    /// Row the keyboard is on, and whether to scroll it into view.
    cursor: Option<RowKey>,
    scroll_cursor: bool,
}

/// One listed occurrence: task index, occurrence time, its projection, deadline group and the
/// group it is listed under.
struct TaskRowRef {
    index: usize,
    at: Option<i64>,
    shown: Option<PersonalTask>,
    deadline: TaskGroup,
    key: GroupKey,
}

impl TaskRowRef {
    fn new(
        tasks: &[PersonalTask],
        index: usize,
        at: Option<i64>,
        grouping: TaskGrouping,
        now: i64,
        labels: &[crate::labels::Label],
        thread_name: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let shown = at.and_then(|at| crate::task_calendar::project(&tasks[index], at).ok());
        let task = shown.as_ref().unwrap_or(&tasks[index]);
        let deadline = board::deadline_group(task, now, &chrono::Local);
        let key = board::group_key(task, grouping, now, &chrono::Local, labels, thread_name);
        Self { index, at, shown, deadline, key }
    }

    /// The occurrence as shown (the series itself when it does not repeat).
    fn task<'a>(&'a self, tasks: &'a [PersonalTask]) -> &'a PersonalTask {
        self.shown.as_ref().unwrap_or(&tasks[self.index])
    }

    fn row_key(&self, tasks: &[PersonalTask]) -> Option<RowKey> {
        tasks[self.index].id.map(|id| RowKey { id, at: self.at })
    }
}

/// A board card: task index, occurrence and its projection.
type BoardCard = (usize, Option<i64>, Option<PersonalTask>);

/// What a dragged board card carries.
struct CardDrag {
    id: i64,
    revision: i64,
    state: TaskState,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum QuickView {
    #[default]
    All,
    Overdue,
    Today,
    Upcoming,
    NoDeadline,
}

impl QuickView {
    const ALL: [(QuickView, &'static str); 5] = [
        (QuickView::All, "Tất cả"),
        (QuickView::Overdue, "Quá hạn"),
        (QuickView::Today, "Hôm nay"),
        (QuickView::Upcoming, "Sắp tới"),
        (QuickView::NoDeadline, "Chưa có hạn"),
    ];

    fn matches(self, group: TaskGroup) -> bool {
        match self {
            QuickView::All => true,
            QuickView::Overdue => group == TaskGroup::Overdue,
            QuickView::Today => group == TaskGroup::Today,
            QuickView::Upcoming => matches!(group, TaskGroup::Tomorrow | TaskGroup::ThisWeek | TaskGroup::Later),
            QuickView::NoDeadline => group == TaskGroup::NoDeadline,
        }
    }
}

/// Job for ticking (or unticking) a row: the occurrence of a repeating task, else the task.
/// `None` for a cancelled task or a repeating one listed without an occurrence.
fn completion_job(series: &PersonalTask, at_ms: Option<i64>, completed: bool) -> Option<TaskJob> {
    let id = series.id?;
    let recurring = series.content.repeat != TaskRepeat::Once;
    if series.content.state == TaskState::Cancelled || (recurring && at_ms.is_none()) {
        return None;
    }
    Some(if recurring {
        TaskJob::Period { id, revision: series.revision, at_ms: at_ms.unwrap_or_default(), state: completed.then_some(TaskState::Completed) }
    } else {
        TaskJob::Complete { id, revision: series.revision, completed }
    })
}

/// Deadline shortcuts of the row menu and the bulk bar.
fn due_presets(today: chrono::NaiveDate) -> [(&'static str, Option<chrono::NaiveDate>); 4] {
    use chrono::Datelike;
    let monday = today.checked_add_days(chrono::Days::new(u64::from(7 - today.weekday().num_days_from_monday())));
    [("Hôm nay", Some(today)), ("Ngày mai", today.succ_opt()), ("Thứ 2 tới", monday), ("Bỏ hạn", None)]
}

fn long_date(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let day = ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"]
        [date.weekday().num_days_from_monday() as usize];
    format!("{day}, {}", date.format("%d/%m/%Y"))
}

/// Day cells of a month or week, Monday first. Returns the day the user clicked. Narrow panes
/// fall back to one cell per line.
fn calendar_grid(
    ui: &mut egui::Ui,
    env: &RowEnv,
    tasks: &[PersonalTask],
    filter: &TaskFilter,
    dates: &[chrono::NaiveDate],
    (selected, today, month): (chrono::NaiveDate, chrono::NaiveDate, Option<chrono::NaiveDate>),
    actions: &mut TaskActions,
) -> Option<chrono::NaiveDate> {
    use chrono::Datelike;
    const GAP: f32 = 4.0;
    let pal = env.pal;
    let width = ui.available_width();
    let columns = if width >= 7.0 * 64.0 { 7 } else { 1 };
    let cell_width = ((width - GAP * (columns as f32 - 1.0)) / columns as f32).floor();
    let (cell_height, shown) = match (month.is_some(), columns) {
        (_, 1) => (0.0, 4),
        (true, _) => (104.0, 3),
        (false, _) => (240.0, 8),
    };
    let mut clicked = None;
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    if columns == 7 {
        ui.horizontal(|ui| {
            for title in super::date_pick::WEEKDAYS {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(cell_width, 18.0), Sense::hover());
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, title, role_font(TextRole::Caption), pal.text_muted);
            }
        });
    }
    for week in dates.chunks(columns) {
        ui.horizontal_top(|ui| {
            for date in week {
                let rows = crate::task_work::occurrence_rows(tasks, filter, *date, &chrono::Local).unwrap_or_default();
                let fits = if rows.len() > shown { shown - 1 } else { rows.len() };
                let more = rows.len() - fits;
                let height = if cell_height > 0.0 {
                    cell_height
                } else {
                    36.0 + 23.0 * fits as f32 + if more > 0 { 18.0 } else { 0.0 }
                };
                let (rect, response) = ui.allocate_exact_size(Vec2::new(cell_width, height), Sense::click());
                let label = format!("{}, {} mục", date_label(*date), rows.len());
                let response = response.on_hover_cursor(CursorIcon::PointingHand).named(&label);
                if response.clicked() {
                    clicked = Some(*date);
                }
                let in_range = month.is_none_or(|month| month.month() == date.month() && month.year() == date.year());
                let fill = if response.hovered() { pal.bg_hover } else { pal.bg_elevated };
                let stroke = if *date == selected { pal.primary } else { pal.border };
                ui.painter().add(controls::card_shape(rect, 8.0, fill, stroke));
                let number_center = rect.left_top() + Vec2::new(16.0, 15.0);
                let number_color = if *date == today {
                    ui.painter().circle_filled(number_center, 11.0, pal.primary);
                    pal.primary_fg
                } else if in_range {
                    pal.text_primary
                } else {
                    pal.text_muted
                };
                let number = if columns == 1 { date_label(*date) } else { date.day().to_string() };
                let align = if columns == 1 { egui::Align2::LEFT_CENTER } else { egui::Align2::CENTER_CENTER };
                let anchor = if columns == 1 { rect.left_top() + Vec2::new(10.0, 15.0) } else { number_center };
                ui.painter().text(anchor, align, number, role_font_weighted(TextRole::Label, Weight::SemiBold), number_color);
                let mut cell = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_max(rect.left_top() + Vec2::new(6.0, 30.0), rect.right_bottom() - Vec2::new(6.0, 4.0)))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                cell.spacing_mut().item_spacing.y = 3.0;
                for (index, at) in rows.iter().take(fits) {
                    calendar_pill(&mut cell, env, &tasks[*index], *at, actions);
                }
                if more > 0 {
                    cell.label(RichText::new(format!("+{more} mục")).role(TextRole::Caption).color(pal.text_muted));
                }
            }
        });
    }
    clicked
}

/// One occurrence inside a calendar cell: time and title on a tinted pill; click opens it.
fn calendar_pill(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, at: i64, actions: &mut TaskActions) {
    let pal = env.pal;
    let projected = crate::task_calendar::project(series, at).ok();
    let task = projected.as_ref().unwrap_or(series);
    let time = chrono::DateTime::from_timestamp_millis(at)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default();
    let text = format!("{time} {}", note_board::preview(&task.content.title, 60));
    let done = task.content.state.terminal();
    let (fill, color) = match (task.content.kind, done) {
        (_, true) => (pal.bg_hover, pal.text_muted),
        (TaskKind::Appointment, false) => (with_alpha(pal.primary, 34), pal.primary_text),
        (TaskKind::Work, false) => (pal.bg_hover, pal.text_primary),
    };
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !env.loading, &text));
    let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&text);
    let fill = if response.hovered() { fill.gamma_multiply(1.4) } else { fill };
    ui.painter().rect_filled(rect, Rounding::same(6.0), fill);
    let mut job = egui::text::LayoutJob::simple_singleline(text, role_font(TextRole::Caption), color);
    job.wrap = egui::text::TextWrapping {
        max_width: (width - 12.0).max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    ui.painter().galley(Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5), galley, color);
    if response.clicked() && !env.loading {
        if let Some(id) = series.id {
            actions.edit = Some((id, response.id));
        }
    }
}

/// Occurrences of one day as full rows.
fn agenda(
    ui: &mut egui::Ui,
    env: &RowEnv,
    tasks: &[PersonalTask],
    filter: &TaskFilter,
    date: chrono::NaiveDate,
    now: i64,
    actions: &mut TaskActions,
) {
    let pal = env.pal;
    ui.spacing_mut().item_spacing.y = 6.0;
    let rows = match crate::task_work::occurrence_rows(tasks, filter, date, &chrono::Local) {
        Ok(rows) => rows,
        Err(error) => {
            controls::notice(ui, pal, controls::Tone::Danger, &error.to_string(), None);
            Vec::new()
        }
    };
    controls::section_header(ui, pal, &long_date(date), Some(rows.len()), None);
    if rows.is_empty() {
        ui.label(RichText::new("Chưa có mục trong ngày này.").role(TextRole::Body).color(pal.text_secondary));
    }
    for (index, at) in rows {
        let task = &tasks[index];
        let shown = crate::task_calendar::project(task, at).ok();
        let deadline = board::deadline_group(shown.as_ref().unwrap_or(task), now, &chrono::Local);
        task_row(ui, env, task, actions, Some(at), deadline);
    }
}

const RECURRING_HINT: &str = "Mục lặp · trạng thái của kỳ đang xem. Mở mục để sửa cả lịch lặp.";

/// Group title with its count; "Quá hạn" in the danger color. `collapsible` (open or not)
/// makes the title a toggle; returns true when it was clicked.
fn group_header(ui: &mut egui::Ui, pal: &ThemePalette, key: &GroupKey, count: usize, collapsible: Option<bool>) -> bool {
    ui.add_space(6.0);
    let Some(open) = collapsible else {
        let color = (key.group == Some(TaskGroup::Overdue)).then_some(pal.danger_text);
        controls::section_header(ui, pal, &key.name, Some(count), color);
        return false;
    };
    let chevron = if open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT };
    let mut job = egui::text::LayoutJob::default();
    job.append(chevron, 0.0, egui::TextFormat::simple(icon_font(13.0), pal.text_muted));
    job.append(&format!(" {}  {count}", key.name), 0.0, egui::TextFormat::simple(role_font_weighted(TextRole::Label, Weight::SemiBold), pal.text_secondary));
    let name = if open { format!("Thu gọn nhóm {}", key.name) } else { format!("Mở nhóm {}, {count} mục", key.name) };
    ui.add(egui::Button::new(job).frame(false)).on_hover_cursor(CursorIcon::PointingHand).named(&name).clicked()
}

/// Deadline of a quick-added task: what the line says (a typed time without a day that has
/// passed means tomorrow), else the group's date (today at 17:00, or 23:59 once 17:00 has
/// passed, so it stays in "Hôm nay"; other days at 09:00).
fn quick_due(parsed: &super::task_quick_add::QuickTask, group_date: Option<chrono::NaiveDate>, now: chrono::NaiveDateTime) -> Option<chrono::NaiveDateTime> {
    let today = now.date();
    if parsed.has_when() {
        return match (parsed.date, group_date) {
            (None, Some(date)) => Some(date.and_time(parsed.time.unwrap_or_else(super::date_pick::default_time))),
            _ => parsed.due_at(now, super::date_pick::default_time()),
        };
    }
    let date = group_date?;
    let time = if date == today {
        let five = chrono::NaiveTime::from_hms_opt(17, 0, 0).unwrap_or(chrono::NaiveTime::MIN);
        if now.time() < five { five } else { chrono::NaiveTime::from_hms_opt(23, 59, 0).unwrap_or(chrono::NaiveTime::MIN) }
    } else {
        super::date_pick::default_time()
    };
    Some(date.and_time(time))
}

/// Chips under a composer line: what it understood ("Mai, 09:00 · tự hiểu", labels, priority)
/// and the "Không phải ngày giờ" switch that keeps date words in the title.
fn quick_preview(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    catalog: &[crate::labels::Label],
    text: &str,
    group_date: Option<chrono::NaiveDate>,
    now: chrono::NaiveDateTime,
    when_off: &mut bool,
) {
    let labels: Vec<(i64, &str)> = catalog.iter().map(|label| (label.id, label.name.as_str())).collect();
    let parsed = super::task_quick_add::parse_at(text, now, &labels, !*when_off);
    let read = super::task_quick_add::parse_at(text, now, &labels, true).has_when();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if let Some(due) = quick_due(&parsed, group_date, now) {
            let day = super::date_pick::day_word(due.date(), now.date());
            let hint = if parsed.has_when() { " · tự hiểu" } else { "" };
            controls::badge(ui, pal, lucide::CLOCK, &format!("{day}, {}{hint}", due.format("%H:%M")), true, None);
        }
        for label in catalog.iter().filter(|label| parsed.label_ids.contains(&label.id)) {
            controls::badge(ui, pal, lucide::TAG, &label.name, true, Some(rgb(label.color)));
        }
        if let Some(priority) = parsed.priority {
            controls::badge(ui, pal, lucide::FLAG, &format!("Ưu tiên {}", priority_name(priority).to_lowercase()), true, None);
        }
        if read {
            let (label, tip) = if *when_off {
                ("Hiểu ngày giờ", "Đọc lại ngày giờ trong dòng này")
            } else {
                ("Không phải ngày giờ", "Giữ nguyên các chữ ngày giờ trong tiêu đề")
            };
            if controls::text_button(ui, pal, None, label, true).on_hover_text(tip).clicked() {
                *when_off = !*when_off;
            }
        }
    });
}

fn filter_heading(ui: &mut egui::Ui, pal: &ThemePalette, text: &str) {
    ui.label(RichText::new(text).font(role_font_weighted(TextRole::Caption, Weight::SemiBold)).color(pal.text_muted));
}

/// Chip that toggles one value of a filter list.
fn filter_toggle<T: PartialEq + Copy>(ui: &mut egui::Ui, pal: &ThemePalette, choices: &mut Vec<T>, value: T, label: &str, dot: Option<Color32>) -> bool {
    let active = choices.contains(&value);
    if !controls::filter_chip(ui, pal, active, label, dot).clicked() {
        return false;
    }
    choices.retain(|v| *v != value);
    if !active {
        choices.push(value);
    }
    true
}

/// Chip that toggles a whole group of states ("Chưa xong", "Đã xong").
fn filter_group(ui: &mut egui::Ui, pal: &ThemePalette, choices: &mut Vec<TaskState>, group: &[TaskState], label: &str) -> bool {
    let active = group.iter().all(|state| choices.contains(state));
    if !controls::filter_chip(ui, pal, active, label, None).clicked() {
        return false;
    }
    choices.retain(|state| !group.contains(state));
    if !active {
        choices.extend_from_slice(group);
    }
    true
}

/// A task as one compact line: bulk-selection box (on hover or while selecting), round
/// completion toggle, title, then "time · place · progress · files" underneath; priority flag
/// and label dots at the right. Clicking the row opens it; right-click opens its menu.
fn task_row(
    ui: &mut egui::Ui,
    env: &RowEnv,
    series: &PersonalTask,
    actions: &mut TaskActions,
    at_ms: Option<i64>,
    deadline: TaskGroup,
) {
    let pal = env.pal;
    let projected = at_ms.and_then(|at| crate::task_calendar::project(series, at).ok());
    let task = projected.as_ref().unwrap_or(series);
    let recurring = series.content.repeat != TaskRepeat::Once;
    let title = note_board::preview(&task.content.title, 100);
    let done = task.content.state == TaskState::Completed;
    let closed = task.content.state.terminal();
    let selected = series.id.is_some() && series.id == env.open_id;
    let key = series.id.map(|id| RowKey { id, at: at_ms });
    let on_cursor = key.is_some() && key == env.cursor;
    let picked = series.id.is_some_and(|id| env.picked.contains(&id));
    ui.push_id((task.id, at_ms), |ui| {
        let hover_id = ui.id().with("row_hovered");
        let was_hovered = ui.ctx().data(|data| data.get_temp::<bool>(hover_id)).unwrap_or(false);
        let background = ui.painter().add(egui::Shape::Noop);
        let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            egui::Frame::none().inner_margin(Margin::symmetric(8.0, 6.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if env.pickable {
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                        let response = response.on_hover_cursor(CursorIcon::PointingHand).named(&format!("Chọn: {title}"));
                        if picked || !env.picked.is_empty() || was_hovered || response.hovered() {
                            let square = rect.shrink(2.0);
                            if picked {
                                ui.painter().rect_filled(square, Rounding::same(4.0), pal.primary);
                                ui.painter().text(square.center(), egui::Align2::CENTER_CENTER, lucide::CHECK, icon_font(11.0), pal.primary_fg);
                            } else {
                                let stroke = if response.hovered() { pal.primary_text } else { pal.text_muted };
                                ui.painter().rect_stroke(square, Rounding::same(4.0), Stroke::new(1.5_f32, stroke));
                            }
                        }
                        if response.clicked() && !env.loading {
                            actions.pick = series.id;
                        }
                    }
                    let mut checked = done;
                    let can_complete = !env.loading && task.content.state != TaskState::Cancelled && (!recurring || at_ms.is_some());
                    if controls::round_check(ui, pal, &mut checked, can_complete, &format!("Hoàn thành: {title}")).changed() {
                        actions.completion = completion_job(series, at_ms, checked);
                    }
                    let side = row_side_width(task, env);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - side).max(80.0));
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                        let text = RichText::new(&title).role(TextRole::Body);
                        let text = if closed { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                        ui.add(egui::Label::new(text).wrap());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            row_meta(ui, env, series, task, deadline, closed);
                            if recurring {
                                if let (Some(id), Some(at_ms)) = (task.id, at_ms) {
                                    ui.add_space(10.0);
                                    let label = if closed { "Mở lại kỳ này" } else { "Hủy kỳ này" };
                                    let button = egui::Button::new(RichText::new(label).role(TextRole::Caption).color(pal.primary_text)).frame(false);
                                    if ui.add_enabled(!env.loading, button).on_hover_text(RECURRING_HINT).clicked() {
                                        actions.completion = Some(TaskJob::Period { id, revision: task.revision, at_ms, state: (!closed).then_some(TaskState::Cancelled) });
                                    }
                                }
                            }
                        });
                    });
                    row_side(ui, env, task);
                });
            });
        });
        let response = row
            .response
            .on_hover_cursor(CursorIcon::PointingHand)
            .named(&format!("Mở công việc: {title}"));
        let hovered = ui.rect_contains_pointer(response.rect);
        ui.ctx().data_mut(|data| data.insert_temp(hover_id, hovered));
        let fill = match (selected || picked, response.hovered() || on_cursor) {
            (true, _) => Some(pal.bg_selected),
            (false, true) => Some(pal.bg_hover),
            (false, false) => None,
        };
        let stroke = if on_cursor { Stroke::new(1.0_f32, pal.primary) } else { Stroke::NONE };
        if fill.is_some() || on_cursor {
            ui.painter().set(background, egui::Shape::rect_filled(response.rect, Rounding::same(8.0), fill.unwrap_or(Color32::TRANSPARENT)));
            if on_cursor {
                ui.painter().rect_stroke(response.rect, Rounding::same(8.0), stroke);
            }
        }
        if on_cursor && env.scroll_cursor {
            response.scroll_to_me(None);
        }
        if response.clicked() && !env.loading {
            if let Some(id) = series.id {
                actions.edit = Some((id, response.id));
                actions.cursor_to = key;
            }
        }
        response.context_menu(|ui| row_menu(ui, env, series, task, at_ms, actions));
    });
}

/// Right-click menu of a row or a board card: open, complete, state, priority, deadline,
/// source message, cancel.
fn row_menu(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, task: &PersonalTask, at_ms: Option<i64>, actions: &mut TaskActions) {
    let pal = env.pal;
    let Some(id) = series.id else {
        return;
    };
    ui.set_min_width(200.0);
    let enabled = !env.loading;
    let target = vec![(id, series.revision)];
    let recurring = series.content.repeat != TaskRepeat::Once;
    let done = task.content.state == TaskState::Completed;
    if controls::menu_item(ui, pal, Some(lucide::EXTERNAL_LINK), "Mở", Some("Enter"), enabled, false).clicked() {
        actions.edit = Some((id, ui.id()));
        actions.cursor_to = Some(RowKey { id, at: at_ms });
        ui.close_menu();
    }
    if let Some(job) = completion_job(series, at_ms, !done) {
        let label = if done { "Bỏ hoàn thành" } else { "Hoàn thành" };
        if controls::menu_item(ui, pal, Some(lucide::CHECK), label, Some("Ctrl+Enter"), enabled, false).clicked() {
            actions.completion = Some(job);
            ui.close_menu();
        }
    }
    ui.separator();
    ui.menu_button("Trạng thái", |ui| {
        let states: &[TaskState] = if recurring {
            &[TaskState::Todo, TaskState::Doing, TaskState::Waiting]
        } else {
            &[TaskState::Todo, TaskState::Doing, TaskState::Waiting, TaskState::Completed, TaskState::Cancelled]
        };
        for state in states {
            let current = series.content.state == *state;
            if controls::menu_item(ui, pal, current.then_some(lucide::CHECK), state_name(*state), None, enabled && !current, false).clicked() {
                actions.patch = Some((target.clone(), TaskPatch::State(*state)));
                ui.close_menu();
            }
        }
    });
    ui.menu_button("Ưu tiên", |ui| {
        for priority in [TaskPriority::Urgent, TaskPriority::High, TaskPriority::Medium, TaskPriority::Low] {
            let current = series.content.priority == priority;
            if controls::menu_item(ui, pal, current.then_some(lucide::CHECK), priority_name(priority), None, enabled && !current, false).clicked() {
                actions.patch = Some((target.clone(), TaskPatch::Priority(priority)));
                ui.close_menu();
            }
        }
    });
    if !recurring {
        ui.menu_button("Hạn", |ui| {
            let appointment = series.content.kind == TaskKind::Appointment;
            for (name, day) in due_presets(chrono::Local::now().date_naive()) {
                if day.is_none() && appointment {
                    continue;
                }
                if controls::menu_item(ui, pal, None, name, None, enabled, false).clicked() {
                    actions.patch = Some((target.clone(), TaskPatch::Due(day)));
                    ui.close_menu();
                }
            }
        });
    }
    if let Some(source) = &series.content.source {
        ui.separator();
        if controls::menu_item(ui, pal, Some(lucide::MESSAGE_SQUARE), "Mở tin gốc", None, true, false).clicked() {
            actions.source = Some(source.clone());
            ui.close_menu();
        }
    }
    ui.separator();
    if controls::menu_item(ui, pal, Some(lucide::PLUS), "Nhân bản công việc", None, enabled, false).clicked() {
        actions.duplicate = Some(crate::task_work::duplicate_task(series));
        ui.close_menu();
    }
    if controls::menu_item(ui, pal, Some(lucide::COPY), "Sao chép nội dung", None, true, false).clicked() {
        ui.ctx().copy_text(crate::task_work::task_as_text(series));
        actions.copied = true;
        ui.close_menu();
    }
    ui.separator();
    if !recurring && !series.content.state.terminal()
        && controls::menu_item(ui, pal, Some(lucide::BAN), "Hủy công việc", None, enabled, true).clicked()
    {
        actions.patch = Some((target, TaskPatch::State(TaskState::Cancelled)));
        ui.close_menu();
    }
    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa công việc…", None, enabled, true).clicked() {
        actions.delete = DeleteAsk::new(&[series]);
        ui.close_menu();
    }
}

/// A card of the board view: title, the row's meta line, flag and labels. Click opens it,
/// drag moves it to another column, right-click opens the row menu.
fn board_card(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, task: &PersonalTask, at_ms: Option<i64>, now: i64, actions: &mut TaskActions) {
    let pal = env.pal;
    let closed = task.content.state.terminal();
    let title = note_board::preview(&task.content.title, 100);
    let deadline = board::deadline_group(task, now, &chrono::Local);
    let selected = series.id.is_some() && series.id == env.open_id;
    ui.push_id((series.id, at_ms, "card"), |ui| {
        let background = ui.painter().add(egui::Shape::Noop);
        let card = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click_and_drag()), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            egui::Frame::none().inner_margin(Margin::symmetric(10.0, 8.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                let text = RichText::new(&title).role(TextRole::Body);
                let text = if closed { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                ui.add(egui::Label::new(text).wrap());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    row_meta(ui, env, series, task, deadline, closed);
                });
                ui.horizontal(|ui| row_side(ui, env, task));
            });
        });
        let response = card.response.on_hover_cursor(CursorIcon::Grab).named(&format!("Thẻ công việc: {title}"));
        let fill = if selected { pal.bg_selected } else if response.hovered() { pal.bg_hover } else { pal.bg_elevated };
        ui.painter().set(background, controls::card_shape(response.rect, 10.0, fill, pal.border));
        if let Some(id) = series.id.filter(|_| !env.loading) {
            response.dnd_set_drag_payload(CardDrag { id, revision: series.revision, state: board::board_column(task.content.state) });
            if response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                if let Some(pointer) = ui.ctx().pointer_interact_pos() {
                    egui::Area::new(Id::new("task_card_ghost"))
                        .order(egui::Order::Tooltip)
                        .fixed_pos(pointer + Vec2::new(12.0, 8.0))
                        .interactable(false)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).fill(pal.bg_elevated).rounding(Rounding::same(8.0)).show(ui, |ui| {
                                ui.label(RichText::new(note_board::preview(&task.content.title, 40)).role(TextRole::Label).color(pal.text_primary));
                            });
                        });
                }
            }
            if response.clicked() {
                actions.edit = Some((id, response.id));
            }
        }
        response.context_menu(|ui| row_menu(ui, env, series, task, at_ms, actions));
    });
}

/// Width taken by `row_side`: a flag and up to three label dots.
fn row_side_width(task: &PersonalTask, env: &RowEnv) -> f32 {
    let flag = if matches!(task.content.priority, TaskPriority::Urgent | TaskPriority::High) { 20.0 } else { 0.0 };
    let dots = env.labels.iter().filter(|label| task.label_ids.contains(&label.id)).take(3).count() as f32 * 12.0;
    flag + dots + 8.0
}

/// Priority flag (urgent and high only) and label color dots at the right of a row.
fn row_side(ui: &mut egui::Ui, env: &RowEnv, task: &PersonalTask) {
    let pal = env.pal;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let flag = match task.content.priority {
            TaskPriority::Urgent => Some(pal.danger_text),
            TaskPriority::High => Some(pal.warning_fg),
            TaskPriority::Medium | TaskPriority::Low => None,
        };
        if let Some(color) = flag {
            ui.label(RichText::new(lucide::FLAG).font(icon_font(14.0)).color(color))
                .on_hover_text(format!("Ưu tiên {}", priority_name(task.content.priority).to_lowercase()));
        }
        for label in env.labels.iter().filter(|label| task.label_ids.contains(&label.id)).take(3) {
            let (rect, response) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, rgb(label.color));
            response.on_hover_text(&label.name);
        }
    });
}

/// "Quá hạn 2 ngày · 2/5", "17:00 · còn 2 giờ · 2 tệp", "09:30 – 10:30 · Phòng họp 3",
/// "T7, 09:00 · Hằng tuần": the deadline in the danger color when late and the warning color
/// when close, then place, progress, files, repeat and a non-default state.
fn row_meta(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, task: &PersonalTask, deadline: TaskGroup, closed: bool) {
    let pal = env.pal;
    let now = chrono::Local::now().naive_local();
    let today = now.date();
    let local = |time: i64| chrono::DateTime::from_timestamp_millis(time).map(|t| t.with_timezone(&chrono::Local).naive_local());
    let when = |moment: chrono::NaiveDateTime| {
        if deadline == TaskGroup::Today && moment.date() == today {
            moment.format("%H:%M").to_string()
        } else {
            format!("{}, {}", super::date_pick::day_word(moment.date(), today), moment.format("%H:%M"))
        }
    };
    let late = deadline == TaskGroup::Overdue && !closed;
    let mut tone = if late { board::DeadlineTone::Late } else { board::DeadlineTone::Normal };
    let time = match (task.content.kind, task.content.start_at_ms.and_then(local), task.content.due_at_ms.and_then(local)) {
        (TaskKind::Appointment, Some(start), Some(end)) => {
            let end = if end.date() == start.date() { end.format("%H:%M").to_string() } else { when(end) };
            Some(format!("{} – {end}", when(start)))
        }
        (TaskKind::Work, _, Some(due)) if !closed => {
            let (word, word_tone) = board::deadline_word(due, now);
            tone = word_tone;
            Some(word)
        }
        (_, _, Some(due)) => Some(when(due)),
        (_, Some(start), None) => Some(format!("Bắt đầu {}", when(start))),
        _ => None,
    };
    let mut rest: Vec<String> = Vec::new();
    if !task.content.location.trim().is_empty() {
        rest.push(note_board::preview(&task.content.location, 40));
    }
    if let Some((checked, total)) = task.progress() {
        rest.push(format!("{checked}/{total}"));
    }
    if !task.attachments.is_empty() {
        rest.push(format!("{} tệp", task.attachments.len()));
    }
    if series.content.repeat != TaskRepeat::Once {
        rest.push(repeat_name(series.content.repeat).to_owned());
    }
    if matches!(task.content.state, TaskState::Doing | TaskState::Waiting | TaskState::Cancelled) {
        rest.push(state_name(task.content.state).to_owned());
    }
    if task.content.kind == TaskKind::Appointment && task.content.location.trim().is_empty() && time.is_none() {
        rest.push("Lịch hẹn".to_owned());
    }
    if let Some(time) = &time {
        let color = match tone {
            board::DeadlineTone::Late => pal.danger_text,
            board::DeadlineTone::Soon => pal.warning_fg,
            board::DeadlineTone::Normal => pal.text_secondary,
        };
        ui.label(RichText::new(time).role(TextRole::Caption).color(color));
    }
    if !rest.is_empty() {
        let lead = if time.is_some() { " · " } else { "" };
        ui.label(RichText::new(format!("{lead}{}", rest.join(" · "))).role(TextRole::Caption).color(pal.text_secondary));
    }
}

fn repeat_name(repeat: crate::personal_tasks::TaskRepeat) -> &'static str {
    match repeat {
        crate::personal_tasks::TaskRepeat::Once => "Một lần",
        crate::personal_tasks::TaskRepeat::Daily => "Hằng ngày",
        crate::personal_tasks::TaskRepeat::Weekly => "Hằng tuần",
        crate::personal_tasks::TaskRepeat::Monthly => "Hằng tháng",
    }
}

fn date_label(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let day =
        ["T2", "T3", "T4", "T5", "T6", "T7", "CN"][date.weekday().num_days_from_monday() as usize];
    format!("{day} {}", date.format("%d/%m"))
}
fn state_name(state: TaskState) -> &'static str {
    board::state_name(state)
}

fn priority_name(priority: TaskPriority) -> &'static str {
    board::priority_name(priority)
}

pub(super) fn draw_icon_task(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(size * 0.7));
    painter.rect_stroke(rect, 2.0, Stroke::new(1.5_f32, color));
    painter.line_segment([rect.left_center(), center], Stroke::new(1.5_f32, color));
    painter.line_segment([center, rect.right_top()], Stroke::new(1.5_f32, color));
}
