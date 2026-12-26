//! Dialog of the first sign-in on a machine that holds nothing of the account: bring a backup
//! back, or start empty. It stays on top until answered; the page itself is the later way in.

use super::*;

fn mark_line(ui: &mut egui::Ui, pal: &ThemePalette, (icon, tone, line): MarkLine) {
    ui.horizontal_top(|ui| {
        ui.label(text(icon, TextRole::Body, tone_color(pal, tone)));
        ui.add(egui::Label::new(text(line, TextRole::Body, pal.text_primary)).wrap());
    });
}

impl ZaloGuiApp {
    /// The worker found no history of the account that just signed in.
    pub(in crate::gui) fn offer_restore(&mut self, uin: &str) {
        if self.is_logged_in && self.user_uin == uin {
            self.local_backup.offer_restore();
        }
    }

    pub(in crate::gui) fn render_restore_welcome(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if self.local_backup.welcome.is_none() {
            return;
        }
        let screen = ctx.content_rect();
        let width = 420.0_f32.min(screen.width() - 72.0).max(220.0);
        egui::Modal::new(Id::unique("restore_welcome"))
            .backdrop_color(pal.scrim)
            .frame(settings_card_frame(pal).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.set_width(width);
                let tallest = (screen.height() - 96.0).max(160.0);
                let area = egui::ScrollArea::vertical().max_height(tallest).min_scrolled_height(tallest);
                area.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    match self.local_backup.welcome {
                        None | Some(Welcome::Ask) => self.welcome_ask(ui, pal),
                        Some(Welcome::Choose { .. }) => self.welcome_choose(ui, pal, width),
                        Some(Welcome::Working) => self.welcome_working(ui, pal),
                        Some(Welcome::Done(_)) => self.welcome_done(ctx, ui, pal),
                    }
                });
            });
    }

    fn welcome_ask(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        ui.label(text(WELCOME_TITLE, TextRole::Title, pal.text_primary).strong());
        let with_drive = with_drive();
        let (intro, lines) = welcome_lines(with_drive);
        ui.label(text(intro, TextRole::Body, pal.text_secondary));
        ui.add_space(4.0);
        for line in lines {
            mark_line(ui, pal, line);
        }
        self.backup_status_line(ui, pal);
        ui.add_space(4.0);
        ui.add_enabled_ui(self.backup_idle(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if with_drive && settings_btn_primary(ui, "Kết nối Google Drive…", pal).clicked() {
                    self.start_backup_job(Job::connect_drive(false));
                }
                let label = "Khôi phục từ tệp…";
                let pick = if with_drive {
                    settings_btn_secondary(ui, label, pal)
                } else {
                    settings_btn_primary(ui, label, pal)
                };
                if pick.clicked() {
                    self.start_backup_job(Job::pick_file());
                }
                if settings_btn_secondary(ui, "Bắt đầu mới", pal).clicked() {
                    self.local_backup.start_empty();
                }
            });
        });
        ui.label(text(WELCOME_NOTE, TextRole::Caption, pal.text_muted));
    }

    fn welcome_choose(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, width: f32) {
        ui.label(text(CHOOSE_TITLE, TextRole::Title, pal.text_primary).strong());
        let (file, picked) = match &self.local_backup.welcome {
            Some(Welcome::Choose { file, picked }) => (file.as_ref().map(|file| file.title.clone()), *picked),
            _ => (None, 0),
        };
        let copies = self.local_backup.copies.clone().unwrap_or_default();
        if let Some(title) = &file {
            ui.label(text(format!("Tệp: {title}"), TextRole::Body, pal.text_secondary));
        } else {
            if let Some(email) = self.saved_backup().ok().and_then(|view| view.drive_email) {
                ui.label(text(format!("Đang kết nối: {email}"), TextRole::Label, pal.text_secondary));
            }
            let area = egui::ScrollArea::vertical().id_salt("restore_copies");
            area.max_height(220.0).min_scrolled_height(220.0).show(ui, |ui| {
                for (i, copy) in copies.iter().enumerate() {
                    let (made, detail) = choice_texts(copy, i == 0);
                    if settings_radio_row(ui, width - 12.0, i == picked, &made, Some(&detail), pal) {
                        self.local_backup.pick_copy(i);
                    }
                }
            });
            if self.local_backup.copies.is_some() && copies.is_empty() {
                ui.label(text(CHOOSE_EMPTY, TextRole::Body, pal.text_secondary));
            }
        }
        let has_source = self.local_backup.welcome_source().is_some();
        let mut start = false;
        if has_source {
            ui.add_space(4.0);
            let label = ui.label(text("Mật khẩu sao lưu", TextRole::Body, pal.text_primary).strong());
            let value: &mut String = &mut self.local_backup.restore_password;
            let field = ui
                .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).password(true))
                .labelled_by(label.id);
            start = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            for hint in CHOOSE_HINTS {
                ui.label(text(hint, TextRole::Caption, pal.text_muted));
            }
        }
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if settings_btn_secondary(ui, "Quay lại", pal).clicked() {
                    self.local_backup.welcome_back();
                }
                if file.is_none() && !has_source {
                    if self.local_backup.copies.is_none() && settings_btn_secondary(ui, "Tải lại danh sách", pal).clicked() {
                        self.start_backup_job(Job::list(Destination::Drive));
                    }
                    if settings_btn_secondary(ui, "Dùng tài khoản Google khác…", pal).clicked() {
                        self.start_backup_job(Job::connect_drive(false));
                    }
                }
                let ready = has_source && !self.local_backup.restore_password.is_empty();
                if has_source {
                    ui.add_enabled_ui(ready, |ui| {
                        start |= settings_btn_primary(ui, "Khôi phục", pal).clicked();
                    });
                }
                start &= ready && idle;
            });
        });
        if let Some(job) = start.then(|| self.local_backup.welcome_restore()).flatten() {
            let sent = self.start_backup_job(job);
            self.local_backup.welcome_started(sent);
        }
    }

    fn welcome_working(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        ui.label(text(WORKING_TITLE, TextRole::Title, pal.text_primary).strong());
        let status = self.local_backup.status.clone();
        ui.label(text(status.clone(), TextRole::Body, pal.text_secondary));
        if let Some(done) = auto_backup::progress_fraction(&status) {
            ui.add(egui::ProgressBar::new(done).desired_height(8.0).fill(pal.primary));
        }
        let stopping = self.backup_operation.as_ref().is_some_and(|o| o.is_cancelled());
        let (steps, current) = self.local_backup.restore_steps(stopping).unwrap_or(([""; 4], usize::MAX));
        for (i, step) in steps.into_iter().enumerate().filter(|_| current != usize::MAX) {
            ui.horizontal(|ui| {
                match i.cmp(&current) {
                    std::cmp::Ordering::Less => {
                        ui.label(text(lucide::CHECK, TextRole::Body, pal.accent_online));
                    }
                    std::cmp::Ordering::Equal => {
                        ui.spinner();
                    }
                    std::cmp::Ordering::Greater => {
                        ui.label(text("•", TextRole::Body, pal.text_muted));
                    }
                }
                let ink = if i > current { pal.text_muted } else { pal.text_primary };
                ui.label(text(step, TextRole::Body, ink));
            });
        }
        ui.add_space(4.0);
        ui.label(text(WORKING_NOTE, TextRole::Caption, pal.text_muted));
        self.backup_stop_button(ui, pal);
    }

    fn welcome_done(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &ThemePalette) {
        ui.label(text(DONE_TITLE, TextRole::Title, pal.text_primary).strong());
        if let Some(Welcome::Done(done)) = &self.local_backup.welcome {
            let made = format!("Từ bản ngày {}.", made_at(done.created_at));
            ui.label(text(made, TextRole::Body, pal.text_secondary));
        }
        ui.add_space(4.0);
        for line in self.local_backup.restored(&self.user_uin) {
            mark_line(ui, pal, line);
        }
        ui.add_space(4.0);
        if settings_btn_primary(ui, "Mở lại ứng dụng", pal).clicked() {
            self.relaunch_to_restore(ctx);
        }
        ui.label(text(DONE_NOTE, TextRole::Caption, pal.text_muted));
    }
}
