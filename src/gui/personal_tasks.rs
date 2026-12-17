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
        self.tasks_ui.error.clear();
        self.tasks_ui.retry = None;
    }

    pub(super) fn invalidate_tasks(&mut self) {
        self.tasks_ui.work.cancel();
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
                if let Some(editor) = self.tasks_ui.editor.as_mut() {
                    editor.error = error;
                    editor.operation = None;
                }
                self.tasks_ui.retry = None;
            }
            Ok(TaskReply::Opened(task)) => {
                self.tasks_ui.retry = None;
                if !self.tasks_ui.open { return; }
                self.tasks_ui.error.clear();
                self.install_task_editor(crate::task_editor::TaskEditor::new(task));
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
                let editor_save = matches!(self.tasks_ui.retry, Some(TaskJob::Save { .. }));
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
                if matches!(self.tasks_ui.retry, Some(TaskJob::Save { .. })) {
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
        let mut completion = None;
        let mut edit = None;
        let mut create = None;
        let mut retry = None;
        let mut reload = false;
        let mut cleanup = false;
        let now = chrono::Utc::now().timestamp_millis();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_app).inner_margin(16.0))
            .show(ctx, |ui| {
                ui.push_id(("tasks", &self.user_uin, self.active_account_epoch), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.label(RichText::new("Công việc và lịch hẹn").role(TextRole::Heading));
                    if !self.tasks_ui.files.cleanup_warning.is_empty() {
                        ui.label(RichText::new(&self.tasks_ui.files.cleanup_warning).color(pal.danger_text).role(TextRole::Body));
                    }
                    if self.tasks_ui.files.pending.contains_key(&self.user_uin)
                        && ui.add_enabled(!self.tasks_ui.loading && self.tasks_ui.editor.is_none(), egui::Button::new("Thử dọn tệp lại")).clicked() {
                        cleanup = true;
                    }
                    ui.add_enabled_ui(
                        !self.account_switch_in_flight && self.tasks_ui.editor.is_none(),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(
                                    &mut self.tasks_ui.calendar,
                                    false,
                                    "Danh sách",
                                );
                                ui.selectable_value(&mut self.tasks_ui.calendar, true, "Lịch");
                                ui.add_enabled_ui(!self.tasks_ui.loading, |ui| {
                                    let menu = ui.menu_button("Tạo mới", |ui| {
                                        for (kind, name) in [
                                            (TaskKind::Work, "Công việc"),
                                            (TaskKind::Appointment, "Lịch hẹn"),
                                        ] {
                                            let response = ui.button(name);
                                            if response.clicked() {
                                                create = Some(kind);
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                    if create.is_some() {
                                        self.tasks_ui.opener = Some(menu.response.id);
                                    }
                                });
                                if ui
                                    .add_enabled(
                                        !self.tasks_ui.loading,
                                        egui::Button::new("Tải lại"),
                                    )
                                    .clicked()
                                {
                                    reload = true;
                                }
                                if self.tasks_ui.loading {
                                    ui.spinner();
                                    ui.label("Đang xử lý công việc…");
                                }
                            });
                            if !self.tasks_ui.error.is_empty() {
                                ui.label(
                                    RichText::new(&self.tasks_ui.error)
                                        .color(pal.danger_text)
                                        .role(TextRole::Body),
                                );
                                if let Some(job) = self.tasks_ui.retry.as_ref() {
                                    if ui
                                        .add_enabled(
                                            !self.tasks_ui.loading,
                                            egui::Button::new("Thử lại"),
                                        )
                                        .clicked()
                                    {
                                        retry = Some(job.clone());
                                    }
                                }
                            }
                            let filter = &mut self.tasks_ui.filter;
                            let mut changed = ui
                                .add(
                                    egui::TextEdit::singleline(&mut filter.query)
                                        .hint_text("Tìm tiêu đề, mô tả hoặc checklist")
                                        .desired_width(ui.available_width()),
                                )
                                .named("Tìm công việc")
                                .changed();
                            ui.horizontal_wrapped(|ui| {
                                ui.menu_button("Trạng thái", |ui| {
                                    for state in [
                                        TaskState::Todo,
                                        TaskState::Doing,
                                        TaskState::Waiting,
                                        TaskState::Completed,
                                        TaskState::Cancelled,
                                    ] {
                                        changed |= filter_choice(
                                            ui,
                                            &mut filter.states,
                                            state,
                                            state_name(state),
                                        );
                                    }
                                });
                                ui.menu_button("Ưu tiên", |ui| {
                                    for priority in [
                                        TaskPriority::Urgent,
                                        TaskPriority::High,
                                        TaskPriority::Medium,
                                        TaskPriority::Low,
                                    ] {
                                        changed |= filter_choice(
                                            ui,
                                            &mut filter.priorities,
                                            priority,
                                            priority_name(priority),
                                        );
                                    }
                                });
                                ui.menu_button("Nhãn", |ui| {
                                    for label in &self.shared_labels.catalog {
                                        let mut active = filter.labels.contains(&label.id);
                                        if shared_labels::label_checkbox(ui, label, &mut active) {
                                            changed = true;
                                            filter.labels.retain(|id| *id != label.id);
                                            if active {
                                                filter.labels.push(label.id);
                                            }
                                        }
                                    }
                                });
                                ui.menu_button("Hội thoại", |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.tasks_ui.thread_query)
                                            .hint_text("Tìm tên hội thoại"),
                                    )
                                    .named("Tìm hội thoại để lọc công việc");
                                    let query = self.tasks_ui.thread_query.trim().to_lowercase();
                                    changed |= ui
                                        .selectable_value(
                                            &mut filter.thread_id,
                                            None,
                                            "Mọi hội thoại",
                                        )
                                        .changed();
                                    egui::ScrollArea::vertical()
                                        .max_height(240.0)
                                        .show(ui, |ui| {
                                            for thread in self
                                                .threads
                                                .iter()
                                                .filter(|thread| {
                                                    thread.name.to_lowercase().contains(&query)
                                                })
                                                .take(48)
                                            {
                                                changed |= ui
                                                    .selectable_value(
                                                        &mut filter.thread_id,
                                                        Some(thread.id.clone()),
                                                        &thread.name,
                                                    )
                                                    .changed();
                                            }
                                        });
                                    ui.label("Hiện tối đa 48 hội thoại. Nhập tên để thu hẹp.");
                                });
                                if ui.button("Bỏ bộ lọc").clicked() {
                                    *filter = TaskFilter::default();
                                    changed = true;
                                }
                            });
                            if changed {
                                self.tasks_ui.page = 0;
                            }
                            ui.horizontal_wrapped(|ui| {
                                if ui.button("Trước").named("Khoảng ngày trước").clicked()
                                {
                                    shift_date(&mut self.tasks_ui, false);
                                }
                                if ui.button("Hôm nay").clicked() {
                                    self.tasks_ui.selected = chrono::Local::now().date_naive();
                                    self.tasks_ui.page = 0;
                                }
                                if ui.button("Sau").named("Khoảng ngày sau").clicked() {
                                    shift_date(&mut self.tasks_ui, true);
                                }
                                ui.label(self.tasks_ui.selected.format("%d/%m/%Y").to_string());
                                if self.tasks_ui.calendar {
                                    for (view, title) in [
                                        (CalendarView::Day, "Ngày"),
                                        (CalendarView::Week, "Tuần"),
                                        (CalendarView::Month, "Tháng"),
                                    ] {
                                        ui.selectable_value(&mut self.tasks_ui.view, view, title);
                                    }
                                } else if outlined_checkbox(ui, &mut self.tasks_ui.date_only, "Chỉ ngày đã chọn")
                                    .changed()
                                {
                                    self.tasks_ui.page = 0;
                                }
                            });
                            if !self.tasks_ui.calendar {
                                ui.label("Mục lặp hiện kỳ chưa hoàn tất sớm nhất. Chọn ngày hoặc Lịch để xem các kỳ khác, kể cả kỳ đã hoàn tất.");
                                if let Ok(dates) = crate::task_calendar::visible_dates(
                                    self.tasks_ui.selected,
                                    CalendarView::Week,
                                ) {
                                    ui.horizontal_wrapped(|ui| {
                                        for date in dates {
                                            if ui
                                                .selectable_label(
                                                    date == self.tasks_ui.selected,
                                                    date_label(date),
                                                )
                                                .clicked()
                                            {
                                                self.tasks_ui.selected = date;
                                                self.tasks_ui.page = 0;
                                            }
                                        }
                                    });
                                }
                            }
                            ui.separator();
                            let date = (!self.tasks_ui.calendar && self.tasks_ui.date_only)
                                .then_some(self.tasks_ui.selected);
                            let mut calendar_filter = self.tasks_ui.filter.clone();
                            if self.tasks_ui.calendar { calendar_filter.states.clear(); }
                            let indices = crate::task_work::visible_indices(
                                &self.tasks_ui.tasks,
                                &calendar_filter,
                                date,
                                now,
                                &chrono::Local,
                            );
                            if self.tasks_ui.calendar {
                                ui.label(
                                "Lịch hiển thị từng kỳ lặp. Hoàn thành hoặc hủy chỉ áp dụng cho kỳ đang xem.",
                            );
                                let dates = crate::task_calendar::visible_dates(
                                    self.tasks_ui.selected,
                                    self.tasks_ui.view,
                                )
                                .unwrap_or_default();
                                egui::ScrollArea::vertical().id_salt("task_calendar").show(
                                    ui,
                                    |ui| {
                                        let columns = if self.tasks_ui.view != CalendarView::Day
                                            && ui.available_width() >= 700.0
                                        {
                                            7
                                        } else {
                                            1
                                        };
                                        for week in dates.chunks(columns) {
                                            ui.columns(columns, |uis| {
                                                for (ui, date) in uis.iter_mut().zip(week) {
                                                    ui.push_id(date, |ui| {
                                                        ui.group(|ui| {
                                                            if ui
                                                                .selectable_label(
                                                                    *date == self.tasks_ui.selected,
                                                                    date_label(*date),
                                                                )
                                                                .clicked()
                                                            {
                                                                self.tasks_ui.selected = *date;
                                                                self.tasks_ui.calendar = false;
                                                                self.tasks_ui.date_only = true;
                                                                self.tasks_ui.page = 0;
                                                            }
                                                            let daily = match crate::task_work::occurrence_rows(&self.tasks_ui.tasks, &self.tasks_ui.filter, *date, &chrono::Local) {
                                                                Ok(rows) => rows,
                                                                Err(error) => { ui.label(error.to_string()); Vec::new() }
                                                            };
                                                            for (index, at) in daily.iter().take(3) {
                                                                task_row(ui, &self.tasks_ui.tasks[*index], pal, self.tasks_ui.loading, (&mut completion, &mut edit), false, Some(*at));
                                                            }
                                                            if daily.len() > 3 {
                                                                ui.label(format!(
                                                                    "Còn {} mục · chọn ngày để xem",
                                                                    daily.len() - 3
                                                                ));
                                                            }
                                                            if daily.is_empty() {
                                                                ui.label("Chưa có mục");
                                                            }
                                                        });
                                                    });
                                                }
                                            });
                                        }
                                    },
                                );
                            } else {
                                let rows: Vec<(usize, Option<i64>)> = if let Some(date) = date {
                                    match crate::task_work::occurrence_rows(&self.tasks_ui.tasks, &self.tasks_ui.filter, date, &chrono::Local) {
                                        Ok(rows) => rows.into_iter().map(|(index, at)| (index, Some(at))).collect(),
                                        Err(error) => { ui.label(error.to_string()); Vec::new() }
                                    }
                                } else {
                                    indices.iter().map(|index| (*index, crate::task_calendar::active_occurrence(&self.tasks_ui.tasks[*index], &chrono::Local).ok().flatten())).collect()
                                };
                                let range = note_board::page_range(&mut self.tasks_ui.page, rows.len());
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            self.tasks_ui.page > 0,
                                            egui::Button::new("Trang trước"),
                                        )
                                        .clicked()
                                    {
                                        self.tasks_ui.page = self.tasks_ui.page.saturating_sub(1);
                                    }
                                    ui.label(format!(
                                        "{}–{} / {}",
                                        if rows.is_empty() {
                                            0
                                        } else {
                                            range.start + 1
                                        },
                                        range.end,
                                        rows.len()
                                    ));
                                    if ui
                                        .add_enabled(
                                            range.end < rows.len(),
                                            egui::Button::new("Trang sau"),
                                        )
                                        .clicked()
                                    {
                                        self.tasks_ui.page = self.tasks_ui.page.saturating_add(1);
                                    }
                                });
                                egui::ScrollArea::vertical()
                                    .id_salt(("task_list", self.tasks_ui.page, date))
                                    .show(ui, |ui| {
                                        let mut previous = None;
                                        for (index, at) in &rows[range] {
                                            let task = &self.tasks_ui.tasks[*index];
                                            let projected = at.and_then(|at| crate::task_calendar::project(task, at).ok());
                                            let bucket = crate::task_calendar::bucket(
                                                projected.as_ref().unwrap_or(task),
                                                now,
                                                &chrono::Local,
                                            )
                                            .ok();
                                            if bucket != previous {
                                                ui.label(
                                                    RichText::new(bucket_name(bucket))
                                                        .role(TextRole::Title),
                                                );
                                                previous = bucket;
                                            }
                                            task_row(
                                                ui,
                                                task,
                                                pal,
                                                self.tasks_ui.loading,
                                                (&mut completion, &mut edit),
                                                true,
                                                *at,
                                            );
                                        }
                                        if rows.is_empty() && self.tasks_ui.loaded {
                                            ui.label("Không có công việc phù hợp.");
                                        }
                                    });
                            }
                        },
                    );
                });
            });
        if cleanup {
            self.start_task_file_cleanup();
        } else if let Some(kind) = create {
            match PersonalTask::new(&self.user_uin, kind) {
                Ok(task) => self.install_task_editor(crate::task_editor::TaskEditor::new(task)),
                Err(error) => self.tasks_ui.error = error.to_string(),
            }
        } else if let Some((id, opener)) = edit {
            self.tasks_ui.opener = Some(opener);
            self.send_task_job(TaskJob::Open { id });
        } else if reload {
            self.invalidate_tasks();
            self.tasks_ui.error.clear();
            self.tasks_ui.retry = None;
        } else if let Some(job) = retry.or(completion) {
            self.send_task_job(job);
        }
        self.render_task_editor(ctx, pal);
        if self.tasks_ui.return_focus {
            self.tasks_ui.return_focus = false;
            if let Some(opener) = self.tasks_ui.opener.take() {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
        }
    }
}

