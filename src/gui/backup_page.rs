//! Settings page "Sao lưu": state of the account's backup, its setup in two steps, the stored
//! copies and their restore. The work itself runs in the worker, one task at a time.

use std::path::PathBuf;

use super::modals::{
    settings_btn_danger, settings_btn_primary, settings_btn_secondary, settings_card_frame,
    settings_pill_btn, settings_radio_row, settings_row_divider, settings_scroll_anchor,
    settings_toggle_row,
};
use super::*;
use crate::auto_backup::{self, AutoBackupView, BackupCopy, BackupSource, Destination, Period};
use crate::drive_backup::{Credentials, RECONNECT};
use crate::drive_store;
use crate::local_backup::{self, AccountPaths, RestoreSummary};

mod welcome;
use welcome::Welcome;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Step {
    #[default]
    Home,
    /// Where to keep backups, or where the old ones are.
    Place,
    Password,
    /// What the file store takes on Drive.
    Storage,
    /// Backups found on Drive on a machine that has none set up.
    Found,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Task {
    #[default]
    Other,
    Backup,
    /// Turns the file store on, then backs its key up.
    Files,
    Restore,
    /// Loads the list by itself, so its failure is shown in place only.
    List,
}

struct RestoreChoice {
    source: BackupSource,
    title: String,
}

/// Page state of the signed-in account.
#[derive(Default)]
pub(super) struct BackupPage {
    step: Step,
    task: Task,
    /// The place step looks for old backups instead of setting a new one up.
    finding: bool,
    destination: Option<Destination>,
    folder: Option<PathBuf>,
    period: Period,
    password: zeroize::Zeroizing<String>,
    show_password: bool,
    noted: bool,
    pub(super) status: String,
    failed: bool,
    /// Saved settings, or why they cannot be read; read again after every task.
    pub(super) saved: Option<Result<AutoBackupView, String>>,
    copies: Option<Vec<BackupCopy>>,
    copies_asked: bool,
    restore: Option<RestoreChoice>,
    /// The restore that is running, asked for again after a wrong password.
    restoring: Option<RestoreChoice>,
    restore_password: zeroize::Zeroizing<String>,
    /// Whether a restore waits for the next start, looked up once per account.
    pending: Option<bool>,
    /// Restore dialog of the first sign-in, and its step to return to after a failure.
    welcome: Option<Welcome>,
    welcome_choice: Option<Welcome>,
    /// Why the files already on Drive cannot be used from this machine.
    pub(super) files_refused: Option<String>,
}

impl BackupPage {
    fn open(&mut self, step: Step) {
        self.step = step;
        self.status.clear();
        self.failed = false;
        self.password = Default::default();
        self.show_password = false;
        self.noted = false;
    }

    fn fail(&mut self, reason: String) {
        self.status = reason;
        self.failed = true;
    }

    fn forget_copies(&mut self) {
        self.copies = None;
        self.copies_asked = false;
    }
}

fn local_time(unix: i64, format: &str) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
}

fn text(value: impl Into<String>, role: TextRole, color: Color32) -> RichText {
    RichText::new(value.into()).role(role).color(color)
}

fn place_name(view: &AutoBackupView) -> String {
    match view.destination {
        Destination::Drive => {
            format!("Google Drive: {}", view.drive_email.as_deref().unwrap_or("chưa kết nối"))
        }
        Destination::Folder => format!(
            "Thư mục: {}",
            view.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default()
        ),
    }
}

/// What a restore left switched off for the user to look at.
fn paused_lines(done: &RestoreSummary) -> Vec<String> {
    let mut lines = Vec::new();
    if done.parked_schedules > 0 {
        lines.push(format!("{} tin hẹn giờ đang tạm dừng, hãy xem rồi hẹn lại", done.parked_schedules));
    }
    if done.paused_rules > 0 {
        lines.push(format!(
            "{} quy tắc trả lời tự động đang tắt để hai máy không cùng trả lời, hãy bật lại nếu cần",
            done.paused_rules
        ));
    }
    lines
}

