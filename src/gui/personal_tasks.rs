//! The Tasks page in egui. Its state and rules are in [`crate::app_core::model::tasks`].

#[path = "personal_task_editor.rs"]
mod editor;
#[path = "personal_task_files.rs"]
mod files;
#[path = "personal_task_views.rs"]
mod views;
use super::*;
use super::task_board::{self as board, GroupKey, QuickView, TaskColumn, TaskColumns, TaskGroup, TaskGrouping, TaskSort};
use crate::app_core::model::task_quick::{Capture, QuickLine, QuickRead, QuickSlot, TaskPlace};
use crate::app_core::model::task_rows::{self, completion_job, ListRows, Shown, TaskRow};
use crate::app_core::model::task_view::{PageView, RowKey};
use crate::app_core::model::tasks::{DeleteAsk, Effect, FollowAsk, FollowChoice, Leave, PaneInput, Tasks, BUSY};
use crate::personal_tasks::{PersonalTask, RelatedKind, RelatedParty, TaskFilter, TaskKind, TaskPriority, TaskRepeat, TaskState};
use crate::task_calendar::CalendarView;
use crate::task_lists::{TaskEventKind, TaskList};
use crate::task_work::{ListOp, TaskJob, TaskPatch, TaskReply, TaskRequest};
use crate::ui_core::task_words::{self as words, date_label, due_presets, long_date, table_columns, Cell, CellTone, RowFamily};
use std::collections::BTreeSet;

/// What this frontend keeps besides the model.
#[derive(Default)]
pub(super) struct TasksUi {
    pub(super) data: Tasks,
    pub menu_open: bool,
    /// What opened the detail pane, to give the focus back to.
    opener: Option<Id>,
    /// The left column is drawn this frame (open and the page is wide enough).
    nav_shown: bool,
    /// Pictures of [`crate::app_core::model::task_files::TaskFiles::previews`].
    previews: HashMap<String, TextureHandle>,
    /// Texture and opener of the image in the viewer.
    image_view: Option<(String, Id)>,
    image_opener: Option<Id>,
}

impl ZaloGuiApp {
    pub(in crate::gui) fn open_reminded_task(&mut self, task: PersonalTask) {
        let shown = self.tasks_ui.data.detail.editor.as_ref().is_some_and(|editor| editor.task.id == task.id && editor.task.account_id == task.account_id);
        if shown {
            self.page = Page::Tasks;
        } else { self.install_task_editor(crate::task_editor::TaskEditor::new(task)); }
    }

    pub(super) fn close_tasks_for_identity_change(&mut self) {
        self.close_task_history();
        self.drop_task_pictures();
        self.tasks_ui.data.leave_account();
        self.tasks_ui.opener = None;
        self.leave_page(Page::Tasks);
    }

    pub(super) fn withhold_hidden_tasks(&mut self, hidden: &HashSet<String>) {
        if self.tasks_ui.data.set_hidden(hidden) {
            self.close_task_history();
            self.drop_task_pictures();
        }
    }

    pub(super) fn invalidate_tasks(&mut self) {
        self.tasks_ui.data.invalidate();
    }

    pub(super) fn task_overdue_badge(&self) -> String {
        self.tasks_ui.data.overdue_badge(chrono::Utc::now().timestamp_millis())
    }

