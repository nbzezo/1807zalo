//! Settings page "Sao lưu": state of the account's backup, its setup in two steps, the stored
//! copies and their restore. Its state and texts are in [`crate::app_core::model::backup_page`].

use super::modals::{
    settings_btn_danger, settings_btn_primary, settings_btn_secondary, settings_card_frame,
    settings_pill_btn, settings_radio_row, settings_row_divider, settings_scroll_anchor,
    settings_toggle_row,
};
use super::*;
use crate::app_core::model::backup_page::*;
use crate::auto_backup::{self, AutoBackupView, Destination, Period};

mod welcome;
fn text(value: impl Into<String>, role: TextRole, color: Color32) -> RichText {
    RichText::new(value.into()).role(role).color(color)
}

fn tone_color(pal: &ThemePalette, tone: Tone) -> Color32 {
    match tone {
        Tone::Good => pal.accent_online,
        Tone::Working => pal.link_text,
        Tone::Warning => pal.warning,
        Tone::Muted => pal.text_muted,
    }
}

/// Card at the top of the page: icon, state in one line, what it means, and the way forward.
fn state_card(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    card_w: f32,
    (icon, color): (&str, Color32),
    title: &str,
    detail: &str,
    actions: impl FnOnce(&mut egui::Ui),
) {
    settings_scroll_anchor(ui, "Trạng thái sao lưu");
    settings_card_frame(pal).show(ui, |ui| {
        ui.set_width(card_w);
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            egui::Frame::new()
                .fill(pal.soft_tint(color))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| ui.label(text(icon, TextRole::Heading, color)));
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(text(title, TextRole::Title, pal.text_primary).strong());
                ui.add_space(2.0);
                ui.label(text(detail, TextRole::Body, pal.text_secondary));
                ui.add_space(8.0);
                ui.horizontal_wrapped(actions);
            });
        });
        ui.add_space(4.0);
    });
}

/// One setting with its button at the right edge; true when pressed.
pub(super) fn button_row(
    ui: &mut egui::Ui,
    pal: &ThemePalette,
    card_w: f32,
    title: &str,
    detail: &str,
    button: &str,
) -> bool {
    settings_scroll_anchor(ui, title);
    ui.horizontal(|ui| {
        ui.set_width(card_w);
        ui.vertical(|ui| {
            ui.set_max_width((card_w - 120.0).max(140.0));
            ui.label(text(title, TextRole::Body, pal.text_primary).strong());
            ui.add_space(2.0);
            ui.label(text(detail, TextRole::Caption, pal.text_muted));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            settings_btn_secondary(ui, button, pal).clicked()
        })
        .inner
    })
    .inner
}

fn period_pills(ui: &mut egui::Ui, pal: &ThemePalette, current: Period) -> Option<Period> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for period in Period::ALL {
            if settings_pill_btn(ui, period.label(), period == current, pal).clicked() {
                picked = Some(period);
            }
        }
    });
    picked.filter(|period| *period != current)
}

impl ZaloGuiApp {
    /// Start a backup task; it shares the one-at-a-time slot of the Desktop import. Returns whether
    /// it went to the worker.
    pub(super) fn start_backup_job(&mut self, job: Job) -> bool {
        self.start_backup_operation("", job.command);
        let sent = self.backup_operation.is_some();
        let failure = std::mem::take(&mut self.backup_status);
        self.local_backup.started(job.task, if sent { job.status } else { &failure }, sent);
        sent
    }

    /// Change the saved settings; false when they could not be written.
    pub(super) fn change_backup(&mut self, change: impl FnOnce(&mut auto_backup::AutoBackup)) -> bool {
        self.local_backup.change(&self.user_uin, change)
    }

    /// Saved settings of the signed-in account, read once until something changes them.
    pub(super) fn saved_backup(&mut self) -> Result<AutoBackupView, String> {
        self.local_backup.saved(&self.user_uin)
    }

    pub(super) fn finish_local_backup(&mut self, result: Result<LocalBackupDone, String>) {
        for after in self.local_backup.finish(&self.user_uin, result) {
            match after {
                After::Told(text) => self.show_toast(text),
                After::Failed(text) => self.show_error_toast(text, None),
                After::DriveConnected => self.retry_drive_files(),
                After::Start(job) => {
                    self.start_backup_job(job);
                }
            }
        }
    }

