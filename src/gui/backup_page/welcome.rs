//! Dialog of the first sign-in on a machine that holds nothing of the account: bring a backup
//! back, or start empty. It stays on top until answered; the page itself is the later way in.

use super::*;
use crate::local_backup::{RestoreSummary, PHASE_CHECK, PHASE_MESSAGES, PHASE_SETTINGS};

pub(super) enum Welcome {
    Ask,
    /// Choose a copy and give its password; `picked` indexes the listed copies.
    Choose { file: Option<RestoreChoice>, picked: usize },
    Working,
    Done(RestoreSummary),
}

fn count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

fn mark_line(ui: &mut egui::Ui, (icon, color): (&str, Color32), line: impl Into<String>, ink: Color32) {
    ui.horizontal_top(|ui| {
        ui.label(text(icon, TextRole::Body, color));
        ui.add(egui::Label::new(text(line, TextRole::Body, ink)).wrap());
    });
}

impl ZaloGuiApp {
    /// The worker found no history of the account that just signed in.
    pub(in crate::gui) fn offer_restore(&mut self, uin: &str) {
        if self.is_logged_in && self.user_uin == uin && self.local_backup.welcome.is_none() {
            self.local_backup.welcome = Some(Welcome::Ask);
        }
    }

    /// Route the result of a task started from this dialog. Gives back what it does not handle.
    pub(super) fn finish_welcome_task(
        &mut self,
        task: Task,
        result: Result<LocalBackupDone, String>,
    ) -> Option<Result<LocalBackupDone, String>> {
        if self.local_backup.welcome.is_none() {
            return Some(result);
        }
        match result {
            Ok(LocalBackupDone::DriveConnected) => {
                self.local_backup.forget_copies();
                self.local_backup.welcome = Some(Welcome::Choose { file: None, picked: 0 });
                self.list_backups(Destination::Drive);
            }
            Ok(LocalBackupDone::FilePicked(path)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let file = Some(RestoreChoice { source: BackupSource::File(path), title: name });
                self.local_backup.welcome = Some(Welcome::Choose { file, picked: 0 });
            }
            Ok(LocalBackupDone::Staged(done)) => {
                self.local_backup.pending = Some(true);
                self.local_backup.restore_password = Default::default();
                self.local_backup.welcome = Some(Welcome::Done(done));
            }
            Err(error) => {
                if task == Task::Restore {
                    let back = self.local_backup.welcome_choice.take();
                    self.local_backup.welcome = Some(back.unwrap_or(Welcome::Ask));
                }
                self.local_backup.fail(error);
            }
            other => return Some(other),
        }
        None
    }