    fn task_request_current(&self, request: &TaskRequest) -> bool {
        !self.lock.locked
            && self.tasks_ui.data.work.accepts(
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
        if !self.is_logged_in || self.account_switch_in_flight || self.lock.locked {
            return;
        }
        let Some(request) = self.tasks_ui.data.begin(&self.user_uin, self.active_account_epoch) else { return; };
        if Tasks::moves_reminders(&job) { self.invalidate_note_reminder_reads(); }
        if !self.task_request_current(&request) {
            return;
        }
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::PersonalTask { request, job: job.clone() }).is_ok());
        self.tasks_ui.data.started(job, sent);
    }

    pub(super) fn tick_personal_tasks(&mut self) {
        if !self.is_logged_in || self.account_switch_in_flight || self.lock.locked {
            self.clear_task_images();
            self.tasks_ui.data.stop();
            return;
        }
        if self.tasks_ui.data.is_foreign(&self.user_uin, self.active_account_epoch) {
            self.close_tasks_for_identity_change();
            self.tasks_ui.data.enter_account(&self.user_uin, self.active_account_epoch);
        }
        if self.tasks_ui.data.detail.editor.is_none() {
            if let Some(editor) = self.tasks_ui.data.recovered(&self.user_uin, self.page == Page::Tasks) {
                self.install_task_editor(editor);
            }
        }
        if self.tasks_ui.data.cleans_up(&self.user_uin) {
            self.start_task_file_cleanup();
        } else if let Some(job) = self.tasks_ui.data.wanted_read() {
            self.send_task_job(job);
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
        let labels = &self.acct.profile.shared_labels;
        let labels = labels.ready.then_some(labels.catalog.as_slice());
        for effect in self.tasks_ui.data.came(&request.account, result, self.page == Page::Tasks, labels) {
            match effect {
                Effect::Toast(text) => self.show_toast(text),
                Effect::Created { text, account, id, revision } => self.show_toast_with_undo(text, super::UndoAction::DeleteTask { account, id, revision }),
                Effect::Open(editor) => self.install_task_editor(*editor),
                Effect::ClosePane => self.drop_task_pictures(),
                Effect::Send(job) => self.send_task_job(job),
            }
        }
    }

    /// Whether the Ctrl+J quick-add window is open.
    pub(super) fn task_capture_open(&self) -> bool {
        self.tasks_ui.data.quick.capture.is_some()
    }

    /// Close the Ctrl+J quick-add window (Esc through the overlay stack).
    pub(super) fn close_task_capture(&mut self) {
        self.tasks_ui.data.quick.capture = None;
    }

    pub(super) fn nav_open_tasks(&mut self) {
        if !self.flush_personal_note() {
            return;
        }
        self.page = Page::Tasks;
    }

    pub(super) fn render_personal_tasks(&mut self, root: &mut egui::Ui, pal: &ThemePalette) {
        let ctx = &root.ctx().clone();
        let mut actions = TaskActions::default();
        let now = chrono::Utc::now().timestamp_millis();
        let widths = self.settings.task_column_widths_by_uin.get(&self.user_uin);
        self.tasks_ui.data.view.use_widths(&self.user_uin, widths);
        self.render_task_editor(root, pal);
        let list_enabled = self.tasks_ui.data.detail.editor.is_none() || !controls::pane_modal(ctx);
        self.tasks_ui.data.count_quick(now);
        self.tasks_ui.nav_shown = self.tasks_ui.data.view.nav_open && root.available_rect_before_wrap().width() >= TASK_NAV_MIN_PAGE;
        if self.tasks_ui.nav_shown {
            egui::Panel::left(Id::unique(("tasks_nav", &self.user_uin)))
                .exact_size(TASK_NAV_WIDTH)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(pal.bg_sidebar).stroke(Stroke::new(1.0_f32, pal.border)).inner_margin(Margin::symmetric(10, 14)).stroke_inside())
                .show(root, |ui| {
                    ui.add_enabled_ui(!self.account_switch_in_flight && list_enabled, |ui| self.tasks_nav(ui, pal, now, &mut actions));
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(pal.bg_app).inner_margin(Margin::symmetric(20, 16)))
            .show(root, |ui| {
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
                                self.tasks_ui.data.view.page = 0;
                            }
                            match self.tasks_ui.data.view.page_view {
                                PageView::Calendar => self.tasks_calendar(ui, pal, now, &mut actions),
                                PageView::Board => self.tasks_board(ui, pal, now, &mut actions),
                                PageView::List => self.tasks_list(ui, pal, now, &mut actions),
                                PageView::Timeline => self.tasks_timeline(ui, pal, now, &mut actions),
                            }
                        },
                    );
                });
            });
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) && !self.tasks_ui.data.loading {
            actions.create = Some(TaskKind::Work);
        }
        let picked = !self.tasks_ui.data.picked().is_empty();
        if self.tasks_ui.data.view.page_view != PageView::Calendar && picked {
            self.task_bulk_bar(ctx, pal, &mut actions);
        }
        if list_enabled && self.tasks_ui.data.view.page_view == PageView::List {
            self.task_list_keys(ctx, &mut actions);
        }
        if let Some(id) = actions.pick {
            self.tasks_ui.data.view.toggle_picked(id);
        }
        if let Some(key) = actions.cursor_to {
            self.tasks_ui.data.view.cursor = Some(key);
        }
        let opens_editor = actions.quick.as_ref().is_some_and(|quick| quick.open);
        if (actions.create.is_some() || actions.edit.is_some() || actions.duplicate.is_some() || opens_editor) && self.tasks_ui.data.detail.editor.is_some() && !self.guard_task_editor(false) {
            if opens_editor { actions.quick = None; }
            actions.create = None;
            actions.edit = None;
            actions.duplicate = None;
        }
        if actions.copied {
            self.show_toast("Đã sao chép nội dung công việc.");
        }
        if actions.manage_labels {
            self.open_label_manager(false);
        }
        if let Some(ask) = actions.delete.take() {
            self.tasks_ui.data.ask_to_delete(Some(ask));
        }
        self.render_task_delete_confirm(ctx, pal);
        let change = actions.change.take().and_then(|job| {
            let (job, told) = self.tasks_ui.data.spare_open_task(job);
            if let Some(told) = told {
                self.show_toast(told);
            }
            job.and_then(|job| self.tasks_ui.data.ask_follow_ups(job))
        });
        self.render_follow_ask(ctx, pal);
        if let Some(text) = actions.send.take() {
            self.begin_send(text);
        }
        self.render_send_picker(ctx, pal);
        if let Some(id) = actions.fold {
            self.tasks_ui.data.view.toggle_folded(id);
        }
        if let Some(op) = actions.list_op.take() {
            self.send_task_job_or_say_busy(TaskJob::ListOp(op));
        }
        self.render_delete_list_confirm(ctx, pal);
        if actions.capture && self.tasks_ui.data.quick.capture.is_none() {
            self.tasks_ui.data.quick.capture = Some(Capture::new(None));
        }
        if actions.cleanup {
            self.start_task_file_cleanup();
        } else if let Some(kind) = actions.create {
            match PersonalTask::new(&self.user_uin, kind) {
                Ok(mut task) => {
                    task.content.list_id = self.tasks_ui.data.view.scope;
                    self.install_task_editor(crate::task_editor::TaskEditor::new(task));
                }
                Err(error) => self.tasks_ui.data.error = error.to_string(),
            }
        } else if let Some((id, opener)) = actions.edit {
            self.tasks_ui.opener = Some(opener);
            self.send_task_job(TaskJob::Open { id });
        } else if actions.reload {
            self.tasks_ui.data.reload();
        } else if let Some(quick) = actions.quick {
            if let Err(error) = self.save_quick_task(&quick) {
                self.tasks_ui.data.error = error;
            }
        } else if let Some(copy) = actions.duplicate {
            self.install_task_editor(crate::task_editor::TaskEditor::new(copy));
            self.show_toast("Đã tạo bản sao. Bấm Lưu để giữ.");
        } else if let Some(source) = actions.source {
            self.jump_to_task_source(&source);
        } else if let Some(job) = change.or(actions.retry) {
            self.send_task_job(job);
        }
        if self.tasks_ui.data.return_focus {
            self.tasks_ui.data.return_focus = false;
            if let Some(opener) = self.tasks_ui.opener.take() {
                ctx.memory_mut(|m| m.request_focus(opener));
            }
        }
    }

    /// Send `job`, or say that another one is running.
    fn send_task_job_or_say_busy(&mut self, job: TaskJob) {
        if self.tasks_ui.data.loading {
            self.show_toast(BUSY);
        } else {
            self.send_task_job(job);
        }
    }

    /// Store a task typed in one of the boxes; the text stays until the save succeeds.
    pub(super) fn save_quick_task(&mut self, line: &QuickLine) -> Result<(), String> {
        let job = self.tasks_ui.data.quick_job(line, &self.user_uin, &self.acct.profile.shared_labels.catalog)?;
        self.send_task_job(job);
        self.tasks_ui.data.quick_started(line)
    }

    /// Undo of a quick add from its toast: remove the task again.
    pub(super) fn undo_task_create(&mut self, account: &str, id: i64, revision: i64) {
        if account != self.user_uin {
            return;
        }
        if self.tasks_ui.data.detail.open_id() == Some(id) {
            self.show_toast("Công việc đang mở trong ngăn chi tiết. Đóng ngăn rồi xóa nếu cần.");
            return;
        }
        self.send_task_job(TaskJob::Delete { id, revision });
    }

    /// "Thêm công việc" row at the end of a group (or above the list when it is not grouped by
    /// deadline); once clicked, the Trello-style box: Enter adds and keeps it open, Shift+Enter
    /// or "Mở chi tiết" adds and opens the detail pane.
    fn task_quick_add(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, slot: QuickSlot, actions: &mut TaskActions) {
        let now = chrono::Local::now().naive_local();
        let group_date = slot.date(now.date());
        if self.tasks_ui.data.quick.slot != Some(slot) {
            let response = ui.add(egui::Button::new(RichText::new(format!("{} Thêm công việc", lucide::PLUS)).role(TextRole::Label).color(pal.text_secondary)).frame(false))
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                self.tasks_ui.data.quick.open(slot);
            }
            return;
        }
        let enabled = !self.tasks_ui.data.loading;
        let id = Id::unique(("task_quick_add", &self.user_uin, slot.key()));
        let focused = ui.memory(|memory| memory.has_focus(id));
        let mut submit = None;
        let mut cancel = false;
        egui::Frame::new()
            .fill(pal.bg_elevated)
            .stroke(Stroke::new(1.0_f32, if focused { pal.primary } else { pal.border }))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 8))
            .stroke_inside()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                let response = ui
                    .add_enabled(
                        enabled,
                        egui::TextEdit::singleline(&mut self.tasks_ui.data.quick.text)
                            .id(id)
                            .frame(PLAIN_TEXT_FRAME)
                            .hint_text("Nhập tiêu đề… vd: Gọi khách mai 9h #khách !cao")
                            .desired_width(ui.available_width()),
                    )
                    .named("Tiêu đề công việc mới");
                if self.tasks_ui.data.quick.refocus && enabled {
                    self.tasks_ui.data.quick.refocus = false;
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = Some(ui.input(|input| input.modifiers.shift));
                }
                // egui takes the focus away on Escape before the field is drawn.
                if (response.has_focus() || response.lost_focus()) && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
                let text = self.tasks_ui.data.quick.text.trim().to_owned();
                quick_preview(ui, pal, &self.acct.profile.shared_labels.catalog, &text, group_date, now, &mut self.tasks_ui.data.quick.when_off);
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
            self.tasks_ui.data.quick.close();
            return;
        }
        if let Some(open) = submit.filter(|_| !self.tasks_ui.data.quick.text.trim().is_empty()) {
            actions.quick = Some(self.tasks_ui.data.quick.line(slot, self.tasks_ui.data.view.scope, open, now.date()));
        }
    }

    /// Left column: "Công việc" with collapse and "+" (Ctrl+J), "Việc của tôi" entries with
    /// counts, and "Quản lý phân loại" at the bottom.
    fn tasks_nav(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, _now: i64, actions: &mut TaskActions) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Công việc").font(role_font_weighted(TextRole::Title, Weight::SemiBold)).color(pal.text_primary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if controls::icon_button(ui, pal, lucide::CHEVRON_LEFT, "Thu gọn cột", true).clicked() {
                    self.tasks_ui.data.view.nav_open = false;
                }
                if controls::icon_button(ui, pal, lucide::PLUS, "Thêm nhanh công việc (Ctrl+J)", !self.tasks_ui.data.loading).clicked() {
                    actions.capture = true;
                }
            });
        });
        ui.add_space(10.0);
        nav_heading(ui, pal, "Việc của tôi");
        let icons = [lucide::LIST_CHECKS, lucide::SUN, lucide::CALENDAR, lucide::CLOCK, lucide::MESSAGE_SQUARE, lucide::CIRCLE_DOT, lucide::CHECK_CHECK];
        for (((view, name), count), icon) in QuickView::ALL.into_iter().zip(self.tasks_ui.data.view.counts).zip(icons) {
            let selected = self.tasks_ui.data.view.scope.is_none() && self.tasks_ui.data.view.quick == view;
            let shown_count = (view != QuickView::Done).then_some(count);
            let item = controls::NavItem { mark: controls::NavMark::Icon(icon), text: name, count: shown_count, alert: view == QuickView::Overdue };
            if controls::nav_item(ui, pal, &item, selected).clicked() && !selected {
                self.tasks_ui.data.view.open_quick(view);
            }
        }
        ui.add_space(12.0);
        self.nav_lists(ui, pal, actions);
        self.nav_views(ui, pal, actions);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let item = controls::NavItem { mark: controls::NavMark::Icon(lucide::TAG), text: "Quản lý phân loại", count: None, alert: false };
            if controls::nav_item(ui, pal, &item, false).clicked() {
                actions.manage_labels = true;
            }
        });
    }

    /// "Danh sách công việc" in the left column: each list with its color and open-task count,
    /// a right-click menu (Đổi tên, Màu, Lưu trữ, Xóa), "+" for a new list and the archived ones.
    fn nav_lists(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        ui.horizontal(|ui| {
            nav_heading(ui, pal, "Danh sách công việc");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let enabled = self.tasks_ui.data.catalog_loaded && !self.tasks_ui.data.loading;
                if controls::icon_button(ui, pal, lucide::PLUS, "Danh sách mới", enabled).clicked() {
                    self.tasks_ui.data.view.list_name = Some((None, String::new()));
                }
            });
        });
        if let Some((None, text)) = self.tasks_ui.data.view.list_name.as_mut() {
            if let Some(done) = name_box(ui, text, "Tên danh sách, vd: Dự án Minh An", Id::unique("task_list_new")) {
                let color = self.tasks_ui.data.next_list_color();
                actions.list_op = done.map(|name| ListOp::CreateList { name, color });
                if actions.list_op.is_none() {
                    self.tasks_ui.data.view.list_name = None;
                }
            }
        }
        if self.tasks_ui.data.catalog_loaded && self.tasks_ui.data.lists.iter().all(|list| list.archived) && self.tasks_ui.data.view.list_name.is_none() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Gom công việc theo dự án hoặc khách hàng.").role(TextRole::Caption).color(pal.text_muted));
            });
        }
        let lists: Vec<TaskList> = self.tasks_ui.data.lists.iter().filter(|list| !list.archived || self.tasks_ui.data.view.show_archived).cloned().collect();
        let archived = self.tasks_ui.data.lists.iter().filter(|list| list.archived).count();
        for list in lists.iter().filter(|list| !list.archived) {
            self.nav_list_row(ui, pal, list, self.tasks_ui.data.list_count(list.id), actions);
        }
        if archived > 0 {
            let text = format!("Đã lưu trữ ({archived})");
            let icon = if self.tasks_ui.data.view.show_archived { lucide::CHEVRON_DOWN } else { lucide::ARCHIVE };
            let item = controls::NavItem { mark: controls::NavMark::Icon(icon), text: &text, count: None, alert: false };
            if controls::nav_item(ui, pal, &item, false).clicked() {
                self.tasks_ui.data.view.show_archived = !self.tasks_ui.data.view.show_archived;
            }
            for list in lists.iter().filter(|list| list.archived) {
                self.nav_list_row(ui, pal, list, self.tasks_ui.data.list_count(list.id), actions);
            }
        }
    }

    /// One list of the left column, or its rename box.
    fn nav_list_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, list: &TaskList, count: usize, actions: &mut TaskActions) {
        if let Some((Some(_), text)) = self.tasks_ui.data.view.list_name.as_mut().filter(|(editing, _)| *editing == Some(list.id)) {
            if let Some(done) = name_box(ui, text, "Tên danh sách", Id::unique(("task_list_rename", list.id))) {
                actions.list_op = done.map(|name| ListOp::RenameList { id: list.id, name });
                if actions.list_op.is_none() {
                    self.tasks_ui.data.view.list_name = None;
                }
            }
            return;
        }
        let selected = self.tasks_ui.data.view.scope == Some(list.id);
        let item = controls::NavItem { mark: controls::NavMark::Dot(rgb(list.color)), text: &list.name, count: Some(count), alert: false };
        let response = controls::nav_item(ui, pal, &item, selected);
        if response.clicked() && !selected {
            self.tasks_ui.data.open_task_list(list.id);
        }
        let enabled = !self.tasks_ui.data.loading;
        response.context_menu(|ui| {
            ui.set_width(200.0);
            if controls::menu_item(ui, pal, Some(lucide::PENCIL), "Đổi tên", None, enabled, false).clicked() {
                self.tasks_ui.data.view.list_name = Some((Some(list.id), list.name.clone()));
                ui.close();
            }
            ui.menu_button("Màu", |ui| {
                for (position, color) in crate::task_lists::LIST_COLORS.iter().enumerate() {
                    let item = controls::NavItem { mark: controls::NavMark::Dot(rgb(*color)), text: words::LIST_COLOR_NAMES[position], count: None, alert: false };
                    if controls::nav_item(ui, pal, &item, list.color == *color).clicked() {
                        actions.list_op = Some(ListOp::ColorList { id: list.id, color: *color });
                        ui.close();
                    }
                }
            });
            let (icon, name) = if list.archived { (lucide::ARCHIVE, "Bỏ lưu trữ") } else { (lucide::ARCHIVE, "Lưu trữ danh sách") };
            if controls::menu_item(ui, pal, Some(icon), name, None, enabled, false).clicked() {
                actions.list_op = Some(ListOp::ArchiveList { id: list.id, archived: !list.archived });
                ui.close();
            }
            ui.separator();
            if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa danh sách…", None, enabled, true).clicked() {
                self.tasks_ui.data.view.delete_list = Some(list.id);
                ui.close();
            }
        });
    }

    /// "Xóa danh sách?": its tasks move back to "Việc của tôi"; none is deleted.
    fn render_delete_list_confirm(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(id) = self.tasks_ui.data.view.delete_list else {
            return;
        };
        let Some((title, body)) = self.tasks_ui.data.delete_list_question(id) else {
            self.tasks_ui.data.view.delete_list = None;
            return;
        };
        let spec = controls::Confirm { title: &title, body: &body, confirm: "Xóa danh sách", cancel: "Hủy", danger: true, enabled: !self.tasks_ui.data.loading, alternate: None };
        match controls::confirm_dialog(ctx, pal, Id::unique(("task_list_delete", id)), &spec) {
            Some(true) => {
                self.tasks_ui.data.view.delete_list = None;
                self.send_task_job(TaskJob::ListOp(ListOp::DeleteList { id, move_to: None }));
            }
            Some(false) => self.tasks_ui.data.view.delete_list = None,
            None => {}
        }
    }

    /// Title and item count, then (right to left) the split "Tạo ▾" button and the view switch.
    fn tasks_header(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let wide = ui.available_width() >= HEADER_ONE_ROW;
        ui.horizontal(|ui| {
            if !self.tasks_ui.data.view.nav_open
                && controls::icon_button(ui, pal, lucide::LIST, "Mở cột Việc của tôi", true).clicked()
            {
                self.tasks_ui.data.view.nav_open = true;
            }
            let title = self.tasks_ui.data.heading();
            let list = self.tasks_ui.data.open_list();
            if let Some(list) = list {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 20.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 6.0, rgb(list.color));
            }
            ui.label(RichText::new(title).font(role_font_weighted(TextRole::Heading, Weight::SemiBold)));
            if self.tasks_ui.data.loaded {
                ui.label(RichText::new(self.tasks_ui.data.view_summary(chrono::Utc::now().timestamp_millis())).role(TextRole::Label).color(pal.text_muted));
            }
            if self.tasks_ui.data.loading {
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
        let enabled = !self.tasks_ui.data.loading;
        let (create, menu) = controls::split_button(ui, pal, "Tạo", enabled, |ui| {
            if controls::menu_item(ui, pal, Some(lucide::SQUARE_CHECK), "Công việc", Some("Ctrl+N"), true, false).clicked() {
                actions.create = Some(TaskKind::Work);
                egui::Popup::close_all(ui.ctx());
            }
            if controls::menu_item(ui, pal, Some(lucide::CALENDAR_CLOCK), "Lịch hẹn", None, true, false).clicked() {
                actions.create = Some(TaskKind::Appointment);
                egui::Popup::close_all(ui.ctx());
            }
            if self.tasks_ui.data.view.scope.is_some() && controls::menu_item(ui, pal, Some(lucide::LIST), "Mục mới", None, true, false).clicked() {
                self.tasks_ui.data.view.section_name = Some((None, String::new()));
                egui::Popup::close_all(ui.ctx());
            }
            ui.separator();
            if controls::menu_item(ui, pal, Some(lucide::REFRESH), "Tải lại danh sách", None, true, false).clicked() {
                actions.reload = true;
                egui::Popup::close_all(ui.ctx());
            }
        });
        let _ = menu;
        if create.on_hover_text("Tạo công việc (Ctrl+N)").clicked() {
            actions.create = Some(TaskKind::Work);
        }
        if actions.create.is_some() {
            self.tasks_ui.opener = Some(Id::unique("task_create_button"));
        }
        let now = chrono::Utc::now().timestamp_millis();
        if controls::icon_button(ui, pal, lucide::SEND, "Gửi tóm tắt vào hội thoại · điền sẵn vào ô soạn tin, không tự gửi", self.tasks_ui.data.loaded).clicked() {
            actions.send = Some(self.tasks_ui.data.summary_message(now));
        }
        if controls::segmented(ui, pal, &mut self.tasks_ui.data.view.page_view, &PageView::ALL) {
            self.tasks_ui.data.view.cursor = None;
        }
    }

    fn tasks_notices(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let pending = self.tasks_ui.data.files.to_clean(&self.user_uin).is_some();
        if let Some(text) = self.tasks_ui.data.files.cleanup_notice(&self.user_uin) {
            let enabled = !self.tasks_ui.data.loading && self.tasks_ui.data.detail.editor.is_none();
            let clicked = ui
                .add_enabled_ui(enabled, |ui| controls::notice(ui, pal, controls::Tone::Warning, text, pending.then_some("Thử dọn tệp lại")))
                .inner;
            actions.cleanup |= clicked;
        }
        if !self.tasks_ui.data.error.is_empty() {
            let action = self.tasks_ui.data.retry.is_some().then_some("Thử lại");
            let clicked = ui
                .add_enabled_ui(!self.tasks_ui.data.loading, |ui| controls::notice(ui, pal, controls::Tone::Danger, &self.tasks_ui.data.error, action))
                .inner;
            if clicked {
                actions.retry = self.tasks_ui.data.retry.clone();
            }
        }
    }

    /// Search plus one "Bộ lọc" button whose popover holds every filter; the button shows how
    /// many filters are on. Returns true when a filter changed.
    fn tasks_toolbar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64) -> bool {
        let mut changed = false;
        let shown = crate::task_work::visible_indices(&self.tasks_ui.data.tasks, &self.tasks_ui.data.view.filter, None, now, &chrono::Local).len();
        let focus_search = std::mem::take(&mut self.tasks_ui.data.view.focus_search);
        let list_view = self.tasks_ui.data.view.page_view == PageView::List;
        let active = self.tasks_ui.data.view.active_filters();
        let locked = self.locked_threads();
        let view = &mut self.tasks_ui.data.view;
        let (grouping, sort, filter, thread_query) = (&mut view.grouping, &mut view.sort, &mut view.filter, &mut view.thread_query);
        let columns = &mut view.columns;
        let catalog = &self.acct.profile.shared_labels.catalog;
        let threads = &self.acct.thread_data.threads;
        ui.horizontal_wrapped(|ui| {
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
                    let (open, closed) = (words::OPEN_STATES, words::CLOSED_STATES);
                    changed |= filter_group(ui, pal, &mut filter.states, &open, "Chưa xong");
                    for state in open {
                        changed |= filter_toggle(ui, pal, &mut filter.states, state, state_name(state), None);
                    }
                    changed |= filter_group(ui, pal, &mut filter.states, &closed, "Đã xong");
                });
                filter_heading(ui, pal, "Ưu tiên");
                ui.horizontal_wrapped(|ui| {
                    for priority in words::PRIORITIES {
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
                let query = crate::vn_search::NameQuery::new(thread_query);
                egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let check = |selected: bool| Some(if selected { lucide::CHECK } else { "" });
                    if controls::menu_item(ui, pal, check(filter.thread_id.is_none()), "Mọi hội thoại", None, true, false).clicked() && filter.thread_id.is_some() {
                        filter.thread_id = None;
                        changed = true;
                    }
                    for thread in threads.iter().filter(|thread| !locked.contains(&thread.id) && query.matches(&thread.name)).take(48) {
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
                            egui::Popup::close_all(ui.ctx());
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
                            egui::Popup::close_all(ui.ctx());
                        }
                    }
                });
                controls::chip_menu(ui, pal, "Cột", 0, |ui| {
                    ui.set_width(200.0);
                    ui.label(RichText::new("Cột Tên công việc luôn hiện. Cửa sổ hẹp tự ẩn bớt cột.").role(TextRole::Caption).color(pal.text_muted));
                    for (column, name) in TaskColumn::ALL {
                        let on = columns.get(column);
                        if controls::menu_item(ui, pal, Some(if on { lucide::CHECK } else { "" }), name, None, true, false).clicked() {
                            columns.set(column, !on);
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
        let date = self.tasks_ui.data.view.date_only.then_some(self.tasks_ui.data.view.selected);
        let scope = self.tasks_ui.data.view.scope;
        let grouping = self.tasks_ui.data.view.effective_grouping();
        if !self.tasks_ui.nav_shown && scope.is_none() {
            ui.horizontal_wrapped(|ui| {
                for ((view, name), count) in QuickView::ALL.into_iter().zip(self.tasks_ui.data.view.counts) {
                    if view != QuickView::All && count == 0 && self.tasks_ui.data.view.quick != view {
                        continue;
                    }
                    if controls::filter_chip(ui, pal, self.tasks_ui.data.view.quick == view, &format!("{name} {count}"), None).clicked() {
                        self.tasks_ui.data.view.quick = view;
                        self.tasks_ui.data.view.page = 0;
                    }
                }
            });
        }
        let quick = self.tasks_ui.data.view.effective_quick();
        let page = match self.tasks_ui.data.list_rows(&self.acct.profile.shared_labels.catalog, &self.acct.thread_data.threads, now) {
            Ok(page) => page,
            Err(error) => {
                controls::notice(ui, pal, controls::Tone::Danger, &error, None);
                ListRows::default()
            }
        };
        let (rows, done_count, done_open) = (&page.rows, page.done_count, page.done_open);
        let by_section = page.sections.is_some();
        let range = if by_section { 0..rows.len() } else { note_board::page_range(&mut self.tasks_ui.data.view.page, rows.len()) };
        if rows.len() > note_board::PAGE_SIZE && !by_section {
            let page = &mut self.tasks_ui.data.view.page;
            match controls::pager(ui, pal, range.start, range.end, rows.len()) {
                -1 => *page = page.saturating_sub(1),
                1 => *page = page.saturating_add(1),
                _ => {}
            }
        }
        self.tasks_ui.data.view.visible_keys = page.keys(&self.tasks_ui.data.tasks, range.clone(), &self.tasks_ui.data.view);
        if self.tasks_ui.data.view.cursor.is_some_and(|cursor| !self.tasks_ui.data.view.visible_keys.contains(&cursor)) {
            self.tasks_ui.data.view.cursor = None;
        }
        let by_deadline = grouping == TaskGrouping::Deadline;
        let today_missing = by_deadline
            && matches!(quick, QuickView::All | QuickView::Today)
            && range.start == 0
            && !rows.iter().any(|row| row.key.group == Some(TaskGroup::Today));
        let last_page = range.end == rows.len();
        if let Some(columns) = table_columns(self.tasks_ui.data.view.columns, ui.available_width()) {
            if let Some((column, width, done)) = table_header(ui, pal, columns, self.tasks_ui.data.view.picked.is_empty()) {
                self.tasks_ui.data.view.columns.set_width(column, width);
                if done && crate::account_manager::is_safe_uin(&self.user_uin) {
                    self.settings.task_column_widths_by_uin.insert(self.user_uin.clone(), self.tasks_ui.data.view.columns.widths.to_vec());
                    self.settings.save();
                }
            }
        }
        egui::ScrollArea::vertical()
            .id_salt(("task_list", self.tasks_ui.data.view.page, date, scope))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if by_section {
                    self.section_groups(ui, pal, &page, actions);
                } else {
                    if !by_deadline && range.start == 0 && self.tasks_ui.data.loaded {
                        self.task_quick_add(ui, pal, QuickSlot::Group(None), actions);
                        ui.add_space(4.0);
                    }
                    if today_missing && self.tasks_ui.data.loaded {
                        let overdue = rows.iter().take_while(|row| row.key.group == Some(TaskGroup::Overdue)).count().min(range.len());
                        self.task_group(ui, pal, &page, range.start..range.start + overdue, actions);
                        let today = GroupKey { rank: TaskGroup::Today as i64, name: TaskGroup::Today.name().into(), group: Some(TaskGroup::Today), color: None, section: None };
                        group_header(ui, pal, &today, 0, None);
                        self.task_quick_add(ui, pal, QuickSlot::Group(Some(TaskGroup::Today)), actions);
                        self.task_group(ui, pal, &page, range.start + overdue..range.end, actions);
                    } else {
                        self.task_group(ui, pal, &page, range.clone(), actions);
                    }
                }
                if !done_open && done_count > 0 && last_page {
                    let done = GroupKey { rank: i64::MAX, name: TaskGroup::Done.name().into(), group: Some(TaskGroup::Done), color: None, section: None };
                    if group_header(ui, pal, &done, done_count, Some(false)) {
                        self.tasks_ui.data.view.done_open = true;
                    }
                }
                if rows.is_empty() && done_count == 0 && self.tasks_ui.data.loaded && !by_section {
                    let hint = if scope.is_some() { "Danh sách chưa có công việc. Thêm ở ô phía trên." } else { "Thử bỏ bộ lọc hoặc thêm công việc ở nhóm Hôm nay." };
                    controls::empty_state(ui, pal, lucide::CHECK_CHECK, "Không có công việc phù hợp", hint);
                }
            });
        self.tasks_ui.data.view.scroll_cursor = false;
    }

    /// Rows `range` of one page, a header before each group and, when grouped by deadline,
    /// "Thêm công việc" after it (not after "Quá hạn" or "Đã xong").
    fn task_group(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, page: &ListRows, range: std::ops::Range<usize>, actions: &mut TaskActions) {
        let by_deadline = self.tasks_ui.data.view.effective_grouping() == TaskGrouping::Deadline;
        let rows = &page.rows[range];
        let mut previous: Option<&GroupKey> = None;
        for (position, row) in rows.iter().enumerate() {
            if previous != Some(&row.key) {
                let count = page.rows.iter().filter(|other| other.key == row.key).count();
                let collapsible = (row.key.group == Some(TaskGroup::Done)).then_some(true);
                if group_header(ui, pal, &row.key, count, collapsible) {
                    self.tasks_ui.data.view.done_open = false;
                }
                previous = Some(&row.key);
            }
            self.task_row_with_subtasks(ui, pal, page, row, actions);
            let last_of_group = rows.get(position + 1).is_none_or(|next| next.key != row.key);
            if by_deadline && last_of_group {
                if let Some(group) = row.key.group.filter(|group| group.takes_quick_add()) {
                    self.task_quick_add(ui, pal, QuickSlot::Group(Some(group)), actions);
                    ui.add_space(6.0);
                }
            }
        }
    }

    /// The open list grouped by section: "Chưa xếp mục" (when it has rows), every section in
    /// order (empty ones too) with its menu and "Thêm công việc", then "+ Thêm mục".
    fn section_groups(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, page: &ListRows, actions: &mut TaskActions) {
        let sections = page.sections.as_deref().unwrap_or_default();
        let open = |row: &&TaskRow| !row.is_done();
        let loose: Vec<usize> = page.rows.iter().enumerate().filter(|(_, row)| open(row) && row.key.section.is_none()).map(|(at, _)| at).collect();
        if !loose.is_empty() || sections.is_empty() {
            let block = ui.vertical(|ui| {
                let key = GroupKey { rank: 0, name: "Chưa xếp mục".into(), group: None, color: None, section: None };
                group_header(ui, pal, &key, loose.len(), None);
                for at in loose {
                    self.task_row_with_subtasks(ui, pal, page, &page.rows[at], actions);
                }
                self.task_quick_add(ui, pal, QuickSlot::Section(None), actions);
            });
            section_drop(ui, pal, block.response.rect, None, actions);
        }
        for (id, name) in sections {
            let members: Vec<usize> = page.rows.iter().enumerate().filter(|(_, row)| open(row) && row.key.section == Some(*id)).map(|(at, _)| at).collect();
            ui.add_space(6.0);
            let block = ui.vertical(|ui| {
                self.section_header(ui, pal, *id, name, members.len(), actions);
                for at in members {
                    self.task_row_with_subtasks(ui, pal, page, &page.rows[at], actions);
                }
                self.task_quick_add(ui, pal, QuickSlot::Section(Some(*id)), actions);
            });
            section_drop(ui, pal, block.response.rect, Some(*id), actions);
        }
        ui.add_space(8.0);
        self.new_section_box(ui, pal, actions);
        let done: Vec<usize> = page.rows.iter().enumerate().filter(|(_, row)| row.is_done()).map(|(at, _)| at).collect();
        if !done.is_empty() {
            let key = GroupKey { rank: i64::MAX, name: TaskGroup::Done.name().into(), group: Some(TaskGroup::Done), color: None, section: None };
            if group_header(ui, pal, &key, done.len(), Some(true)) {
                self.tasks_ui.data.view.done_open = false;
            }
            for at in done {
                self.task_row_with_subtasks(ui, pal, page, &page.rows[at], actions);
            }
        }
    }

    /// Header of one section: name and count, or its rename box, and "⋯" (Đổi tên, Xóa mục).
    fn section_header(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, id: i64, name: &str, count: usize, actions: &mut TaskActions) {
        if let Some((Some(editing), text)) = self.tasks_ui.data.view.section_name.as_mut().filter(|(editing, _)| *editing == Some(id)) {
            let editing = *editing;
            if let Some(done) = name_box(ui, text, "Tên mục", Id::unique(("section_rename", editing))) {
                actions.list_op = done.map(|name| ListOp::RenameSection { id: editing, name });
                if actions.list_op.is_none() {
                    self.tasks_ui.data.view.section_name = None;
                }
            }
            return;
        }
        ui.horizontal(|ui| {
            let key = GroupKey { rank: 1, name: name.to_owned(), group: None, color: None, section: Some(id) };
            group_header(ui, pal, &key, count, None);
            let menu = controls::icon_popover(ui, pal, lucide::ELLIPSIS, &format!("Thao tác với mục {name}"), false, !self.tasks_ui.data.loading, |ui| {
                ui.set_min_width(180.0);
                if controls::menu_item(ui, pal, Some(lucide::PENCIL), "Đổi tên mục", None, true, false).clicked() {
                    self.tasks_ui.data.view.section_name = Some((Some(id), name.to_owned()));
                    egui::Popup::close_all(ui.ctx());
                }
                if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa mục", None, true, true)
                    .on_hover_text("Công việc trong mục được giữ lại trong danh sách.")
                    .clicked()
                {
                    actions.list_op = Some(ListOp::DeleteSection { id });
                    egui::Popup::close_all(ui.ctx());
                }
            });
            let _ = menu;
        });
    }

    /// "+ Thêm mục" at the end of the open list, and its name box once clicked.
    fn new_section_box(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, actions: &mut TaskActions) {
        let Some(list) = self.tasks_ui.data.view.scope else {
            return;
        };
        match self.tasks_ui.data.view.section_name.as_mut() {
            Some((None, text)) => {
                if let Some(done) = name_box(ui, text, "Tên mục mới, vd: Thanh toán", Id::unique(("section_new", list))) {
                    actions.list_op = done.map(|name| ListOp::CreateSection { list, name });
                    if actions.list_op.is_none() {
                        self.tasks_ui.data.view.section_name = None;
                    }
                }
            }
            _ => {
                if controls::text_button(ui, pal, Some(lucide::PLUS), "Thêm mục", !self.tasks_ui.data.loading).clicked() {
                    self.tasks_ui.data.view.section_name = Some((None, String::new()));
                }
            }
        }
    }

    /// One row, then its subtasks (indented) unless folded.
    fn task_row_with_subtasks(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, page: &ListRows, row: &TaskRow, actions: &mut TaskActions) {
        let tasks = &self.tasks_ui.data.tasks;
        let series = &tasks[row.shown.index];
        let kids = series.id.and_then(|id| page.children.get(&id));
        let progress = series.id.and_then(|id| task_rows::subtask_progress(tasks, id));
        let folded = series.id.is_some_and(|id| self.tasks_ui.data.view.folded.contains(&id));
        let parent = series.content.parent_id.filter(|_| !page.nest).and_then(|parent| tasks.iter().find(|task| task.id == Some(parent)));
        let mut env = self.row_env(pal, true);
        env.columns = table_columns(self.tasks_ui.data.view.columns, ui.available_width());
        let family = RowFamily { subtasks: progress, parent_title: parent.map(|parent| parent.content.title.as_str()) };
        env.shape = RowShape { depth: 0, nest: page.nest, family, folded, draggable: page.sections.is_some() };
        task_row(ui, &env, series, actions, row.shown.at, row.shown.deadline);
        if folded {
            return;
        }
        for kid in kids.into_iter().flatten() {
            let mut env = self.row_env(pal, true);
            env.columns = table_columns(self.tasks_ui.data.view.columns, ui.available_width() - SUBTASK_INDENT);
            env.shape = RowShape { depth: 1, nest: true, ..RowShape::default() };
            task_row(ui, &env, &tasks[kid.shown.index], actions, kid.shown.at, kid.shown.deadline);
        }
    }

    /// Inputs every row shares; `pickable` rows show the bulk-selection box.
    fn row_env<'a>(&'a self, pal: &'a ThemePalette, pickable: bool) -> RowEnv<'a> {
        RowEnv {
            pal,
            labels: &self.acct.profile.shared_labels.catalog,
            loading: self.tasks_ui.data.loading,
            open_id: self.tasks_ui.data.detail.open_id(),
            picked: &self.tasks_ui.data.view.picked,
            pickable,
            cursor: self.tasks_ui.data.view.cursor,
            scroll_cursor: self.tasks_ui.data.view.scroll_cursor,
            columns: None,
            shape: RowShape::default(),
            tasks: &self.tasks_ui.data.tasks,
        }
    }

    /// Board by state: one column per state; dragging a card to another column changes its state.
    fn tasks_board(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        const GAP: f32 = 10.0;
        const DONE_LIMIT: usize = 50;
        let tasks = &self.tasks_ui.data.tasks;
        let columns = task_rows::board(tasks, &self.tasks_ui.data.view, now);
        ui.label(RichText::new("Kéo thẻ sang cột khác để đổi trạng thái. Việc lặp lại hoàn thành theo từng kỳ ở Danh sách.").role(TextRole::Caption).color(pal.text_muted));
        let env = self.row_env(pal, false);
        let width = ui.available_width();
        let column_width = ((width - GAP * 3.0) / 4.0).max(220.0);
        let height = ui.available_height().max(240.0);
        let dragging = egui::DragAndDrop::has_payload_of_type::<CardDrag>(ui.ctx());
        egui::ScrollArea::horizontal().id_salt("task_board").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (state, name, column) in &columns {
                    let state = *state;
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
                        for card in column.iter().take(limit) {
                            board_card(ui, &env, card, actions);
                        }
                        if column.len() > limit {
                            ui.label(RichText::new(format!("+{} mục cũ hơn. Dùng Danh sách để xem hết.", column.len() - limit)).role(TextRole::Caption).color(pal.text_muted));
                        }
                    });
                    if target && ui.input(|input| input.pointer.any_released()) {
                        if let Some(card) = egui::DragAndDrop::take_payload::<CardDrag>(ui.ctx()) {
                            if card.state != state {
                                actions.patch(vec![(card.id, card.revision)], TaskPatch::State(state));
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
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) || self.tasks_ui.data.quick.capture.is_some() {
            return;
        }
        let picked = !self.tasks_ui.data.view.picked.is_empty();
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
        let opener = Id::unique("task_list_keyboard");
        if up || down {
            if let Some(next) = board::step(&self.tasks_ui.data.view.visible_keys, self.tasks_ui.data.view.cursor.as_ref(), if up { -1 } else { 1 }) {
                self.tasks_ui.data.view.cursor = Some(next);
                self.tasks_ui.data.view.scroll_cursor = true;
                let follow = self.tasks_ui.data.detail.editor.as_ref().is_some_and(|editor| !editor.dirty() && editor.task.id.is_some() && editor.task.id != Some(next.id));
                if follow && actions.edit.is_none() && !self.tasks_ui.data.loading {
                    actions.edit = Some((next.id, opener));
                }
            }
        }
        if enter {
            if let Some(cursor) = self.tasks_ui.data.view.cursor {
                actions.edit = Some((cursor.id, opener));
            }
        }
        if complete {
            if let Some(cursor) = self.tasks_ui.data.view.cursor {
                if let Some(series) = self.tasks_ui.data.tasks.iter().find(|task| task.id == Some(cursor.id)) {
                    let shown = cursor.at.and_then(|at| crate::task_calendar::project(series, at).ok());
                    let done = shown.as_ref().unwrap_or(series).content.state == TaskState::Completed;
                    actions.change = completion_job(series, cursor.at, !done);
                }
            }
        }
        if slash {
            self.tasks_ui.data.view.focus_search = true;
        }
        if escape {
            self.tasks_ui.data.view.picked.clear();
        }
    }

    /// Floating bar while tasks are ticked: complete, priority, deadline, label, cancel.
    fn task_bulk_bar(&mut self, ctx: &egui::Context, pal: &ThemePalette, actions: &mut TaskActions) {
        let targets: Vec<(i64, i64)> = self.tasks_ui.data.picked().iter().filter_map(|task| task.id.map(|id| (id, task.revision))).collect();
        let enabled = !self.tasks_ui.data.loading;
        let today = chrono::Local::now().date_naive();
        let mut patch = None;
        let mut delete = false;
        let mut clear = false;
        let mut pick_page = false;
        let catalog = &self.acct.profile.shared_labels.catalog;
        egui::Area::new(Id::unique("task_bulk_bar"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -20.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(pal.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(12, 8))
                    .stroke_inside()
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
                                for priority in words::PRIORITIES {
                                    if controls::menu_item(ui, pal, None, priority_name(priority), None, enabled, false).clicked() {
                                        patch = Some(TaskPatch::Priority(priority));
                                        egui::Popup::close_all(ui.ctx());
                                    }
                                }
                            });
                            controls::chip_menu(ui, pal, "Hạn", 0, |ui| {
                                for (name, day) in due_presets(today) {
                                    if controls::menu_item(ui, pal, None, name, None, enabled, false).clicked() {
                                        patch = Some(TaskPatch::Due(day));
                                        egui::Popup::close_all(ui.ctx());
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
                                        egui::Popup::close_all(ui.ctx());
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
            self.tasks_ui.data.view.picked.clear();
        }
        if pick_page {
            self.tasks_ui.data.view.picked.extend(self.tasks_ui.data.view.visible_keys.iter().map(|key| key.id));
        }
        if delete {
            let picked: Vec<PersonalTask> = self.tasks_ui.data.picked().into_iter().cloned().collect();
            actions.delete = DeleteAsk::new(&picked.iter().collect::<Vec<_>>(), &self.tasks_ui.data.tasks);
        }
        if let Some(patch) = patch {
            actions.patch(targets, patch);
        }
    }

    /// The dialog of [`FollowAsk`]: only this task, this task and the others, or neither.
    fn render_follow_ask(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(texts) = self.tasks_ui.data.follow_ask.as_ref().map(FollowAsk::texts) else { return; };
        let spec = controls::Confirm { title: &texts.title, body: &texts.body, confirm: texts.only, cancel: "Hủy", danger: false, enabled: !self.tasks_ui.data.loading, alternate: Some(texts.all) };
        let Some(choice) = controls::dialog(ctx, pal, Id::unique("task_follow_ask"), &spec) else { return; };
        let choice = match choice {
            controls::DialogChoice::Cancel => FollowChoice::Neither,
            controls::DialogChoice::Confirm => FollowChoice::Only,
            controls::DialogChoice::Alternate => FollowChoice::All,
        };
        if let Some(job) = self.tasks_ui.data.answer_follow_up(choice) {
            self.send_task_job_or_say_busy(job);
        }
    }

    /// "Xóa công việc?" for the targets in `confirm_delete`; the editor and the list share it.
    pub(super) fn render_task_delete_confirm(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(ask) = self.tasks_ui.data.confirm_delete.clone() else { return; };
        let title = ask.title();
        let spec = controls::Confirm { title, body: &ask.body, confirm: "Xóa", cancel: "Hủy", danger: true, enabled: !self.tasks_ui.data.loading, alternate: None };
        match controls::confirm_dialog(ctx, pal, Id::unique(("task_delete", ask.targets.first().copied())), &spec) {
            Some(true) => {
                self.tasks_ui.data.confirm_delete = None;
                self.send_task_job(TaskJob::Remove { targets: ask.targets });
            }
            Some(false) => self.tasks_ui.data.confirm_delete = None,
            None => {}
        }
    }

    /// Ctrl+J from anywhere: open (or close) the quick-add box. The conversation open in the
    /// chat, when it is not hidden, is offered as the task's related conversation.
    pub(in crate::gui) fn handle_task_capture_shortcut(&mut self, ctx: &egui::Context) {
        if self.lock.locked || !self.is_logged_in || self.account_switch_in_flight || self.ime_active {
            return;
        }
        if !ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::J)) {
            return;
        }
        if self.tasks_ui.data.quick.capture.take().is_some() {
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
        self.tasks_ui.data.quick.capture = Some(Capture::new(thread));
    }

    /// The Ctrl+J box: one line read the same way as the list's composer. Enter adds and
    /// closes, Shift+Enter adds and keeps it open, Esc closes.
    pub(in crate::gui) fn render_task_capture(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut capture) = self.tasks_ui.data.quick.capture.take() else {
            return;
        };
        if self.lock.locked || !self.is_logged_in {
            return;
        }
        let now = chrono::Local::now().naive_local();
        let busy = self.tasks_ui.data.quick.capture_pending.is_some();
        let mut open = true;
        let mut submit: Option<bool> = None;
        egui::Window::new("Thêm công việc nhanh")
            .id(Id::unique("task_capture"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
            .fixed_size(Vec2::new(520.0, 0.0))
            .frame(egui::Frame::popup(&ctx.global_style()).fill(pal.bg_elevated).stroke(Stroke::new(1.0_f32, pal.border)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14)).stroke_inside())
            .open(&mut open)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                let id = Id::unique("task_capture_input");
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
            match self.save_quick_task(&capture.line()) {
                Ok(()) => {
                    capture.error.clear();
                    self.tasks_ui.data.quick.capture_pending = Some(keep);
                }
                Err(error) => capture.error = error,
            }
        }
        self.tasks_ui.data.quick.capture = Some(capture);
    }

    /// Month or week grid with an agenda for the selected day; the day view is the agenda alone.
    fn tasks_calendar(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, now: i64, actions: &mut TaskActions) {
        let today = chrono::Local::now().date_naive();
        let dates = crate::task_calendar::visible_dates(self.tasks_ui.data.view.selected, self.tasks_ui.data.view.calendar).unwrap_or_default();
        ui.horizontal(|ui| {
            if controls::icon_button(ui, pal, lucide::CHEVRON_LEFT, "Khoảng ngày trước", true).clicked() {
                self.tasks_ui.data.view.shift_date(false);
            }
            if controls::icon_button(ui, pal, lucide::CHEVRON_RIGHT, "Khoảng ngày sau", true).clicked() {
                self.tasks_ui.data.view.shift_date(true);
            }
            let title = match self.tasks_ui.data.view.calendar {
                CalendarView::Month => super::date_pick::month_title(self.tasks_ui.data.view.selected),
                CalendarView::Day => long_date(self.tasks_ui.data.view.selected),
                CalendarView::Week => match (dates.first(), dates.last()) {
                    (Some(first), Some(last)) => format!("{} – {}", first.format("%d/%m"), last.format("%d/%m/%Y")),
                    _ => long_date(self.tasks_ui.data.view.selected),
                },
            };
            ui.label(RichText::new(title).font(role_font_weighted(TextRole::Title, Weight::SemiBold)));
            if controls::secondary_button(ui, pal, "Hôm nay", self.tasks_ui.data.view.selected != today).clicked() {
                self.tasks_ui.data.view.selected = today;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                controls::segmented(
                    ui,
                    pal,
                    &mut self.tasks_ui.data.view.calendar,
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
        let scoped: Option<Vec<PersonalTask>> = self.tasks_ui.data.view.scope.map(|list| self.tasks_ui.data.tasks.iter().filter(|task| task.content.list_id == Some(list)).cloned().collect());
        let tasks: &[PersonalTask] = scoped.as_deref().unwrap_or(&self.tasks_ui.data.tasks);
        let filter = &self.tasks_ui.data.view.filter;
        let selected = self.tasks_ui.data.view.selected;
        if self.tasks_ui.data.view.calendar == CalendarView::Day {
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
                    let month = (self.tasks_ui.data.view.calendar == CalendarView::Month).then_some(selected);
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
            self.tasks_ui.data.view.selected = day;
        }
    }
}

const AGENDA_WIDTH: f32 = 300.0;
/// Width of the left column ("Việc của tôi").
const TASK_NAV_WIDTH: f32 = 224.0;
/// Narrowest page (after the navigation rail and a pinned detail column) that keeps the left
/// column; below it the entries become chips above the list.
const TASK_NAV_MIN_PAGE: f32 = 860.0;
/// Below this width the page header puts its controls on a second row.
const HEADER_ONE_ROW: f32 = 640.0;

/// What the user asked for this frame; applied after the panel is drawn.
#[derive(Default)]
struct TaskActions {
    /// A row ticked, or changed from a menu, the board or the bulk bar.
    change: Option<TaskJob>,
    edit: Option<(i64, Id)>,
    create: Option<TaskKind>,
    retry: Option<TaskJob>,
    reload: bool,
    cleanup: bool,
    /// Line submitted from a group's "Thêm công việc" box.
    quick: Option<QuickLine>,
    /// A row's bulk-selection box was toggled (series id).
    pick: Option<i64>,
    /// A row was clicked: the keyboard continues from it.
    cursor_to: Option<RowKey>,
    /// "Mở tin gốc" from a row menu.
    source: Option<crate::personal_notes::MessageSource>,
    /// "Nhân bản công việc" from a row menu: open an unsaved copy.
    duplicate: Option<PersonalTask>,
    /// "Sao chép nội dung" from a row menu: text already on the clipboard.
    copied: bool,
    /// "Xóa công việc…" from a row menu or the bulk bar.
    delete: Option<DeleteAsk>,
    /// "+" of the left column: open the Ctrl+J quick-add box.
    capture: bool,
    /// "Quản lý phân loại" of the left column.
    manage_labels: bool,
    /// A change to the task lists or sections.
    list_op: Option<ListOp>,
    /// Fold or unfold the subtasks of this parent.
    fold: Option<i64>,
    /// Message for "Gửi vào hội thoại": open the conversation picker with it.
    send: Option<String>,
}

impl TaskActions {
    fn patch(&mut self, targets: Vec<(i64, i64)>, patch: TaskPatch) {
        self.change = Some(TaskJob::Patch { targets, patch });
    }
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
    /// Table cells after the title (list view on a wide page); `None` keeps the compact row.
    columns: Option<TaskColumns>,
    /// Subtask nesting of this row.
    shape: RowShape<'a>,
    /// Every loaded task, to name the ones a row waits for.
    tasks: &'a [PersonalTask],
}

/// How a row sits among subtasks: indented under its parent, or a parent with a fold arrow and
/// "1/3 việc con", or a subtask listed on its own ("Việc con của …").
#[derive(Clone, Copy, Default)]
struct RowShape<'a> {
    depth: u8,
    /// Rows leave room for the fold arrow (subtasks are nested in this view).
    nest: bool,
    family: RowFamily<'a>,
    folded: bool,
    /// The row can be dragged onto another section of the open list.
    draggable: bool,
}

/// Indent of a subtask row under its parent.
const SUBTASK_INDENT: f32 = 28.0;

/// One-line name box (new or renamed list or section): Enter gives `Some(Some(name))`, Esc or
/// an empty Enter `Some(None)`, otherwise `None`.
fn name_box(ui: &mut egui::Ui, text: &mut String, hint: &str, id: Id) -> Option<Option<String>> {
    let response = ui.add(egui::TextEdit::singleline(text).id(id).hint_text(hint).desired_width(ui.available_width()).margin(Margin::symmetric(8, 5))).named(hint);
    if !response.has_focus() && !response.lost_focus() && ui.memory(|memory| memory.focused().is_none()) {
        response.request_focus();
    }
    if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        let name = text.trim().to_owned();
        return Some((!name.is_empty()).then_some(name));
    }
    ((response.has_focus() || response.lost_focus()) && ui.input(|input| input.key_pressed(egui::Key::Escape))).then_some(None)
}

/// What a list row dragged between sections carries.
struct RowDrag {
    id: i64,
    revision: i64,
    section: Option<i64>,
}

/// What a dragged board card carries.
struct CardDrag {
    id: i64,
    revision: i64,
    state: TaskState,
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !env.loading, &text));
    let response = response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&text);
    let fill = if response.hovered() { fill.gamma_multiply(1.4) } else { fill };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let mut job = egui::text::LayoutJob::simple_singleline(text, role_font(TextRole::Caption), color);
    job.wrap = egui::text::TextWrapping {
        max_width: (width - 12.0).max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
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
    let QuickRead { parsed, due, names_when } = QuickRead::of(text, group_date, now, catalog, !*when_off);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        if let Some(due) = due {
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
        if names_when {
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

/// Small section title in the left column ("Việc của tôi", "Danh sách công việc").
fn nav_heading(ui: &mut egui::Ui, pal: &ThemePalette, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(RichText::new(text).role(TextRole::Caption).color(pal.text_muted));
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
        let hover_id = ui.scope_id().with("row_hovered");
        let was_hovered = ui.ctx().data(|data| data.get_temp::<bool>(hover_id)).unwrap_or(false);
        let background = ui.painter().add(egui::Shape::Noop);
        let sense = if env.shape.draggable && !env.loading { Sense::click_and_drag() } else { Sense::click() };
        let row = ui.scope_builder(egui::UiBuilder::new().sense(sense), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if env.shape.depth > 0 {
                        ui.allocate_exact_size(Vec2::new(SUBTASK_INDENT - 10.0, 20.0), Sense::hover());
                    }
                    if env.shape.nest && env.shape.depth == 0 {
                        match (env.shape.family.subtasks, series.id) {
                            (Some((_, total)), Some(id)) => {
                                let (icon, name) = if env.shape.folded { (lucide::CHEVRON_RIGHT, format!("Mở {total} việc con")) } else { (lucide::CHEVRON_DOWN, format!("Thu gọn {total} việc con")) };
                                let (rect, response) = ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::click());
                                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, icon_font(12.0), pal.text_secondary);
                                if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text_named(&name).clicked() {
                                    actions.fold = Some(id);
                                }
                            }
                            // Not `add_space`, which leaves out the gap after it.
                            _ => {
                                ui.allocate_exact_size(Vec2::new(14.0, 20.0), Sense::hover());
                            }
                        }
                    }
                    if env.pickable {
                        let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                        let response = response.on_hover_cursor(CursorIcon::PointingHand).named(&format!("Chọn: {title}"));
                        if picked || !env.picked.is_empty() || was_hovered || response.hovered() {
                            let square = rect.shrink(2.0);
                            if picked {
                                ui.painter().rect_filled(square, CornerRadius::same(4), pal.primary);
                                ui.painter().text(square.center(), egui::Align2::CENTER_CENTER, lucide::CHECK, icon_font(11.0), pal.primary_fg);
                            } else {
                                let stroke = if response.hovered() { pal.primary_text } else { pal.text_muted };
                                ui.painter().rect_stroke(square, CornerRadius::same(4), Stroke::new(1.5_f32, stroke), egui::StrokeKind::Middle);
                            }
                        }
                        if response.clicked() && !env.loading {
                            actions.pick = series.id;
                        }
                    }
                    let mut checked = done;
                    let can_complete = !env.loading && task.content.state != TaskState::Cancelled && (!recurring || at_ms.is_some());
                    if controls::round_check(ui, pal, &mut checked, can_complete, &format!("Hoàn thành: {title}")).changed() {
                        actions.change = completion_job(series, at_ms, checked);
                    }
                    let side = env.columns.map_or_else(|| row_side_width(task, env), TaskColumns::width);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - side).max(80.0));
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
                        let text = RichText::new(&title).role(TextRole::Body);
                        let text = if closed { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                        ui.add(egui::Label::new(text).wrap());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            row_meta(ui, env, series, task, deadline, closed, env.columns.is_some());
                            if recurring {
                                if let (Some(id), Some(at_ms)) = (task.id, at_ms) {
                                    ui.add_space(10.0);
                                    let label = if closed { "Mở lại kỳ này" } else { "Hủy kỳ này" };
                                    let button = egui::Button::new(RichText::new(label).role(TextRole::Caption).color(pal.primary_text)).frame(false);
                                    if ui.add_enabled(!env.loading, button).on_hover_text(RECURRING_HINT).clicked() {
                                        actions.change = Some(TaskJob::Period { id, revision: task.revision, at_ms, state: (!closed).then_some(TaskState::Cancelled) });
                                    }
                                }
                            }
                        });
                    });
                    match env.columns {
                        Some(columns) => row_cells(ui, env, columns, task, deadline, closed),
                        None => row_side(ui, env, task),
                    }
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
            ui.painter().set(background, egui::Shape::rect_filled(response.rect, CornerRadius::same(8), fill.unwrap_or(Color32::TRANSPARENT)));
            if on_cursor {
                ui.painter().rect_stroke(response.rect, CornerRadius::same(8), stroke, egui::StrokeKind::Inside);
            }
        }
        if on_cursor && env.scroll_cursor {
            response.scroll_to_me(None);
        }
        if let Some(id) = series.id.filter(|_| env.shape.draggable && !env.loading) {
            response.dnd_set_drag_payload(RowDrag { id, revision: series.revision, section: series.content.section_id });
            if response.dragged() {
                drag_ghost(ui, pal, &task.content.title);
            }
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
    ui.set_width(200.0);
    let enabled = !env.loading;
    let target = vec![(id, series.revision)];
    let recurring = series.content.repeat != TaskRepeat::Once;
    let done = task.content.state == TaskState::Completed;
    if controls::menu_item(ui, pal, Some(lucide::EXTERNAL_LINK), "Mở", Some("Enter"), enabled, false).clicked() {
        actions.edit = Some((id, ui.scope_id()));
        actions.cursor_to = Some(RowKey { id, at: at_ms });
        ui.close();
    }
    if let Some(job) = completion_job(series, at_ms, !done) {
        let label = if done { "Bỏ hoàn thành" } else { "Hoàn thành" };
        if controls::menu_item(ui, pal, Some(lucide::CHECK), label, Some("Ctrl+Enter"), enabled, false).clicked() {
            actions.change = Some(job);
            ui.close();
        }
    }
    ui.separator();
    ui.menu_button("Trạng thái", |ui| {
        let states = words::OPEN_STATES.into_iter().chain(words::CLOSED_STATES).filter(|state| !recurring || !state.terminal());
        for state in states {
            let current = series.content.state == state;
            if controls::menu_item(ui, pal, current.then_some(lucide::CHECK), state_name(state), None, enabled && !current, false).clicked() {
                actions.patch(target.clone(), TaskPatch::State(state));
                ui.close();
            }
        }
    });
    ui.menu_button("Ưu tiên", |ui| {
        for priority in words::PRIORITIES {
            let current = series.content.priority == priority;
            if controls::menu_item(ui, pal, current.then_some(lucide::CHECK), priority_name(priority), None, enabled && !current, false).clicked() {
                actions.patch(target.clone(), TaskPatch::Priority(priority));
                ui.close();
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
                    actions.patch(target.clone(), TaskPatch::Due(day));
                    ui.close();
                }
            }
        });
    }
    if let Some(source) = &series.content.source {
        ui.separator();
        if controls::menu_item(ui, pal, Some(lucide::MESSAGE_SQUARE), "Mở tin gốc", None, true, false).clicked() {
            actions.source = Some(source.clone());
            ui.close();
        }
    }
    ui.separator();
    if controls::menu_item(ui, pal, Some(lucide::PLUS), "Nhân bản công việc", None, enabled, false).clicked() {
        actions.duplicate = Some(crate::task_work::duplicate_task(series));
        ui.close();
    }
    if controls::menu_item(ui, pal, Some(lucide::COPY), "Sao chép nội dung", None, true, false).clicked() {
        ui.ctx().copy_text(crate::task_work::task_as_text(series));
        actions.copied = true;
        ui.close();
    }
    ui.separator();
    if !recurring && !series.content.state.terminal()
        && controls::menu_item(ui, pal, Some(lucide::BAN), "Hủy công việc", None, enabled, true).clicked()
    {
        actions.patch(target, TaskPatch::State(TaskState::Cancelled));
        ui.close();
    }
    if controls::menu_item(ui, pal, Some(lucide::SEND), "Gửi vào hội thoại…", None, true, false).clicked() {
        actions.send = Some(board::task_message(task, &chrono::Local));
        ui.close();
    }
    if controls::menu_item(ui, pal, Some(lucide::TRASH_2), "Xóa công việc…", None, enabled, true).clicked() {
        actions.delete = DeleteAsk::new(&[series], env.tasks);
        ui.close();
    }
}