    pub(super) fn settings_tab_backup(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        card_w: f32,
    ) {
        let uin = self.user_uin.clone();
        if !self.is_logged_in || uin.is_empty() {
            ui.label(text(SIGN_IN_FIRST, TextRole::Body, pal.text_secondary));
            return;
        }
        let view = match self.saved_backup() {
            Ok(view) => view,
            Err(reason) => {
                let detail = BackupPage::unreadable(&reason);
                let mark = (lucide::ALERT_TRIANGLE, pal.warning);
                state_card(ui, pal, card_w, mark, "Cần thiết lập lại sao lưu", &detail, |ui| {
                    if settings_btn_primary(ui, "Thiết lập lại", pal).clicked() {
                        self.local_backup.set_up_again(&uin);
                    }
                });
                self.backup_status_line(ui, pal);
                return;
            }
        };
        ui.add_enabled_ui(self.local_backup.restore.is_none(), |ui| {
            match self.local_backup.step {
                Step::Home => self.backup_home(ctx, ui, pal, card_w, &view),
                Step::Place => self.backup_place(ui, pal, card_w, &view),
                Step::Password => self.backup_password(ui, pal, card_w, &view),
                Step::Storage => {
                    self.backup_step_title(ui, pal, "Dung lượng trên Drive", Step::Home);
                    self.drive_storage_page(ctx, ui, pal, card_w, &view);
                }
                Step::Found => {
                    self.backup_step_title(ui, pal, "Khôi phục dữ liệu cũ", Step::Place);
                    self.backup_status_line(ui, pal);
                    self.backup_copies(ui, pal, card_w, false);
                }
            }
        });
        self.backup_restore_dialog(ctx, pal);
    }

    fn backup_idle(&self) -> bool {
        self.backup_operation.is_none()
    }