fn filter_choice<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    choices: &mut Vec<T>,
    value: T,
    label: &str,
) -> bool {
    let mut active = choices.contains(&value);
    if !outlined_checkbox(ui, &mut active, label).changed() {
        return false;
    }
    choices.retain(|v| *v != value);
    if active {
        choices.push(value);
    }
    true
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

const RECURRING_HINT: &str = "Mục lặp · trạng thái của kỳ đang xem. Nhấn tiêu đề để sửa cả lịch lặp.";

fn task_row(
    ui: &mut egui::Ui,
    task: &PersonalTask,
    pal: &ThemePalette,
    loading: bool,
    actions: (&mut Option<TaskJob>, &mut Option<(i64, Id)>),
    expanded: bool,
    at_ms: Option<i64>,
) {
    let (action, edit) = actions;
    let series = task;
    let projected = at_ms.and_then(|at| crate::task_calendar::project(series, at).ok());
    let task = projected.as_ref().unwrap_or(series);
    let recurring = series.content.repeat != crate::personal_tasks::TaskRepeat::Once;
    let narrow = ui.available_width() < 200.0;
    ui.push_id((task.id, at_ms), |ui| {
        egui::Frame::none()
            .fill(pal.bg_input)
            .inner_margin(if narrow { 4.0 } else { 8.0 })
            .show(ui, |ui| ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_width((ui.available_width() - 2.0).max(0.0));
                let mut checked = task.content.state == TaskState::Completed;
                let title = note_board::preview(&task.content.title, 100);
                let can_complete = !loading
                    && task.content.state != TaskState::Cancelled
                    && (!recurring || at_ms.is_some());
                ui.spacing_mut().interact_size.y = 30.0;
                let heading = if narrow { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Center) };
                let heading_size = Vec2::new(ui.available_width(), if narrow { 0.0 } else { 30.0 });
                let response = ui.allocate_ui_with_layout(heading_size, heading, |ui| {
                    let toggled = ui.add_enabled_ui(can_complete, |ui| {
                        outlined_checkbox(ui, &mut checked, "").named(&format!("Hoàn thành: {title}")).changed()
                    }).inner;
                    if let Some(id) = task.id.filter(|_| toggled) {
                        *action = Some(if recurring {
                            TaskJob::Period { id, revision: task.revision, at_ms: at_ms.unwrap_or_default(), state: checked.then_some(TaskState::Completed) }
                        } else { TaskJob::Complete { id, revision: task.revision, completed: checked } });
                    }
                    ui.add_enabled(!loading, egui::Button::new(&title).wrap())
                }).inner;
                let response = if recurring && narrow { response.on_hover_text(RECURRING_HINT) } else { response };
                if response.clicked() {
                    if let Some(id) = task.id {
                        *edit = Some((id, response.id));
                    }
                }
                ui.label(format!(
                    "{} · {} · {}",
                    if task.content.kind == TaskKind::Appointment {
                        "Lịch hẹn"
                    } else {
                        "Công việc"
                    },
                    state_name(task.content.state),
                    priority_name(task.content.priority)
                ));
                if recurring {
                    ui.label(if narrow { "Mục lặp" } else { RECURRING_HINT });
                    if let (Some(id), Some(at_ms)) = (task.id, at_ms) {
                        if ui.add_enabled(!loading, egui::Button::new(if task.content.state.terminal() { "Mở lại kỳ này" } else { "Hủy kỳ này" })).clicked() {
                            *action = Some(TaskJob::Period { id, revision: task.revision, at_ms, state: (!task.content.state.terminal()).then_some(TaskState::Cancelled) });
                        }
                    }
                }
                let format_time = |time| {
                    chrono::DateTime::from_timestamp_millis(time)
                        .map(|t| {
                            t.with_timezone(&chrono::Local)
                                .format("%d/%m %H:%M")
                                .to_string()
                        })
                        .unwrap_or_else(|| "Ngày giờ không hợp lệ".into())
                };
                match (
                    task.content.kind,
                    task.content.start_at_ms,
                    task.content.due_at_ms,
                ) {
                    (TaskKind::Appointment, Some(start), Some(end)) => {
                        let (start, end) = (format_time(start), format_time(end));
                        let same_day = start.get(..5) == end.get(..5);
                        ui.label(format!("{} – {}", if narrow && same_day { start.get(6..).unwrap_or(&start) } else { &start }, if same_day { end.get(6..).unwrap_or(&end) } else { &end }));
                    }
                    (_, _, Some(due)) => {
                        ui.label(format!("Hạn: {}", format_time(due)));
                    }
                    _ => {
                        ui.label("Chưa có hạn");
                    }
                }
                if let Some((checked, total)) = task.progress() {
                    ui.label(format!("Tiến độ: {checked}/{total}"));
                }
                if expanded && !task.content.description.is_empty() {
                    ui.label(note_board::preview(&task.content.description, 240));
                }
            }));
        ui.add_space(6.0);
    });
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