/// A card of the board view: title, the row's meta line, flag and labels. Click opens it,
/// drag moves it to another column, right-click opens the row menu.
fn board_card(ui: &mut egui::Ui, env: &RowEnv, card: &Shown, actions: &mut TaskActions) {
    let pal = env.pal;
    let (series, task, at_ms, deadline) = (&env.tasks[card.index], card.task(env.tasks), card.at, card.deadline);
    let closed = task.content.state.terminal();
    let title = note_board::preview(&task.content.title, 100);
    let selected = series.id.is_some() && series.id == env.open_id;
    ui.push_id((series.id, at_ms, "card"), |ui| {
        let background = ui.painter().add(egui::Shape::Noop);
        let card = ui.scope_builder(egui::UiBuilder::new().sense(Sense::click_and_drag()), |ui| {
            ui.style_mut().interaction.selectable_labels = false;
            egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                let text = RichText::new(&title).role(TextRole::Body);
                let text = if closed { text.strikethrough().color(pal.text_muted) } else { text.color(pal.text_primary) };
                ui.add(egui::Label::new(text).wrap());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    row_meta(ui, env, series, task, deadline, closed, false);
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
                drag_ghost(ui, pal, &task.content.title);
            }
            if response.clicked() {
                actions.edit = Some((id, response.id));
            }
        }
        response.context_menu(|ui| row_menu(ui, env, series, task, at_ms, actions));
    });
}

