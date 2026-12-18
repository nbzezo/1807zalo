#[path = "personal_task_editor.rs"]
mod editor;
#[path = "personal_task_files.rs"]
mod files;
use super::*;
use crate::personal_tasks::{PersonalTask, TaskFilter, TaskKind, TaskPriority, TaskState};
use crate::task_calendar::{CalendarView, TaskBucket};
use crate::task_work::{TaskJob, TaskReply, TaskRequest, TaskWork};

pub(super) struct TasksUi {
    pub menu_open: bool,
    pub open: bool,
    identity: Option<(String, u64)>,
    work: TaskWork,
    loading: bool,
    loaded: bool,
    tasks: Vec<PersonalTask>,
    filter: TaskFilter,
    thread_query: String,
    selected: chrono::NaiveDate,
    date_only: bool,
    calendar: bool,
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
    quick_slot: Option<Option<TaskBucket>>,
    /// Open the quick-added task in the detail pane once it is stored (Shift+Enter).
    quick_open_after: bool,
    /// Checklist line to focus next frame (a new line from Enter or "Thêm mục").
    focus_check: Option<usize>,
    /// "Ẩn mục đã xong" in the detail pane's checklist.
    hide_done: bool,
    label_query: String,
    /// The "Lần lưu trước chưa có kết quả" dialog was closed for the current attempt.
    pending_dismissed: bool,
}

impl Default for TasksUi {
    fn default() -> Self {
        Self {
            menu_open: false,
            open: false,
            identity: None,
            work: TaskWork::default(),
            loading: false,
            loaded: false,
            tasks: Vec::new(),
            filter: TaskFilter::default(),
            thread_query: String::new(),
            selected: chrono::Local::now().date_naive(),
            date_only: false,
            calendar: false,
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
        }
    }
}