    pub(in crate::gui) fn render_restore_welcome(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(mut step) = self.local_backup.welcome.take() else { return };
        let mut next = None;
        let mut close = false;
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
                    match &mut step {
                        Welcome::Ask => close = self.welcome_ask(ui, pal),
                        Welcome::Choose { file, picked } => {
                            next = self.welcome_choose(ui, pal, width, file, picked);
                        }
                        Welcome::Working => self.welcome_working(ui, pal),
                        Welcome::Done(done) => self.welcome_done(ctx, ui, pal, done),
                    }
                });
            });
        if close {
            self.local_backup.open(Step::Home);
            self.local_backup.restore_password = Default::default();
            return;
        }
        match next {
            Some(Welcome::Working) => {
                self.local_backup.welcome_choice = Some(step);
                self.local_backup.welcome = Some(Welcome::Working);
            }
            Some(next) => self.local_backup.welcome = Some(next),
            None => self.local_backup.welcome = Some(step),
        }
    }

    fn welcome_ask(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) -> bool {
        ui.label(text("Bạn đã dùng 1807zalo trên máy khác?", TextRole::Title, pal.text_primary).strong());
        let with_drive = Credentials::built_in().is_some();
        let intro = if with_drive {
            "Lấy lại tin nhắn, cài đặt và danh bạ từ bản sao lưu trên Google Drive."
        } else {
            "Lấy lại tin nhắn, cài đặt và danh bạ từ tệp sao lưu."
        };
        ui.label(text(intro, TextRole::Body, pal.text_secondary));
        ui.add_space(4.0);
        for line in [
            "Tin nhắn, ghi chú, công việc và nhãn",
            "Cài đặt, danh bạ, hội thoại ghim và ẩn",
        ] {
            mark_line(ui, (lucide::CHECK, pal.accent_online), line, pal.text_primary);
        }
        if with_drive {
            let line = "Ảnh, video và tệp đã lưu trên Drive, bấm xem mới tải";
            mark_line(ui, (lucide::CLOUD, pal.link_text), line, pal.text_primary);
        }
        let need = "Cần mật khẩu bạn đã đặt khi bật sao lưu";
        mark_line(ui, (lucide::LOCK, pal.text_muted), need, pal.text_primary);
        self.backup_status_line(ui, pal);
        ui.add_space(4.0);
        let mut close = false;
        ui.add_enabled_ui(self.backup_idle(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if with_drive && settings_btn_primary(ui, "Kết nối Google Drive…", pal).clicked() {
                    self.connect_drive(false);
                }
                let label = "Khôi phục từ tệp…";
                let pick = if with_drive {
                    settings_btn_secondary(ui, label, pal)
                } else {
                    settings_btn_primary(ui, label, pal)
                };
                if pick.clicked() {
                    self.pick_backup_file();
                }
                close = settings_btn_secondary(ui, "Bắt đầu mới", pal).clicked();
            });
        });
        let note = "Có thể khôi phục sau trong Cài đặt → Sao lưu.";
        ui.label(text(note, TextRole::Caption, pal.text_muted));
        close
    }

    fn welcome_choose(
        &mut self,
        ui: &mut egui::Ui,
        pal: &ThemePalette,
        width: f32,
        file: &Option<RestoreChoice>,
        picked: &mut usize,
    ) -> Option<Welcome> {
        ui.label(text("Chọn bản để khôi phục", TextRole::Title, pal.text_primary).strong());
        let copies = self.local_backup.copies.clone().unwrap_or_default();
        if let Some(file) = file {
            ui.label(text(format!("Tệp: {}", file.title), TextRole::Body, pal.text_secondary));
        } else {
            let root = crate::account_manager::accounts_dir();
            let uin = self.user_uin.clone();
            let saved = self.local_backup.saved.get_or_insert_with(|| {
                auto_backup::load(&root, &uin).map(|c| c.view()).map_err(|e| format!("{e:#}"))
            });
            if let Some(email) = saved.as_ref().ok().and_then(|view| view.drive_email.clone()) {
                ui.label(text(format!("Đang kết nối: {email}"), TextRole::Label, pal.text_secondary));
            }
            let area = egui::ScrollArea::vertical().id_salt("restore_copies");
            area.max_height(220.0).min_scrolled_height(220.0).show(ui, |ui| {
                for (i, copy) in copies.iter().enumerate() {
                    let made = local_time(copy.created_at, "%d/%m/%Y %H:%M");
                    let size = crate::storage_manager::format_bytes(copy.bytes);
                    let detail = if i == 0 { format!("Mới nhất, {size}") } else { size };
                    if settings_radio_row(ui, width - 12.0, i == *picked, &made, Some(&detail), pal) {
                        *picked = i;
                    }
                }
            });
            if self.local_backup.copies.is_some() && copies.is_empty() {
                let empty = "Google Drive này chưa có bản sao lưu nào của tài khoản Zalo đang đăng nhập.";
                ui.label(text(empty, TextRole::Body, pal.text_secondary));
            }
        }
        let source = match file {
            Some(file) => Some(file.source.clone()),
            None => copies.get(*picked).map(|copy| copy.source.clone()),
        };
        let mut start = false;
        if source.is_some() {
            ui.add_space(4.0);
            let label = ui.label(text("Mật khẩu sao lưu", TextRole::Body, pal.text_primary).strong());
            let value: &mut String = &mut self.local_backup.restore_password;
            let field = ui
                .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).password(true))
                .labelled_by(label.id);
            start = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let hint = "Chỉ nhập một lần trên máy này. Đây là mật khẩu bạn đặt khi bật sao lưu.";
            ui.label(text(hint, TextRole::Caption, pal.text_muted));
            let hint = "Sau đó tệp đã lưu trên Drive tự mở, không hỏi lại.";
            ui.label(text(hint, TextRole::Caption, pal.text_muted));
        }
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        let mut next = None;
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal_wrapped(|ui| {
                if settings_btn_secondary(ui, "Quay lại", pal).clicked() {
                    self.local_backup.open(Step::Home);
                    self.local_backup.restore_password = Default::default();
                    next = Some(Welcome::Ask);
                }
                if file.is_none() && source.is_none() {
                    if self.local_backup.copies.is_none() && settings_btn_secondary(ui, "Tải lại danh sách", pal).clicked() {
                        self.list_backups(Destination::Drive);
                    }
                    if settings_btn_secondary(ui, "Dùng tài khoản Google khác…", pal).clicked() {
                        self.connect_drive(false);
                    }
                }
                let ready = source.is_some() && !self.local_backup.restore_password.is_empty();
                if source.is_some() {
                    ui.add_enabled_ui(ready, |ui| {
                        start |= settings_btn_primary(ui, "Khôi phục", pal).clicked();
                    });
                }
                start &= ready && idle;
            });
        });
        if let Some(source) = source.filter(|_| start) {
            let password = std::mem::take(&mut self.local_backup.restore_password);
            self.start_backup_task(Task::Restore, "Đang mở bản sao lưu…", |operation| {
                WorkerCmd::RestoreBackup { source, password, set_up: true, operation }
            });
            if !self.backup_idle() {
                next = Some(Welcome::Working);
            }
        }
        next
    }

    fn welcome_working(&mut self, ui: &mut egui::Ui, pal: &ThemePalette) {
        ui.label(text("Đang khôi phục", TextRole::Title, pal.text_primary).strong());
        let status = self.local_backup.status.clone();
        ui.label(text(status.clone(), TextRole::Body, pal.text_secondary));
        if let Some(done) = auto_backup::progress_fraction(&status) {
            ui.add(egui::ProgressBar::new(done).desired_height(8.0).fill(pal.primary));
        }
        let phases = [PHASE_CHECK, PHASE_MESSAGES, PHASE_SETTINGS];
        let current = match phases.iter().position(|phase| *phase == status) {
            Some(at) => at + 1,
            None if self.backup_operation.as_ref().is_some_and(|o| o.is_cancelled()) => usize::MAX,
            None => 0,
        };
        let steps = ["Lấy bản sao lưu", "Mở khóa và kiểm tra", "Tin nhắn", "Cài đặt và danh bạ"];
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
        let note = "Ảnh, video và tệp trên Drive không tải về lúc này nên máy không bị đầy.";
        ui.label(text(note, TextRole::Caption, pal.text_muted));
        self.backup_stop_button(ui, pal);
    }

    fn welcome_done(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: &ThemePalette, done: &RestoreSummary) {
        ui.label(text("Đã khôi phục xong", TextRole::Title, pal.text_primary).strong());
        let made = local_time(done.created_at, "%d/%m/%Y %H:%M");
        ui.label(text(format!("Từ bản ngày {made}."), TextRole::Body, pal.text_secondary));
        ui.add_space(4.0);
        let good = (lucide::CHECK, pal.accent_online);
        let warn = (lucide::ALERT_TRIANGLE, pal.warning);
        let messages = format!("{} tin nhắn, {} cuộc trò chuyện", count(done.messages), count(done.threads));
        mark_line(ui, good, messages, pal.text_primary);
        if done.drive_files > 0 {
            let line = format!("{} tệp trên Drive, bấm xem mới tải", count(done.drive_files));
            mark_line(ui, (lucide::CLOUD, pal.link_text), line, pal.text_primary);
        }
        if done.contacts > 0 {
            mark_line(ui, good, format!("{} bạn bè", count(done.contacts as u64)), pal.text_primary);
        }
        if done.settings {
            let line = "Cài đặt, hội thoại ghim, ẩn và mã PIN";
            mark_line(ui, good, line, pal.text_primary);
        } else {
            let line = "Bản này do phiên bản cũ tạo nên không có cài đặt. Hãy đặt lại trong Cài đặt.";
            mark_line(ui, warn, line, pal.text_primary);
        }
        for line in paused_lines(done) {
            mark_line(ui, warn, line, pal.text_primary);
        }
        let root = crate::account_manager::accounts_dir();
        let uin = self.user_uin.clone();
        let saved = self.local_backup.saved.get_or_insert_with(|| {
            auto_backup::load(&root, &uin).map(|c| c.view()).map_err(|e| format!("{e:#}"))
        });
        if saved.as_ref().is_ok_and(|view| view.enabled && view.period == Period::Daily) {
            mark_line(ui, good, "Máy này sẽ tự sao lưu mỗi ngày", pal.text_primary);
        }
        ui.add_space(4.0);
        if settings_btn_primary(ui, "Mở lại ứng dụng", pal).clicked() {
            self.relaunch_to_restore(ctx);
        }
        ui.label(text("Dữ liệu hiện ra sau khi mở lại.", TextRole::Caption, pal.text_muted));
    }
}