/// Outline the section under a dragged row, and move the row there when it is dropped.
fn section_drop(ui: &egui::Ui, pal: &ThemePalette, rect: Rect, section: Option<i64>, actions: &mut TaskActions) {
    let Some(drag) = egui::DragAndDrop::payload::<RowDrag>(ui.ctx()) else { return; };
    if drag.section == section || !ui.rect_contains_pointer(rect) {
        return;
    }
    ui.painter().rect_stroke(rect.expand(2.0), CornerRadius::same(8), Stroke::new(1.5_f32, pal.primary), egui::StrokeKind::Middle);
    if ui.input(|input| input.pointer.any_released()) {
        if let Some(drag) = egui::DragAndDrop::take_payload::<RowDrag>(ui.ctx()) {
            actions.patch(vec![(drag.id, drag.revision)], TaskPatch::Section(section));
        }
    }
}

/// Title of a dragged card or row, following the pointer.
fn drag_ghost(ui: &egui::Ui, pal: &ThemePalette, title: &str) {
    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    let Some(pointer) = ui.ctx().pointer_interact_pos() else { return; };
    egui::Area::new(Id::unique("task_card_ghost")).order(egui::Order::Tooltip).fixed_pos(pointer + Vec2::new(12.0, 8.0)).interactable(false).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).fill(pal.bg_elevated).corner_radius(CornerRadius::same(8)).show(ui, |ui| {
            ui.label(RichText::new(note_board::preview(title, 40)).role(TextRole::Label).color(pal.text_primary));
        });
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
fn row_meta(ui: &mut egui::Ui, env: &RowEnv, series: &PersonalTask, task: &PersonalTask, deadline: TaskGroup, closed: bool, table: bool) {
    let pal = env.pal;
    let (time, tone) = match words::when_text(task, deadline, closed, chrono::Local::now().naive_local()) {
        Some((time, tone)) if !table => (Some(time), tone),
        _ => (None, board::DeadlineTone::Normal),
    };
    let rest = words::row_notes(series, task, env.shape.family, env.tasks, time.is_some(), table);
    if let Some(time) = &time {
        ui.label(RichText::new(time).role(TextRole::Caption).color(tone_color(pal, tone.into())));
    }
    if !rest.is_empty() {
        let lead = if time.is_some() { " · " } else { "" };
        ui.label(RichText::new(format!("{lead}{}", rest.join(" · "))).role(TextRole::Caption).color(pal.text_secondary));
    }
}