impl ZaloGuiApp {
    pub(in crate::gui) fn open_reminded_task(&mut self, task: PersonalTask) {
        if self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.task.id == task.id && editor.task.account_id == task.account_id) {
            self.tasks_ui.open = true;
            self.notes_ui.open = false;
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
        self.tasks_ui.identity = None;
        self.tasks_ui.open = false;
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
        if matches!(job, TaskJob::Save { .. } | TaskJob::Complete { .. } | TaskJob::Period { .. }) { self.invalidate_note_reminder_reads(); }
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
                if !self.tasks_ui.open { return; }
                self.tasks_ui.error.clear();
                self.install_task_editor(crate::task_editor::TaskEditor::new(task));
            }
            Ok(TaskReply::Deleted(id, files)) => {
                self.tasks_ui.tasks.retain(|task| task.id != Some(id));
                self.queue_task_file_cleanup(&request.account, files);
                self.tasks_ui.retry = None;
                self.tasks_ui.error.clear();
                self.show_toast("Đã hoàn tác: công việc vừa tạo đã được xóa.");
            }
            Ok(TaskReply::Listed(tasks)) => {
                self.tasks_ui.tasks = tasks;
                if self.shared_labels.ready {
                    self.tasks_ui.filter.labels.retain(|id| {
                        self.shared_labels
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
                    self.tasks_ui.quick_text.clear();
                    self.tasks_ui.quick_refocus = !open_after;
                    if open_after {
                        self.tasks_ui.quick_slot = None;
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

    pub(super) fn nav_open_tasks(&mut self) {
        if !self.flush_personal_note() {
            return;
        }
        self.notes_ui.open = false;
        self.feed_modal_open = false;
        self.contacts_view_open = false;
        self.tasks_ui.open = true;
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
                            if self.tasks_ui.calendar {
                                self.tasks_calendar(ui, pal, now, &mut actions);
                            } else {
                                self.tasks_list(ui, pal, now, &mut actions);
                            }
                        },
                    );
                });
            });
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) && !self.tasks_ui.loading {
            actions.create = Some(TaskKind::Work);
        }
        let opens_editor = actions.quick.as_ref().is_some_and(|quick| quick.open);
        if (actions.create.is_some() || actions.edit.is_some() || opens_editor) && self.tasks_ui.editor.is_some() && !self.guard_task_editor(false) {
            if opens_editor { actions.quick = None; }
            actions.create = None;
            actions.edit = None;
        }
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
            self.save_quick_task(&quick.text, quick.date, quick.open);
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

    /// Store a task typed in a group's "Thêm công việc" box; the text stays until the save
    /// succeeds. A line without a date takes `group_date` (the group the box sits in).
    /// `open_after` opens the new task in the detail pane once stored (Shift+Enter).
    fn save_quick_task(&mut self, text: &str, group_date: Option<chrono::NaiveDate>, open_after: bool) {
        let today = chrono::Local::now().date_naive();
        let labels: Vec<(i64, &str)> = self.shared_labels.catalog.iter().map(|label| (label.id, label.name.as_str())).collect();
        let parsed = super::task_quick_add::parse(text, today, &labels);
        if parsed.title.is_empty() {
            self.tasks_ui.error = "Nhập tiêu đề công việc, rồi thêm ngày giờ, #nhãn hoặc !ưu tiên nếu cần.".into();
            return;
        }
        let mut task = match PersonalTask::new(&self.user_uin, TaskKind::Work) {
            Ok(task) => task,
            Err(error) => {
                self.tasks_ui.error = error.to_string();
                return;
            }
        };
        task.content.title = parsed.title.clone();
        task.label_ids = parsed.label_ids.clone();
        if let Some(priority) = parsed.priority {
            task.content.priority = priority;
        }
        let mut editor = crate::task_editor::TaskEditor::new(task);
        if let Some(due) = quick_due(&parsed, group_date, today) {
            editor.due = super::date_pick::format_field(due);
        }
        match editor.prepare_save() {
            Ok((token, task)) => {
                self.tasks_ui.error.clear();
                self.send_task_job(TaskJob::Save { task: Box::new(task), token });
                self.tasks_ui.quick_pending = self.tasks_ui.loading;
                self.tasks_ui.quick_open_after = open_after && self.tasks_ui.loading;
            }
            Err(error) => self.tasks_ui.error = error.to_string(),
        }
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

    /// "Thêm công việc" row at the end of a group; once clicked, the Trello-style box: Enter
    /// adds and keeps it open, Shift+Enter or "Mở chi tiết" adds and opens the detail pane.
    fn task_quick_add(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, slot: Option<TaskBucket>, actions: &mut TaskActions) {
        let today = chrono::Local::now().date_naive();
        let group_date = slot_date(slot, today);
        if self.tasks_ui.quick_slot != Some(slot) {
            let response = ui.add(egui::Button::new(RichText::new(format!("{} Thêm công việc", lucide::PLUS)).role(TextRole::Label).color(pal.text_secondary)).frame(false))
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                self.tasks_ui.quick_slot = Some(slot);
                self.tasks_ui.quick_text.clear();
                self.tasks_ui.quick_refocus = true;
            }
            return;
        }
        let enabled = !self.tasks_ui.loading;
        let id = Id::new(("task_quick_add", &self.user_uin, bucket_name(slot)));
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
                let text = self.tasks_ui.quick_text.trim();
                let labels: Vec<(i64, &str)> = self.shared_labels.catalog.iter().map(|label| (label.id, label.name.as_str())).collect();
                let parsed = super::task_quick_add::parse(text, today, &labels);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    if let Some(due) = quick_due(&parsed, group_date, today) {
                        let day = super::date_pick::day_word(due.date(), today);
                        controls::badge(ui, pal, lucide::CLOCK, &format!("{day}, {}", due.format("%H:%M")), true, None);
                    }
                    for label in self.shared_labels.catalog.iter().filter(|label| parsed.label_ids.contains(&label.id)) {
                        controls::badge(ui, pal, lucide::TAG, &label.name, true, Some(rgb(label.color)));
                    }
                    if let Some(priority) = parsed.priority {
                        controls::badge(ui, pal, lucide::FLAG, &format!("Ưu tiên {}", priority_name(priority).to_lowercase()), true, None);
                    }
                });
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
            return;
        }
        let text = self.tasks_ui.quick_text.trim();
        if let Some(open) = submit.filter(|_| !text.is_empty()) {
            actions.quick = Some(QuickSubmit { text: text.to_owned(), date: group_date, open });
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
        controls::segmented(ui, pal, &mut self.tasks_ui.calendar, &[(false, "Danh sách"), (true, "Lịch")]);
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
        let filter = &mut self.tasks_ui.filter;
        let catalog = &self.shared_labels.catalog;
        let threads = &self.threads;
        let thread_query = &mut self.tasks_ui.thread_query;
        let active = usize::from(!filter.states.is_empty())
            + usize::from(!filter.priorities.is_empty())
            + usize::from(!filter.labels.is_empty())
            + usize::from(filter.thread_id.is_some());
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 120.0).clamp(160.0, 420.0);
            changed |= controls::search_field(ui, pal, &mut filter.query, "Tìm tiêu đề, mô tả, checklist", "Tìm công việc", width).changed();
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
                ui.add(egui::TextEdit::singleline(thread_query).hint_text("Mọi hội thoại").desired_width(ui.available_width()))
                    .named("Tìm hội thoại để lọc công việc");
                let query = thread_query.trim().to_lowercase();
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    changed |= ui.selectable_value(&mut filter.thread_id, None, "Mọi hội thoại").changed();
                    for thread in threads.iter().filter(|thread| thread.name.to_lowercase().contains(&query)).take(48) {
                        changed |= ui.selectable_value(&mut filter.thread_id, Some(thread.id.clone()), &thread.name).changed();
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
        });
        changed
    }

    /// Quick views with counts, then the rows grouped by deadline, each group ending in its
    /// "Thêm công việc" box.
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
        let rows: Vec<TaskRowRef> = rows
            .into_iter()
            .map(|(index, at)| TaskRowRef { index, at, bucket: row_bucket(&self.tasks_ui.tasks[index], at, now) })
            .collect();
        ui.horizontal_wrapped(|ui| {
            for (view, name) in QuickView::ALL {
                let count = rows.iter().filter(|row| view.matches(row.bucket)).count();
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
        let rows: Vec<TaskRowRef> = rows.into_iter().filter(|row| quick.matches(row.bucket)).collect();
        let range = note_board::page_range(&mut self.tasks_ui.page, rows.len());
        if rows.len() > note_board::PAGE_SIZE {
            match controls::pager(ui, pal, range.start, range.end, rows.len()) {
                -1 => self.tasks_ui.page = self.tasks_ui.page.saturating_sub(1),
                1 => self.tasks_ui.page = self.tasks_ui.page.saturating_add(1),
                _ => {}
            }
        }
        let open_id = self.tasks_ui.editor.as_ref().and_then(|editor| editor.task.id);
        let today_missing = matches!(quick, QuickView::All | QuickView::Today)
            && range.start == 0
            && !rows.iter().any(|row| row.bucket == Some(TaskBucket::Today));
        egui::ScrollArea::vertical()
            .id_salt(("task_list", self.tasks_ui.page, date))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if today_missing && self.tasks_ui.loaded {
                    let overdue = rows.iter().take_while(|row| row.bucket == Some(TaskBucket::Overdue)).count().min(range.len());
                    self.task_group(ui, pal, &rows[range.start..range.start + overdue], &rows, open_id, actions);
                    group_header(ui, pal, Some(TaskBucket::Today), 0);
                    self.task_quick_add(ui, pal, Some(TaskBucket::Today), actions);
                    self.task_group(ui, pal, &rows[range.start + overdue..range.end], &rows, open_id, actions);
                } else {
                    self.task_group(ui, pal, &rows[range.clone()], &rows, open_id, actions);
                }
                if rows.is_empty() && self.tasks_ui.loaded {
                    controls::empty_state(ui, pal, lucide::CHECK_CHECK, "Không có công việc phù hợp", "Thử bỏ bộ lọc hoặc thêm công việc ở nhóm Hôm nay.");
                }
            });
    }

    /// Rows of one page, a header before each deadline group and "Thêm công việc" after it
    /// (not after "Quá hạn"). `all` gives the full group counts.
    fn task_group(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, page: &[TaskRowRef], all: &[TaskRowRef], open_id: Option<i64>, actions: &mut TaskActions) {
        let mut previous = None;
        for (position, row) in page.iter().enumerate() {
            if previous != Some(row.bucket) {
                let count = all.iter().filter(|other| other.bucket == row.bucket).count();
                group_header(ui, pal, row.bucket, count);
                previous = Some(row.bucket);
            }
            let env = RowEnv { pal, labels: &self.shared_labels.catalog, loading: self.tasks_ui.loading, open_id };
            task_row(ui, &env, &self.tasks_ui.tasks[row.index], actions, row.at, row.bucket);
            let last_of_group = page.get(position + 1).is_none_or(|next| next.bucket != row.bucket);
            if last_of_group && row.bucket != Some(TaskBucket::Overdue) {
                self.task_quick_add(ui, pal, row.bucket, actions);
                ui.add_space(6.0);
            }
        }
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
        let env = RowEnv { pal, labels: &self.shared_labels.catalog, loading: self.tasks_ui.loading, open_id: self.tasks_ui.editor.as_ref().and_then(|editor| editor.task.id) };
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
    let next = if state.calendar && state.view == CalendarView::Month {
        if forward {
            state.selected.checked_add_months(Months::new(1))
        } else {
            state.selected.checked_sub_months(Months::new(1))
        }
    } else {
        let days = Days::new(if state.calendar && state.view == CalendarView::Day {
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
}

/// A quick-add line with the date of the group it was typed in.
struct QuickSubmit {
    text: String,
    date: Option<chrono::NaiveDate>,
    open: bool,
}

/// Shared inputs of every task row.
struct RowEnv<'a> {
    pal: &'a ThemePalette,
    labels: &'a [crate::labels::Label],
    loading: bool,
    /// Task open in the detail pane, drawn selected.
    open_id: Option<i64>,
}

/// One listed occurrence: task index, occurrence time and deadline group.
struct TaskRowRef {
    index: usize,
    at: Option<i64>,
    bucket: Option<TaskBucket>,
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

    fn matches(self, bucket: Option<TaskBucket>) -> bool {
        match self {
            QuickView::All => true,
            QuickView::Overdue => bucket == Some(TaskBucket::Overdue),
            QuickView::Today => bucket == Some(TaskBucket::Today),
            QuickView::Upcoming => matches!(bucket, Some(TaskBucket::Tomorrow | TaskBucket::Upcoming)),
            QuickView::NoDeadline => matches!(bucket, Some(TaskBucket::NoDeadline) | None),
        }
    }
}

fn row_bucket(task: &PersonalTask, at: Option<i64>, now: i64) -> Option<TaskBucket> {
    let projected = at.and_then(|at| crate::task_calendar::project(task, at).ok());
    crate::task_calendar::bucket(projected.as_ref().unwrap_or(task), now, &chrono::Local).ok()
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
        task_row(ui, env, task, actions, Some(at), row_bucket(task, Some(at), now));
    }
}

const RECURRING_HINT: &str = "Mục lặp · trạng thái của kỳ đang xem. Mở mục để sửa cả lịch lặp.";

/// Deadline group title with its count; "Quá hạn" in the danger color.
fn group_header(ui: &mut egui::Ui, pal: &ThemePalette, bucket: Option<TaskBucket>, count: usize) {
    ui.add_space(6.0);
    let color = (bucket == Some(TaskBucket::Overdue)).then_some(pal.danger_text);
    controls::section_header(ui, pal, bucket_name(bucket), Some(count), color);
}

/// Date a group's "Thêm công việc" box fills in: today or tomorrow; none for the others.
fn slot_date(slot: Option<TaskBucket>, today: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
    match slot {
        Some(TaskBucket::Today) => Some(today),
        Some(TaskBucket::Tomorrow) => today.succ_opt(),
        _ => None,
    }
}

/// Deadline of a quick-added task: what the line says, else the group's date (today at 17:00,
/// or 23:59 once 17:00 has passed, so it stays in "Hôm nay"; other days at 09:00).
fn quick_due(parsed: &super::task_quick_add::QuickTask, group_date: Option<chrono::NaiveDate>, today: chrono::NaiveDate) -> Option<chrono::NaiveDateTime> {
    if parsed.date.is_some() || parsed.time.is_some() {
        let date = parsed.date.or(group_date).unwrap_or(today);
        return Some(date.and_time(parsed.time.unwrap_or_else(super::date_pick::default_time)));
    }
    let date = group_date?;
    let time = if date == today {
        let five = chrono::NaiveTime::from_hms_opt(17, 0, 0).unwrap_or(chrono::NaiveTime::MIN);
        if chrono::Local::now().time() < five { five } else { chrono::NaiveTime::from_hms_opt(23, 59, 0).unwrap_or(chrono::NaiveTime::MIN) }
    } else {
        super::date_pick::default_time()
    };
    Some(date.and_time(time))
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

/// A task as one compact line: round completion toggle, title, then "time · place · progress ·
/// files" underneath; priority flag and label dots at the right. Clicking the row opens it.
fn task_row(
    ui: &mut egui::Ui,
    env: &RowEnv,
    series: &PersonalTask,
    actions: &mut TaskActions,
    at_ms: Option<i64>,
    bucket: Option<TaskBucket>,
) {
    let pal = env.pal;
    let projected = at_ms.and_then(|at| crate::task_calendar::project(series, at).ok());
    let task = projected.as_ref().unwrap_or(series);
    let recurring = series.content.repeat != crate::personal_tasks::TaskRepeat::Once;
    let title = note_board::preview(&task.content.title, 100);
    let done = task.content.state == TaskState::Completed;
    let closed = task.content.state.terminal();
    let selected = series.id.is_some() && series.id == env.open_id;
    ui.push_id((task.id, at_ms), |ui| {
        let background = ui.painter().add(egui::Shape::Noop);
        let row = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            egui::Frame::none().inner_margin(Margin::symmetric(8.0, 6.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let mut checked = done;
                    let can_complete = !env.loading && task.content.state != TaskState::Cancelled && (!recurring || at_ms.is_some());
                    if controls::round_check(ui, pal, &mut checked, can_complete, &format!("Hoàn thành: {title}")).changed() {
                        if let Some(id) = task.id {
                            actions.completion = Some(if recurring {
                                TaskJob::Period { id, revision: task.revision, at_ms: at_ms.unwrap_or_default(), state: checked.then_some(TaskState::Completed) }
                            } else {
                                TaskJob::Complete { id, revision: task.revision, completed: checked }
                            });
                        }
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
                            row_meta(ui, env, series, task, bucket, closed);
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
        let fill = match (selected, response.hovered()) {
            (true, _) => Some(pal.bg_selected),
            (false, true) => Some(pal.bg_hover),
            (false, false) => None,
        };
        if let Some(fill) = fill {
            ui.painter().set(background, egui::Shape::rect_filled(response.rect, Rounding::same(8.0), fill));
        }
        if response.clicked() && !env.loading {
            if let Some(id) = series.id {
                actions.edit = Some((id, response.id));
            }
        }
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

/// "17:00 · 2/5 · 2 tệp", "09:30 – 10:30 · Phòng họp 3", "T7, 09:00 · Hằng tuần": the time in
/// the danger color when late, then place, progress, files, repeat and a non-default state.
fn row_meta(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, task: &PersonalTask, bucket: Option<TaskBucket>, closed: bool) {
    let pal = env.pal;
    let today = chrono::Local::now().date_naive();
    let local = |time: i64| chrono::DateTime::from_timestamp_millis(time).map(|t| t.with_timezone(&chrono::Local).naive_local());
    let when = |moment: chrono::NaiveDateTime| {
        if bucket == Some(TaskBucket::Today) && moment.date() == today {
            moment.format("%H:%M").to_string()
        } else {
            format!("{}, {}", super::date_pick::day_word(moment.date(), today), moment.format("%H:%M"))
        }
    };
    let time = match (task.content.kind, task.content.start_at_ms.and_then(local), task.content.due_at_ms.and_then(local)) {
        (TaskKind::Appointment, Some(start), Some(end)) => {
            let end = if end.date() == start.date() { end.format("%H:%M").to_string() } else { when(end) };
            Some(format!("{} – {end}", when(start)))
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
    if series.content.repeat != crate::personal_tasks::TaskRepeat::Once {
        rest.push(repeat_name(series.content.repeat).to_owned());
    }
    if matches!(task.content.state, TaskState::Doing | TaskState::Waiting | TaskState::Cancelled) {
        rest.push(state_name(task.content.state).to_owned());
    }
    if task.content.kind == TaskKind::Appointment && task.content.location.trim().is_empty() && time.is_none() {
        rest.push("Lịch hẹn".to_owned());
    }
    let late = bucket == Some(TaskBucket::Overdue) && !closed;
    if let Some(time) = &time {
        ui.label(RichText::new(time).role(TextRole::Caption).color(if late { pal.danger_text } else { pal.text_secondary }));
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

fn bucket_name(bucket: Option<TaskBucket>) -> &'static str {
    match bucket {
        Some(TaskBucket::Overdue) => "Quá hạn",
        Some(TaskBucket::Today) => "Hôm nay",
        Some(TaskBucket::Tomorrow) => "Ngày mai",
        Some(TaskBucket::Upcoming) => "Sắp tới",
        _ => "Chưa có hạn",
    }
}
fn date_label(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let day =
        ["T2", "T3", "T4", "T5", "T6", "T7", "CN"][date.weekday().num_days_from_monday() as usize];
    format!("{day} {}", date.format("%d/%m"))
}
fn state_name(state: TaskState) -> &'static str {
    match state {
        TaskState::Todo => "Chưa làm",
        TaskState::Doing => "Đang làm",
        TaskState::Waiting => "Chờ xử lý",
        TaskState::Completed => "Hoàn thành",
        TaskState::Cancelled => "Đã hủy",
    }
}
fn priority_name(priority: TaskPriority) -> &'static str {
    match priority {
        TaskPriority::Urgent => "Khẩn cấp",
        TaskPriority::High => "Cao",
        TaskPriority::Medium => "Trung bình",
        TaskPriority::Low => "Thấp",
    }
}

pub(super) fn draw_icon_task(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(size * 0.7));
    painter.rect_stroke(rect, 2.0, Stroke::new(1.5_f32, color));
    painter.line_segment([rect.left_center(), center], Stroke::new(1.5_f32, color));
    painter.line_segment([center, rect.right_top()], Stroke::new(1.5_f32, color));
}