    /// Progress or result of the last task, next to where it was started.
    fn backup_status_line(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        if self.local_backup.status.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if !self.backup_idle() {
                ui.spinner();
            }
            let color = if self.local_backup.failed { pal.danger_text } else { pal.text_secondary };
            ui.label(text(self.local_backup.status.clone(), TextRole::Body, color));
            if !self.backup_idle() && self.local_backup.task != Task::List {
                self.backup_stop_button(ui, pal);
            }
        });
        ui.add_space(8.0);
    }

    fn backup_stop_button(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        let Some(operation) = &self.backup_operation else { return };
        ui.add_enabled_ui(!operation.is_cancelled(), |ui| {
            if settings_btn_secondary(ui, "Dừng", pal).clicked() {
                operation.cancel();
                self.local_backup.stopping();
            }
        });
    }

    fn backup_home(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        card_w: f32,
        view: &AutoBackupView,
    ) {
        let pending = self.local_backup.is_pending(&self.user_uin);
        let idle = self.backup_idle();
        let working = !idle && self.local_backup.is_big_task();
        if working {
            self.backup_progress(ui, pal, card_w);
        } else {
            if pending {
                self.backup_pending(ctx, ui, pal, card_w);
                return;
            }
            self.backup_state(ui, pal, card_w, view);
        }
        ui.add_space(10.0);
        if !working {
            self.backup_status_line(ui, pal);
        }
        if !view.enabled {
            if !working {
                settings_card_frame(pal).show(ui, |ui| {
                    ui.set_width(card_w);
                    for (i, (title, detail)) in INTRO.into_iter().enumerate() {
                        if i > 0 {
                            settings_row_divider(ui, card_w, pal);
                        }
                        ui.label(text(title, TextRole::Body, pal.text_primary).strong());
                        ui.add_space(2.0);
                        ui.label(text(detail, TextRole::Caption, pal.text_muted));
                    }
                });
            }
            return;
        }
        self.backup_settings_card(ui, pal, card_w, view, idle);
        ui.add_space(10.0);
        self.drive_files_card(ui, pal, card_w, view, idle);
        if idle && !self.local_backup.copies_asked {
            self.start_backup_job(Job::list(view.destination));
        }
        self.backup_copies(ui, pal, card_w, true);
    }

    fn backup_progress(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32) {
        let status = self.local_backup.status.clone();
        let (title, detail) = self.local_backup.working();
        state_card(ui, pal, card_w, (lucide::CLOUD, pal.link_text), title, &detail, |ui| {
            ui.vertical(|ui| {
                match auto_backup::progress_fraction(&status) {
                    Some(done) => {
                        ui.add(egui::ProgressBar::new(done).desired_height(8.0).fill(pal.primary));
                    }
                    None => {
                        ui.spinner();
                    }
                }
                ui.add_space(6.0);
                self.backup_stop_button(ui, pal);
            });
        });
    }

    fn backup_pending(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        card_w: f32,
    ) {
        let mark = (lucide::REFRESH, pal.link_text);
        let detail = self.local_backup.pending_detail();
        state_card(ui, pal, card_w, mark, "Còn một bước để khôi phục xong", &detail, |ui| {
            if settings_btn_primary(ui, "Mở lại ngay", pal).clicked() {
                self.relaunch_to_restore(ctx);
            }
            if settings_btn_secondary(ui, "Hủy khôi phục", pal).clicked() {
                self.local_backup.discard_pending(&self.user_uin);
            }
        });
        if self.local_backup.failed {
            ui.add_space(10.0);
            self.backup_status_line(ui, pal);
        }
    }

    /// Close and start again, so the staged restore is swapped in.
    fn relaunch_to_restore(&mut self, ctx: &egui::Context) {
        if !self.flush_personal_note() {
            return;
        }
        self.relaunch_on_exit = true;
        self.allow_quit = true;
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::EndCall);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn backup_state(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        let idle = self.backup_idle();
        let card = StateCard::of(view, crate::login::unix_now());
        let mark = (card.glyph, tone_color(pal, card.tone));
        state_card(ui, pal, card_w, mark, card.title, &card.detail, |ui| {
            ui.add_enabled_ui(idle, |ui| {
                let pressed = settings_btn_primary(ui, card.button.label(), pal).clicked();
                match card.button {
                    StateButton::SetUp => {
                        let find = settings_btn_secondary(ui, "Khôi phục dữ liệu cũ…", pal).clicked();
                        if pressed || find {
                            self.local_backup.choose_place(find);
                        }
                    }
                    StateButton::Reconnect if pressed => {
                        self.start_backup_job(Job::connect_drive(true));
                    }
                    StateButton::Backup(_) if pressed => {
                        self.start_backup_job(Job::backup(false));
                    }
                    StateButton::Reconnect | StateButton::Backup(_) => {}
                }
            });
        });
    }

    fn backup_settings_card(
        &mut self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        card_w: f32,
        view: &AutoBackupView,
        idle: bool,
    ) {
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                settings_scroll_anchor(ui, "Chu kỳ sao lưu");
                ui.label(text("Chu kỳ sao lưu", TextRole::Body, pal.text_primary).strong());
                ui.add_space(2.0);
                ui.label(text(period_about(view.period), TextRole::Caption, pal.text_muted));
                ui.add_space(6.0);
                if let Some(period) = period_pills(ui, pal, view.period) {
                    self.change_backup(|c| c.period = period);
                }
                settings_row_divider(ui, card_w, pal);
                if button_row(ui, pal, card_w, "Nơi lưu bản sao lưu", &place_name(view), "Thay đổi…") {
                    self.local_backup.choose_place(false);
                    self.local_backup.destination = Some(view.destination);
                }
                if view.destination == Destination::Folder || view.include_media {
                    settings_row_divider(ui, card_w, pal);
                    let mut media = view.include_media;
                    if settings_toggle_row(ui, card_w, MEDIA_TITLE, Some(MEDIA_ABOUT), &mut media, pal).changed() {
                        self.change_backup(|c| c.include_media = media);
                    }
                }
                settings_row_divider(ui, card_w, pal);
                if button_row(ui, pal, card_w, "Mật khẩu sao lưu", PASSWORD_ABOUT, "Đổi…") {
                    self.local_backup.open(Step::Password);
                }
            });
        });
    }

    /// The stored backups, each with its restore button.
    fn backup_copies(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, files: bool) {
        let idle = self.backup_idle();
        settings_scroll_anchor(ui, "Các bản sao lưu");
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.label(text("Các bản sao lưu", TextRole::Body, pal.text_primary).strong());
            ui.add_space(2.0);
            ui.label(text(copies_about(), TextRole::Caption, pal.text_muted));
            let copies = self.local_backup.copies.clone();
            for copy in copies.iter().flatten() {
                settings_row_divider(ui, card_w, pal);
                ui.push_id(format!("{:?}", copy.source), |ui| {
                    ui.horizontal(|ui| {
                        ui.set_width(card_w);
                        let (made, size) = copy_texts(copy);
                        ui.label(text(made, TextRole::Body, pal.text_primary));
                        ui.label(text(size, TextRole::Label, pal.text_secondary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(idle, |ui| {
                                if settings_btn_secondary(ui, "Khôi phục…", pal).clicked() {
                                    self.local_backup.ask_restore(copy);
                                }
                            });
                        });
                    });
                });
            }
            if let Some(empty) = self.local_backup.no_copies(idle) {
                ui.add_space(8.0);
                ui.label(text(empty, TextRole::Body, pal.text_secondary));
            }
            if !files {
                return;
            }
            settings_row_divider(ui, card_w, pal);
            ui.add_enabled_ui(idle, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if settings_btn_secondary(ui, "Lưu thêm một bản ra tệp…", pal).clicked() {
                        self.start_backup_job(Job::save_copy());
                    }
                    if settings_btn_secondary(ui, "Khôi phục từ tệp…", pal).clicked() {
                        self.start_backup_job(Job::pick_file());
                    }
                    if copies.is_none() && settings_btn_secondary(ui, "Tải lại danh sách", pal).clicked() {
                        self.local_backup.forget_copies();
                    }
                });
            });
        });
    }

    /// Show the page for the file store to be turned on; at the choice of the place unless backups
    /// already go to Drive.
    pub(super) fn open_backup_settings(&mut self, ready: bool) {
        self.settings_modal_open = true;
        self.settings_tab = SettingsTab::Backup;
        self.local_backup.open_for_files(ready);
    }

    /// Button that takes over the store of another machine by restoring its newest backup.
    pub(super) fn enter_other_password(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, reason: &str) {
        let Some(copy) = self.local_backup.other_machine(reason) else { return };
        if settings_btn_primary(ui, "Nhập mật khẩu…", pal).clicked() {
            self.local_backup.ask_restore(&copy);
        }
    }

    pub(super) fn open_drive_storage(&mut self) {
        self.local_backup.open(Step::Storage);
        self.drive_files.storage.reset();
    }

    fn backup_step_title(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, title: &str, back: Step) {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(self.backup_idle(), |ui| {
                let label = format!("{} Quay lại", lucide::CHEVRON_LEFT);
                if settings_btn_secondary(ui, label, pal).clicked() {
                    self.local_backup.open(back);
                }
            });
            ui.add_space(4.0);
            ui.label(text(title, TextRole::Title, pal.text_primary).strong());
        });
        ui.add_space(10.0);
    }

    fn backup_place(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        let finding = self.local_backup.finding;
        let title = self.local_backup.place_title(view.enabled);
        self.backup_step_title(ui, pal, title, Step::Home);
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        let chosen = self.local_backup.chosen_place();
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                if with_drive() {
                    let on = chosen == Destination::Drive;
                    if settings_radio_row(ui, card_w, on, "Google Drive", Some(DRIVE_ABOUT), pal) {
                        self.local_backup.destination = Some(Destination::Drive);
                    }
                    settings_row_divider(ui, card_w, pal);
                }
                let (name, detail) = self.local_backup.folder_choice();
                let on = chosen == Destination::Folder;
                if settings_radio_row(ui, card_w, on, name, Some(detail), pal) {
                    self.local_backup.destination = Some(Destination::Folder);
                }
            });
        });
        ui.add_space(10.0);
        let connected = view.drive_email.is_some();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if settings_btn_primary(ui, self.local_backup.place_button(connected), pal).clicked() {
                    if let Some(job) = self.local_backup.go_on(&self.user_uin, connected) {
                        self.start_backup_job(job);
                    }
                }
                if chosen == Destination::Drive && connected {
                    if settings_btn_secondary(ui, "Dùng tài khoản Google khác…", pal).clicked() {
                        self.start_backup_job(Job::connect_drive(false));
                    }
                    if settings_btn_secondary(ui, "Ngắt kết nối", pal).clicked() {
                        self.start_backup_job(Job::disconnect_drive());
                    }
                }
            });
        });
        if let Some(email) = view.drive_email.as_ref().filter(|_| chosen == Destination::Drive) {
            ui.add_space(6.0);
            let line = format!("Đang kết nối: {email}");
            ui.label(text(line, TextRole::Label, pal.text_secondary));
        }
        if view.enabled && !finding {
            ui.add_space(18.0);
            ui.label(text(TURN_OFF_ABOUT, TextRole::Caption, pal.text_muted));
            ui.add_space(4.0);
            ui.add_enabled_ui(idle, |ui| {
                if settings_btn_danger(ui, "Tắt sao lưu trên máy này", pal).clicked() {
                    self.local_backup.turn_off(&self.user_uin);
                }
            });
        }
    }

    fn backup_password(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        let changing = view.enabled;
        let back = if changing { Step::Home } else { Step::Place };
        self.backup_step_title(ui, pal, password_title(changing), back);
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                ui.label(text(PASSWORD_LABEL, TextRole::Body, pal.text_primary).strong());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let show = self.local_backup.show_password;
                    let value: &mut String = &mut self.local_backup.password;
                    let field = egui::TextEdit::singleline(value)
                        .desired_width((card_w - 90.0).min(420.0))
                        .password(!show)
                        .hint_text(PASSWORD_HINT);
                    ui.add(field);
                    if settings_btn_secondary(ui, if show { "Ẩn" } else { "Hiện" }, pal).clicked() {
                        self.local_backup.show_password = !show;
                    }
                });
                ui.add_space(10.0);
                egui::Frame::new()
                    .fill(pal.warning_bg)
                    .stroke(Stroke::new(1.0_f32, pal.soft_stroke(pal.warning_border)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(text(password_warning(changing), TextRole::Body, pal.warning_fg));
                    });
                ui.add_space(8.0);
                let label = text(NOTED, TextRole::Body, pal.text_primary);
                ui.checkbox(&mut self.local_backup.noted, label);
                if !changing {
                    settings_row_divider(ui, card_w, pal);
                    ui.label(text("Chu kỳ sao lưu", TextRole::Body, pal.text_primary).strong());
                    ui.add_space(6.0);
                    if let Some(period) = period_pills(ui, pal, self.local_backup.period) {
                        self.local_backup.period = period;
                    }
                }
            });
        });
        ui.add_space(10.0);
        let why = self.local_backup.password_lacks();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(idle && why.is_empty(), |ui| {
                if settings_btn_primary(ui, password_button(changing), pal).clicked() {
                    if let Some(job) = self.local_backup.use_password(&self.user_uin, changing) {
                        self.start_backup_job(job);
                        if changing {
                            self.show_toast(PASSWORD_CHANGED);
                        }
                    }
                }
            });
            ui.label(text(why, TextRole::Label, pal.text_secondary));
        });
    }

    fn backup_restore_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(title) = self.local_backup.restore.as_ref().map(|choice| choice.title.clone()) else { return };
        let mut keep = true;
        let mut start = false;
        let width = (ctx.content_rect().width() - 24.0).clamp(260.0, 420.0);
        egui::Window::new("backup_restore_dialog")
            .title_bar(false)
            .resizable(false)
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(settings_card_frame(pal).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                ui.set_width(width);
                let title = format!("Khôi phục {title}?");
                ui.label(text(title, TextRole::Title, pal.text_primary).strong());
                ui.add_space(8.0);
                for line in RESTORE_RULES {
                    ui.label(text(format!("•  {line}"), TextRole::Body, pal.text_primary));
                    ui.add_space(2.0);
                }
                ui.add_space(8.0);
                let label = text("Mật khẩu sao lưu", TextRole::Body, pal.text_primary).strong();
                let label = ui.label(label);
                let value: &mut String = &mut self.local_backup.restore_password;
                let field = ui
                    .add(egui::TextEdit::singleline(value).desired_width(width).password(true))
                    .labelled_by(label.id);
                let ready = !self.local_backup.restore_password.is_empty();
                start = ready && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
                ui.label(text(RESTORE_HINT, TextRole::Caption, pal.text_muted));
                if self.local_backup.failed {
                    ui.add_space(6.0);
                    let reason = self.local_backup.status.clone();
                    ui.label(text(reason, TextRole::Body, pal.danger_text));
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(ready, |ui| {
                        start |= settings_btn_primary(ui, "Khôi phục", pal).clicked();
                    });
                    keep = !settings_btn_secondary(ui, "Hủy", pal).clicked();
                });
            });
        if start {
            if let Some(job) = self.local_backup.start_restore() {
                self.start_backup_job(job);
            }
        } else if !keep {
            self.local_backup.drop_restore();
        }
    }
}