fn tone_color(pal: &ThemePalette, tone: CellTone) -> Color32 {
    match tone {
        CellTone::Muted => pal.text_muted,
        CellTone::Normal => pal.text_secondary,
        CellTone::Accent => pal.primary_text,
        CellTone::Warning => pal.warning_fg,
        CellTone::Danger => pal.danger_text,
    }
}

/// Column titles above the list table, aligned with `row_cells`. The left edge of each title
/// is a handle: drag it to widen or narrow that column, double-click to reset it. Returns the
/// column, its new width and whether the change is final (drag released or reset).
fn table_header(ui: &mut egui::Ui, pal: &ThemePalette, columns: TaskColumns, _no_pick: bool) -> Option<(TaskColumn, f32, bool)> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
    let font = role_font_weighted(TextRole::Caption, Weight::SemiBold);
    ui.painter().text(Pos2::new(rect.left() + 8.0 + 18.0 + 10.0 + 22.0 + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, "Tên công việc", font.clone(), pal.text_muted);
    let mut x = rect.right() - 8.0 - columns.width();
    let mut resized = None;
    for (column, name, cell) in columns.shown() {
        let handle = Rect::from_center_size(Pos2::new(x + TaskColumns::GAP * 0.5, rect.center().y), Vec2::new(TaskColumns::GAP, rect.height()));
        let grip = ui.interact(handle, ui.scope_id().with(("task_column_resize", column.index())), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
        if grip.hovered() || grip.dragged() {
            ui.painter().vline(handle.center().x, handle.y_range(), Stroke::new(1.5_f32, pal.primary));
        }
        if grip.dragged() || grip.drag_stopped() {
            resized = Some((column, cell - grip.drag_delta().x, grip.drag_stopped()));
        } else if grip.double_clicked() {
            resized = Some((column, f32::from(column.default_width()), true));
        }
        x += TaskColumns::GAP;
        ui.painter().text(Pos2::new(x, rect.center().y), egui::Align2::LEFT_CENTER, name, font.clone(), pal.text_muted);
        x += cell;
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0_f32, pal.border));
    resized
}