/// When the next backup runs, in words.
fn next_run(view: &AutoBackupView, now: i64) -> String {
    match view.period.secs() {
        None => "Chỉ sao lưu khi bạn bấm.".into(),
        Some(period) if view.last_success + period > now => {
            format!("Lần tới: {}.", local_time(view.last_success + period, "%d/%m/%Y"))
        }
        Some(_) => "Lần tới: trong ít phút nữa.".into(),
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
    /// Start a backup task; it shares the one-at-a-time slot of the Desktop import.
    pub(super) fn start_backup_task(
        &mut self,
        task: Task,
        status: &str,
        command: impl FnOnce(std::sync::Arc<BackupOperation>) -> WorkerCmd,
    ) {
        self.start_backup_operation("", command);
        self.local_backup.task = task;
        self.local_backup.failed = self.backup_operation.is_none();
        self.local_backup.status = if self.local_backup.failed {
            std::mem::take(&mut self.backup_status)
        } else {
            status.to_owned()
        };
    }

    /// Make one backup with the saved settings.
    pub(super) fn run_backup(&mut self, quiet: bool) {
        self.start_backup_task(Task::Backup, "Đang chuẩn bị…", |operation| {
            WorkerCmd::RunAutoBackup { quiet, operation }
        });
    }

    pub(super) fn connect_drive(&mut self, then_backup: bool) {
        self.start_backup_task(Task::Other, "Đang mở trình duyệt…", |operation| {
            WorkerCmd::ConnectDrive { then_backup, operation }
        });
    }

    fn list_backups(&mut self, destination: Destination) {
        self.local_backup.copies_asked = true;
        self.start_backup_task(Task::List, "Đang tải danh sách bản sao lưu…", |operation| {
            WorkerCmd::ListBackups { destination, operation }
        });
    }

    /// Change the saved settings; false when they could not be written.
    pub(super) fn change_backup(&mut self, change: impl FnOnce(&mut auto_backup::AutoBackup)) -> bool {
        let root = crate::account_manager::accounts_dir();
        let saved = auto_backup::update(&root, &self.user_uin, change);
        let written = saved.is_ok();
        match saved {
            Ok(config) => self.local_backup.saved = Some(Ok(config.view())),
            Err(e) => self.local_backup.fail(format!("Chưa lưu được thay đổi: {e:#}")),
        }
        written
    }

    /// Saved settings of the signed-in account, read once until something changes them.
    pub(super) fn saved_backup(&mut self) -> Result<AutoBackupView, String> {
        let uin = &self.user_uin;
        let load = || {
            let root = crate::account_manager::accounts_dir();
            auto_backup::load(&root, uin).map(|c| c.view()).map_err(|e| format!("{e:#}"))
        };
        self.local_backup.saved.get_or_insert_with(load).clone()
    }

    pub(super) fn finish_local_backup(&mut self, result: Result<LocalBackupDone, String>) {
        let task = std::mem::take(&mut self.local_backup.task);
        let restoring = self.local_backup.restoring.take();
        self.local_backup.saved = None;
        self.local_backup.status.clear();
        let Some(result) = self.finish_welcome_task(task, result) else { return };
        match result {
            Ok(LocalBackupDone::Dismissed) => {}
            Ok(LocalBackupDone::Created(done)) => {
                self.local_backup.forget_copies();
                let size = crate::storage_manager::format_bytes(done.bytes);
                let mut toast = format!("Đã sao lưu {} tin nhắn ({size})", done.messages);
                if task == Task::Files {
                    self.local_backup.files_refused = None;
                    toast = "Đã bật lưu tệp lên Google Drive".into();
                } else if task != Task::Backup {
                    toast.push_str(&format!(" vào {}", done.path.display()));
                }
                self.show_toast(toast);
            }
            Ok(LocalBackupDone::Staged(done)) => {
                self.local_backup.open(Step::Home);
                self.local_backup.pending = Some(true);
                let mut status = format!(
                    "Bản ngày {} đã sẵn sàng: {} tin nhắn, thêm {} tệp.",
                    local_time(done.created_at, "%d/%m/%Y %H:%M"),
                    done.messages,
                    done.files_added
                );
                for line in paused_lines(&done) {
                    status.push_str(&format!(" {line}."));
                }
                self.local_backup.status = status;
            }
            Ok(LocalBackupDone::DriveConnected) => {
                self.retry_drive_files();
                self.local_backup.destination = Some(Destination::Drive);
                if self.local_backup.step == Step::Place {
                    self.backup_place_chosen(Destination::Drive, None);
                }
            }
            Ok(LocalBackupDone::DriveDisconnected { revoked }) => {
                self.local_backup.forget_copies();
                self.local_backup.status = if revoked {
                    "Đã ngắt kết nối Google Drive. Các bản sao lưu trên Drive vẫn còn."
                } else {
                    "Đã xóa kết nối trên máy này nhưng chưa báo được cho Google. Hãy gỡ quyền của ứng dụng tại myaccount.google.com/connections."
                }
                .into();
            }
            Ok(LocalBackupDone::Listed(copies)) => self.local_backup.copies = Some(copies),
            Ok(LocalBackupDone::FolderPicked(folder)) => {
                self.backup_place_chosen(Destination::Folder, Some(folder));
            }
            Ok(LocalBackupDone::FilePicked(path)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.local_backup.restore =
                    Some(RestoreChoice { source: BackupSource::File(path), title: format!("tệp {name}") });
            }
            Ok(LocalBackupDone::AutoFailed { error, first }) => {
                if first {
                    self.show_error_toast(format!("Tự động sao lưu chưa chạy được: {error}"), None);
                }
            }
            Err(error) if task == Task::Files && drive_store::is_refusal(&error) => {
                self.local_backup.files_refused = Some(error);
            }
            Err(error) => {
                if task != Task::Backup {
                    self.local_backup.fail(error.clone());
                }
                if error == local_backup::WRONG_PASSWORD {
                    self.local_backup.restore = restoring;
                } else if task != Task::List {
                    self.show_error_toast(error, None);
                }
            }
        }
    }

    /// The place step has its answer: go on with the setup, move an existing backup there, or
    /// look for old backups.
    fn backup_place_chosen(&mut self, destination: Destination, folder: Option<PathBuf>) {
        if self.local_backup.finding {
            self.local_backup.open(Step::Found);
            self.local_backup.forget_copies();
            self.list_backups(destination);
            return;
        }
        let root = crate::account_manager::accounts_dir();
        if !auto_backup::load(&root, &self.user_uin).is_ok_and(|c| c.enabled) {
            self.local_backup.open(Step::Password);
            self.local_backup.destination = Some(destination);
            self.local_backup.folder = folder;
            return;
        }
        self.local_backup.open(Step::Home);
        self.local_backup.forget_copies();
        let moved = self.change_backup(|c| {
            c.destination = destination;
            if folder.is_some() {
                c.folder = folder;
            }
        });
        if moved {
            self.run_backup(false);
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
            ui.label(text("Hãy đăng nhập để sao lưu dữ liệu.", TextRole::Body, pal.text_secondary));
            return;
        }
        let root = crate::account_manager::accounts_dir();
        let view = match self.saved_backup() {
            Ok(view) => view,
            Err(reason) => {
                let detail = format!("{reason}. Các bản sao lưu đã tạo vẫn còn.");
                let mark = (lucide::ALERT_TRIANGLE, pal.warning);
                state_card(ui, pal, card_w, mark, "Cần thiết lập lại sao lưu", &detail, |ui| {
                    if settings_btn_primary(ui, "Thiết lập lại", pal).clicked() {
                        if let Err(e) = auto_backup::remove(&root, &uin) {
                            self.local_backup.fail(format!("Chưa thiết lập lại được: {e:#}"));
                        }
                        self.local_backup.saved = None;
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
                self.local_backup.status = "Đang dừng…".into();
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
        let uin = self.user_uin.clone();
        let paths = AccountPaths::current(&uin);
        let pending =
            *self.local_backup.pending.get_or_insert_with(|| local_backup::is_pending(&paths, &uin));
        let idle = self.backup_idle();
        let working = !idle && matches!(self.local_backup.task, Task::Backup | Task::Files | Task::Restore);
        if working {
            self.backup_progress(ui, pal, card_w);
        } else {
            if pending {
                self.backup_pending(ctx, ui, pal, card_w, &paths);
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
                    let rows = [
                        ("Hai bước là xong", "Chọn nơi lưu và đặt mật khẩu. Sau đó ứng dụng tự chạy theo chu kỳ bạn chọn."),
                        ("Gồm những gì", "Tin nhắn, ghi chú, công việc, nhãn, cài đặt và danh bạ. Ảnh, video và tệp là tùy chọn."),
                        ("Chỉ bạn mở được", "Dữ liệu được khóa bằng mật khẩu của bạn trước khi rời máy."),
                    ];
                    for (i, (title, detail)) in rows.into_iter().enumerate() {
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
            self.list_backups(view.destination);
        }
        self.backup_copies(ui, pal, card_w, true);
    }

    fn backup_progress(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32) {
        let title = if self.local_backup.task == Task::Restore { "Đang khôi phục" } else { "Đang sao lưu" };
        let status = self.local_backup.status.clone();
        let detail = format!("{status}\nBạn cứ tiếp tục dùng ứng dụng.");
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
        paths: &AccountPaths,
    ) {
        let mark = (lucide::REFRESH, pal.link_text);
        let detail = format!(
            "{} Mở lại ứng dụng để áp dụng.",
            if self.local_backup.failed { "" } else { self.local_backup.status.as_str() }
        );
        state_card(ui, pal, card_w, mark, "Còn một bước để khôi phục xong", detail.trim(), |ui| {
            if settings_btn_primary(ui, "Mở lại ngay", pal).clicked() {
                self.relaunch_to_restore(ctx);
            }
            if settings_btn_secondary(ui, "Hủy khôi phục", pal).clicked() {
                self.local_backup.open(Step::Home);
                match local_backup::discard_pending(paths, &self.user_uin) {
                    Ok(()) => self.local_backup.pending = Some(false),
                    Err(e) => self.local_backup.fail(format!("Chưa hủy được khôi phục: {e:#}")),
                }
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
        let warn = (lucide::ALERT_TRIANGLE, pal.warning);
        if !view.enabled {
            let detail = "Nếu máy hỏng hoặc bị mất, tin nhắn cũ và ghi chú trên máy này có thể không lấy lại được.";
            state_card(ui, pal, card_w, warn, "Dữ liệu chưa được sao lưu", detail, |ui| {
                ui.add_enabled_ui(idle, |ui| {
                    let setup = settings_btn_primary(ui, "Thiết lập sao lưu", pal).clicked();
                    let find = settings_btn_secondary(ui, "Khôi phục dữ liệu cũ…", pal).clicked();
                    if setup || find {
                        self.local_backup.open(Step::Place);
                        self.local_backup.finding = find;
                    }
                });
            });
            return;
        }
        let last = if view.last_success > 0 {
            format!("Bản gần nhất: {}.", local_time(view.last_success, "%d/%m/%Y %H:%M"))
        } else {
            "Chưa có bản nào hoàn tất.".to_owned()
        };
        let reconnect = view.destination == Destination::Drive
            && (view.drive_email.is_none() || view.last_error == RECONNECT);
        let (mark, title, detail, button) = if reconnect {
            let files = if view.files.enabled { " Tệp trên Drive tạm thời chưa mở được." } else { "" };
            let detail = format!("{last}{files} Kết nối xong, ứng dụng sẽ sao lưu tiếp, không cần nhập lại mật khẩu sao lưu.");
            (warn, "Google Drive cần kết nối lại", detail, "Kết nối lại")
        } else if !view.last_error.is_empty() {
            let detail = format!("{}. {last}", view.last_error.trim_end_matches('.'));
            (warn, "Lần sao lưu vừa rồi bị lỗi", detail, "Thử lại")
        } else if view.last_success == 0 {
            (warn, "Chưa có bản sao lưu", last, "Sao lưu ngay")
        } else {
            let title = if view.period == Period::Manual { "Đã có bản sao lưu" } else { "Dữ liệu đang được bảo vệ" };
            let key = if view.files.enabled { ", nhãn và khóa mở tệp trên Drive" } else { " và nhãn" };
            let detail = format!(
                "{last} {}\nGồm tin nhắn, cài đặt, danh bạ, ghi chú, công việc{key}.",
                next_run(view, crate::login::unix_now())
            );
            ((lucide::SHIELD_CHECK, pal.accent_online), title, detail, "Sao lưu ngay")
        };
        state_card(ui, pal, card_w, mark, title, &detail, |ui| {
            ui.add_enabled_ui(idle, |ui| {
                if settings_btn_primary(ui, button, pal).clicked() {
                    if reconnect {
                        self.connect_drive(true);
                    } else {
                        self.run_backup(false);
                    }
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
                let detail = if view.period == Period::Manual {
                    "Ứng dụng không tự sao lưu. Hãy bấm Sao lưu ngay khi cần."
                } else {
                    "Tự chạy khi ứng dụng đang mở. Vẫn có thể bấm Sao lưu ngay bất cứ lúc nào."
                };
                ui.label(text(detail, TextRole::Caption, pal.text_muted));
                ui.add_space(6.0);
                if let Some(period) = period_pills(ui, pal, view.period) {
                    self.change_backup(|c| c.period = period);
                }
                settings_row_divider(ui, card_w, pal);
                if button_row(ui, pal, card_w, "Nơi lưu bản sao lưu", &place_name(view), "Thay đổi…") {
                    self.local_backup.open(Step::Place);
                    self.local_backup.finding = false;
                    self.local_backup.destination = Some(view.destination);
                }
                if view.destination == Destination::Folder || view.include_media {
                    settings_row_divider(ui, card_w, pal);
                    let mut media = view.include_media;
                    let title = "Kèm ảnh, video, tệp và ghi âm";
                    let detail = Some("Bản sao lưu sẽ lớn hơn nhiều");
                    if settings_toggle_row(ui, card_w, title, detail, &mut media, pal).changed() {
                        self.change_backup(|c| c.include_media = media);
                    }
                }
                settings_row_divider(ui, card_w, pal);
                let detail = "Đã lưu trên máy này. Máy khác sẽ hỏi mật khẩu một lần.";
                if button_row(ui, pal, card_w, "Mật khẩu sao lưu", detail, "Đổi…") {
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
            let hint = format!("Giữ {} bản mới nhất của mỗi máy", auto_backup::KEEP);
            ui.label(text(hint, TextRole::Caption, pal.text_muted));
            let copies = self.local_backup.copies.clone();
            for copy in copies.iter().flatten() {
                settings_row_divider(ui, card_w, pal);
                ui.push_id(format!("{:?}", copy.source), |ui| {
                    ui.horizontal(|ui| {
                        ui.set_width(card_w);
                        let made = local_time(copy.created_at, "%d/%m/%Y %H:%M");
                        let size = crate::storage_manager::format_bytes(copy.bytes);
                        ui.label(text(made.clone(), TextRole::Body, pal.text_primary));
                        let size = if copy.own { size } else { format!("{size} · Máy khác") };
                        ui.label(text(size, TextRole::Label, pal.text_secondary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(idle, |ui| {
                                if settings_btn_secondary(ui, "Khôi phục…", pal).clicked() {
                                    self.local_backup.failed = false;
                                    self.local_backup.status.clear();
                                    self.local_backup.restore = Some(RestoreChoice {
                                        source: copy.source.clone(),
                                        title: format!("bản {made}"),
                                    });
                                }
                            });
                        });
                    });
                });
            }
            let empty = match &copies {
                Some(found) if found.is_empty() => Some("Chưa có bản nào của tài khoản này."),
                None if !idle => Some("Đang tải danh sách…"),
                None => Some("Chưa tải được danh sách."),
                Some(_) => None,
            };
            if let Some(empty) = empty {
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
                        self.start_backup_task(Task::Other, "Đang chọn nơi lưu…", |operation| {
                            WorkerCmd::SaveBackupCopy { operation }
                        });
                    }
                    if settings_btn_secondary(ui, "Khôi phục từ tệp…", pal).clicked() {
                        self.pick_backup_file();
                    }
                    if copies.is_none() && settings_btn_secondary(ui, "Tải lại danh sách", pal).clicked() {
                        self.local_backup.forget_copies();
                    }
                });
            });
        });
    }

    fn pick_backup_file(&mut self) {
        self.start_backup_task(Task::Other, "Đang chọn tệp…", |operation| {
            WorkerCmd::PickBackupFile { operation }
        });
    }

    /// Show the page for the file store to be turned on; at the choice of the place unless backups
    /// already go to Drive.
    pub(super) fn open_backup_settings(&mut self, ready: bool) {
        self.settings_modal_open = true;
        self.settings_tab = SettingsTab::Backup;
        self.local_backup.open(if ready { Step::Home } else { Step::Place });
        self.local_backup.finding = false;
        self.local_backup.destination = Some(Destination::Drive);
    }

    /// Button that takes over the store of another machine by restoring its newest backup.
    pub(super) fn enter_other_password(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, reason: &str) {
        let copy = self.local_backup.copies.iter().flatten().find(|copy| !copy.own).cloned();
        let Some(copy) = copy.filter(|_| reason.contains(drive_store::OTHER_MACHINE)) else { return };
        if settings_btn_primary(ui, "Nhập mật khẩu…", pal).clicked() {
            self.local_backup.failed = false;
            self.local_backup.status.clear();
            let title = format!("bản {}", local_time(copy.created_at, "%d/%m/%Y %H:%M"));
            self.local_backup.restore = Some(RestoreChoice { source: copy.source, title });
        }
    }

    pub(super) fn open_drive_storage(&mut self) {
        self.local_backup.open(Step::Storage);
        self.reset_drive_storage();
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
        let title = match (finding, view.enabled) {
            (true, _) => "Bản sao lưu của bạn đang ở đâu?",
            (_, true) => "Đổi nơi lưu",
            _ => "Bước 1/2: Chọn nơi lưu",
        };
        self.backup_step_title(ui, pal, title, Step::Home);
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        let with_drive = Credentials::built_in().is_some();
        let fallback = if with_drive { Destination::Drive } else { Destination::Folder };
        let chosen = self.local_backup.destination.filter(|_| with_drive).unwrap_or(fallback);
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                if with_drive {
                    let detail = "Nên dùng. Vẫn an toàn khi máy hỏng hoặc bị mất. Ứng dụng chỉ thấy các tệp do nó tạo.";
                    let on = chosen == Destination::Drive;
                    if settings_radio_row(ui, card_w, on, "Google Drive", Some(detail), pal) {
                        self.local_backup.destination = Some(Destination::Drive);
                    }
                    settings_row_divider(ui, card_w, pal);
                }
                let (name, detail) = if finding {
                    ("Tệp trên máy hoặc ổ USB", "Chọn tệp có đuôi .1807backup.")
                } else {
                    ("Thư mục trên máy hoặc ổ USB", "Không cần tài khoản. Nên chọn ổ khác với ổ của máy này.")
                };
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
                let next = match (chosen, finding, connected) {
                    (Destination::Drive, _, false) => "Kết nối Google Drive…",
                    (Destination::Drive, _, true) => "Tiếp tục",
                    (Destination::Folder, true, _) => "Chọn tệp…",
                    (Destination::Folder, false, _) => "Chọn thư mục…",
                };
                if settings_btn_primary(ui, next, pal).clicked() {
                    match (chosen, finding) {
                        (Destination::Drive, _) if connected => {
                            self.backup_place_chosen(Destination::Drive, None);
                        }
                        (Destination::Drive, _) => self.connect_drive(false),
                        (Destination::Folder, true) => self.pick_backup_file(),
                        (Destination::Folder, false) => {
                            self.start_backup_task(Task::Other, "Đang chọn thư mục…", |operation| {
                                WorkerCmd::PickBackupFolder { operation }
                            });
                        }
                    }
                }
                if chosen == Destination::Drive && connected {
                    if settings_btn_secondary(ui, "Dùng tài khoản Google khác…", pal).clicked() {
                        self.connect_drive(false);
                    }
                    if settings_btn_secondary(ui, "Ngắt kết nối", pal).clicked() {
                        self.start_backup_task(Task::Other, "Đang ngắt kết nối…", |operation| {
                            WorkerCmd::DisconnectDrive { operation }
                        });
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
            let detail = "Ứng dụng quên mật khẩu sao lưu và ngừng tự chạy. Các bản đã tạo vẫn còn.";
            ui.label(text(detail, TextRole::Caption, pal.text_muted));
            ui.add_space(4.0);
            ui.add_enabled_ui(idle, |ui| {
                if settings_btn_danger(ui, "Tắt sao lưu trên máy này", pal).clicked()
                    && self.change_backup(auto_backup::AutoBackup::disable)
                {
                    self.local_backup.open(Step::Home);
                    self.local_backup.forget_copies();
                }
            });
        }
    }

    fn backup_password(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        let changing = view.enabled;
        let (title, back) = if changing {
            ("Đổi mật khẩu sao lưu", Step::Home)
        } else {
            ("Bước 2/2: Đặt mật khẩu", Step::Place)
        };
        self.backup_step_title(ui, pal, title, back);
        self.backup_status_line(ui, pal);
        let idle = self.backup_idle();
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                ui.label(text("Mật khẩu cho bản sao lưu", TextRole::Body, pal.text_primary).strong());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let show = self.local_backup.show_password;
                    let value: &mut String = &mut self.local_backup.password;
                    let field = egui::TextEdit::singleline(value)
                        .desired_width((card_w - 90.0).min(420.0))
                        .password(!show)
                        .hint_text("Một câu dễ nhớ, ít nhất 10 ký tự");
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
                        let warning = if changing {
                            "Mật khẩu mới chỉ dùng cho các bản tạo từ bây giờ. Các bản cũ vẫn cần mật khẩu cũ. Quên mật khẩu thì không ai mở lại được."
                        } else {
                            "Quên mật khẩu thì không ai mở lại được, kể cả chúng tôi. Hãy ghi vào nơi an toàn, ngoài máy này."
                        };
                        ui.label(text(warning, TextRole::Body, pal.warning_fg));
                    });
                ui.add_space(8.0);
                let label = text("Tôi đã ghi lại mật khẩu", TextRole::Body, pal.text_primary);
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
        let missing = local_backup::missing_password_chars(&self.local_backup.password);
        let why = if missing > 0 {
            format!("Mật khẩu còn thiếu {missing} ký tự.")
        } else if !self.local_backup.noted {
            "Hãy ghi lại mật khẩu rồi đánh dấu vào ô ở trên.".into()
        } else {
            String::new()
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(idle && why.is_empty(), |ui| {
                let label = if changing { "Lưu mật khẩu mới" } else { "Bật và sao lưu ngay" };
                if settings_btn_primary(ui, label, pal).clicked() {
                    let password = std::mem::take(&mut self.local_backup.password);
                    if changing {
                        if self.change_backup(|c| c.password = password) {
                            self.local_backup.open(Step::Home);
                            self.run_backup(false);
                            self.show_toast("Đã đổi mật khẩu. Đang tạo một bản sao lưu với mật khẩu mới.");
                        }
                    } else {
                        self.enable_backup(password);
                    }
                }
            });
            ui.label(text(why, TextRole::Label, pal.text_secondary));
        });
    }

    fn enable_backup(&mut self, password: zeroize::Zeroizing<String>) {
        let period = self.local_backup.period;
        let destination = self.local_backup.destination.unwrap_or_default();
        let folder = self.local_backup.folder.take();
        self.local_backup.open(Step::Home);
        self.start_backup_task(Task::Backup, "Đang chuẩn bị…", |operation| {
            WorkerCmd::EnableAutoBackup { password, period, destination, folder, operation }
        });
    }

    fn backup_restore_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        let Some(choice) = self.local_backup.restore.take() else { return };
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
                let title = format!("Khôi phục {}?", choice.title);
                ui.label(text(title, TextRole::Title, pal.text_primary).strong());
                ui.add_space(8.0);
                for line in [
                    "Tin nhắn được gộp: tin mới trên máy này vẫn còn.",
                    "Ghi chú, công việc, nhãn và cài đặt được thay bằng bản đã chọn.",
                    "Mã PIN và hội thoại đang ẩn trên máy này vẫn giữ nguyên.",
                    "Dữ liệu hiện tại được giữ lại một bản trên máy.",
                ] {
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
                let hint = "Mật khẩu đã đặt khi tạo bản này.";
                ui.label(text(hint, TextRole::Caption, pal.text_muted));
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
            let password = std::mem::take(&mut self.local_backup.restore_password);
            self.local_backup.open(Step::Home);
            let source = choice.source.clone();
            self.start_backup_task(Task::Restore, "Đang mở bản sao lưu…", |operation| {
                WorkerCmd::RestoreBackup { source, password, set_up: false, operation }
            });
            self.local_backup.restoring = Some(choice);
        } else if keep {
            self.local_backup.restore = Some(choice);
        } else {
            self.local_backup.restore_password = Default::default();
            self.local_backup.failed = false;
            self.local_backup.status.clear();
        }
    }
}