/// Table cells at the right of a row, one per shown column of [`TaskColumn::ALL`].
fn row_cells(ui: &mut egui::Ui, env: &RowEnv, columns: TaskColumns, task: &PersonalTask, deadline: TaskGroup, closed: bool) {
    let pal = env.pal;
    let now = chrono::Local::now().naive_local();
    ui.spacing_mut().item_spacing.x = TaskColumns::GAP;
    for (column, _, width) in columns.shown() {
        let Cell { text, tone, dot } = Cell::of(column, task, env.labels, deadline, closed, now);
        let color = tone_color(pal, tone);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
        let mut x = rect.left();
        if let Some(dot) = dot {
            ui.painter().circle_filled(Pos2::new(x + 4.0, rect.center().y), 4.0, rgb(dot));
            x += 14.0;
        }
        let galley = controls::one_line(ui, &text, role_font(TextRole::Label), color, rect.right() - x);
        let clipped = galley.size().x >= rect.right() - x - 1.0;
        ui.painter().galley(Pos2::new(x, rect.center().y - galley.size().y * 0.5), galley, color);
        if clipped {
            response.on_hover_text(text);
        }
    }
}

fn state_name(state: TaskState) -> &'static str {
    board::state_name(state)
}

fn priority_name(priority: TaskPriority) -> &'static str {
    board::priority_name(priority)
}

pub(super) fn draw_icon_task(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(size * 0.7));
    painter.rect_stroke(rect, 2.0, Stroke::new(1.5_f32, color), egui::StrokeKind::Middle);
    painter.line_segment([rect.left_center(), center], Stroke::new(1.5_f32, color));
    painter.line_segment([center, rect.right_top()], Stroke::new(1.5_f32, color));
}
