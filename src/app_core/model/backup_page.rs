//! Page "Sao lưu" of the settings and the offer to restore after the first login: what they say,
//! and what each finished task leads to. The work itself runs in the worker, one task at a time.

use std::path::PathBuf;
use std::sync::Arc;

use zeroize::Zeroizing;

use super::drive_files::is_ready;
use crate::account_manager::accounts_dir;
use crate::app_core::events::{BackupOperation, LocalBackupDone};
use crate::app_core::worker::WorkerCmd;
use crate::auto_backup::{self, AutoBackup, AutoBackupView, BackupCopy, BackupSource, Destination, Period};
use crate::drive_backup::{Credentials, RECONNECT};
use crate::drive_store;
use crate::local_backup::{
    self, AccountPaths, RestoreSummary, PHASE_CHECK, PHASE_MESSAGES, PHASE_SETTINGS, WRONG_PASSWORD,
};
use crate::storage_manager::format_bytes;
use crate::ui_core::lucide;

pub const SIGN_IN_FIRST: &str = "Hãy đăng nhập để sao lưu dữ liệu.";
pub const NOT_STARTED: &str = "Không thể khởi động tác vụ sao lưu";
/// What a backup is, for an account that has none: heading and text of each row.
pub const INTRO: [(&str, &str); 3] = [
    ("Hai bước là xong", "Chọn nơi lưu và đặt mật khẩu. Sau đó ứng dụng tự chạy theo chu kỳ bạn chọn."),
    ("Gồm những gì", "Tin nhắn, ghi chú, công việc, nhãn, cài đặt và danh bạ. Ảnh, video và tệp là tùy chọn."),
    ("Chỉ bạn mở được", "Dữ liệu được khóa bằng mật khẩu của bạn trước khi rời máy."),
];
pub const MEDIA_TITLE: &str = "Kèm ảnh, video, tệp và ghi âm";
pub const MEDIA_ABOUT: &str = "Bản sao lưu sẽ lớn hơn nhiều";
pub const PASSWORD_ABOUT: &str = "Đã lưu trên máy này. Máy khác sẽ hỏi mật khẩu một lần.";
pub const PASSWORD_LABEL: &str = "Mật khẩu cho bản sao lưu";
pub const PASSWORD_HINT: &str = "Một câu dễ nhớ, ít nhất 10 ký tự";
pub const NOTED: &str = "Tôi đã ghi lại mật khẩu";
pub const DRIVE_ABOUT: &str = "Nên dùng. Vẫn an toàn khi máy hỏng hoặc bị mất. Ứng dụng chỉ thấy các tệp do nó tạo.";
pub const TURN_OFF_ABOUT: &str = "Ứng dụng quên mật khẩu sao lưu và ngừng tự chạy. Các bản đã tạo vẫn còn.";
/// What the user is told before a copy is restored.
pub const RESTORE_RULES: [&str; 4] = [
    "Tin nhắn được gộp: tin mới trên máy này vẫn còn.",
    "Ghi chú, công việc, nhãn và cài đặt được thay bằng bản đã chọn.",
    "Mã PIN và hội thoại đang ẩn trên máy này vẫn giữ nguyên.",
    "Dữ liệu hiện tại được giữ lại một bản trên máy.",
];
pub const RESTORE_HINT: &str = "Mật khẩu đã đặt khi tạo bản này.";
pub const PASSWORD_CHANGED: &str = "Đã đổi mật khẩu. Đang tạo một bản sao lưu với mật khẩu mới.";

pub const WELCOME_TITLE: &str = "Bạn đã dùng 1807zalo trên máy khác?";
pub const WELCOME_NOTE: &str = "Có thể khôi phục sau trong Cài đặt → Sao lưu.";
pub const CHOOSE_TITLE: &str = "Chọn bản để khôi phục";
pub const CHOOSE_EMPTY: &str = "Google Drive này chưa có bản sao lưu nào của tài khoản Zalo đang đăng nhập.";
pub const CHOOSE_HINTS: [&str; 2] = [
    "Chỉ nhập một lần trên máy này. Đây là mật khẩu bạn đặt khi bật sao lưu.",
    "Sau đó tệp đã lưu trên Drive tự mở, không hỏi lại.",
];
pub const WORKING_TITLE: &str = "Đang khôi phục";
pub const WORKING_NOTE: &str = "Ảnh, video và tệp trên Drive không tải về lúc này nên máy không bị đầy.";
pub const DONE_TITLE: &str = "Đã khôi phục xong";
pub const DONE_NOTE: &str = "Dữ liệu hiện ra sau khi mở lại.";

/// What the page shows.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    #[default]
    Home,
    /// Where to keep backups, or where the old ones are.
    Place,
    Password,
    /// Backups found on Drive on a machine that has none set up.
    Found,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    #[default]
    Other,
    Backup,
    /// Turns the file store on, then backs its key up.
    Files,
    Restore,
    /// Loads the list by itself, so its failure is shown in place only.
    List,
}

/// A copy that the user wants back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreChoice {
    pub source: BackupSource,
    pub title: String,
}

/// Dialog of the first login on a machine that holds nothing of the account: bring a backup back,
/// or start empty.
#[derive(Debug, PartialEq, Eq)]
pub enum Welcome {
    Ask,
    /// Choose a copy and give its password; `picked` indexes the listed copies.
    Choose {
        file: Option<RestoreChoice>,
        picked: usize,
    },
    Working,
    Done(RestoreSummary),
}

/// A task for the worker.
pub struct Job {
    pub task: Task,
    pub status: &'static str,
    pub command: Box<dyn FnOnce(Arc<BackupOperation>) -> WorkerCmd>,
}

impl Job {
    fn new(
        task: Task,
        status: &'static str,
        command: impl FnOnce(Arc<BackupOperation>) -> WorkerCmd + 'static,
    ) -> Self {
        Self { task, status, command: Box::new(command) }
    }

    /// Make one backup with the saved settings. `quiet`: nobody waits for it.
    pub fn backup(quiet: bool) -> Self {
        let command = move |operation| WorkerCmd::RunAutoBackup { quiet, operation };
        Self::new(Task::Backup, "Đang chuẩn bị…", command)
    }

    pub fn connect_drive(then_backup: bool) -> Self {
        let command = move |operation| WorkerCmd::ConnectDrive { then_backup, operation };
        Self::new(Task::Other, "Đang mở trình duyệt…", command)
    }

    pub fn disconnect_drive() -> Self {
        Self::new(Task::Other, "Đang ngắt kết nối…", |operation| WorkerCmd::DisconnectDrive { operation })
    }

    /// List the backups kept at `destination`.
    pub fn list(destination: Destination) -> Self {
        let command = move |operation| WorkerCmd::ListBackups { destination, operation };
        Self::new(Task::List, "Đang tải danh sách bản sao lưu…", command)
    }

    pub fn save_copy() -> Self {
        Self::new(Task::Other, "Đang chọn nơi lưu…", |operation| WorkerCmd::SaveBackupCopy { operation })
    }

    pub fn pick_file() -> Self {
        Self::new(Task::Other, "Đang chọn tệp…", |operation| WorkerCmd::PickBackupFile { operation })
    }

    pub fn pick_folder() -> Self {
        Self::new(Task::Other, "Đang chọn thư mục…", |operation| WorkerCmd::PickBackupFolder { operation })
    }

    /// Turn on the store of chat files. `start_over`: leave the one on Drive behind.
    pub fn keep_files(start_over: bool) -> Self {
        let command = move |operation| WorkerCmd::KeepFiles { start_over, operation };
        Self::new(Task::Files, "Đang bật lưu tệp…", command)
    }

    /// `set_up`: also go on backing up to the Drive the copy came from.
    fn restore(source: BackupSource, password: Zeroizing<String>, set_up: bool) -> Self {
        let command = move |operation| WorkerCmd::RestoreBackup { source, password, set_up, operation };
        Self::new(Task::Restore, "Đang mở bản sao lưu…", command)
    }
}

/// What a finished task leads to.
pub enum After {
    Told(String),
    Failed(String),
    /// Drive can be used again, also for the files that wait.
    DriveConnected,
    Start(Job),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Working,
    Warning,
    Muted,
}

/// Icon and its color, then the text.
pub type MarkLine = (&'static str, Tone, String);

/// What the button of the card at the top does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateButton {
    /// Set a backup up; beside it, look for old ones.
    SetUp,
    Reconnect,
    Backup(&'static str),
}

impl StateButton {
    pub fn label(self) -> &'static str {
        match self {
            Self::SetUp => "Thiết lập sao lưu",
            Self::Reconnect => "Kết nối lại",
            Self::Backup(label) => label,
        }
    }
}

/// Card at the top of the page: icon, state in one line, what it means, and the way forward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateCard {
    pub glyph: &'static str,
    pub tone: Tone,
    pub title: &'static str,
    pub detail: String,
    pub button: StateButton,
}

impl StateCard {
    pub fn of(view: &AutoBackupView, now: i64) -> Self {
        let warning =
            |title, detail, button| Self { glyph: lucide::ALERT_TRIANGLE, tone: Tone::Warning, title, detail, button };
        if !view.enabled {
            let detail = "Nếu máy hỏng hoặc bị mất, tin nhắn cũ và ghi chú trên máy này có thể không lấy lại được.";
            return warning("Dữ liệu chưa được sao lưu", detail.to_owned(), StateButton::SetUp);
        }
        let last = if view.last_success > 0 {
            format!("Bản gần nhất: {}.", made_at(view.last_success))
        } else {
            "Chưa có bản nào hoàn tất.".to_owned()
        };
        if view.destination == Destination::Drive && (view.drive_email.is_none() || view.last_error == RECONNECT) {
            let files = if view.files.enabled { " Tệp trên Drive tạm thời chưa mở được." } else { "" };
            let detail =
                format!("{last}{files} Kết nối xong, ứng dụng sẽ sao lưu tiếp, không cần nhập lại mật khẩu sao lưu.");
            return warning("Google Drive cần kết nối lại", detail, StateButton::Reconnect);
        }
        if !view.last_error.is_empty() {
            let detail = format!("{}. {last}", view.last_error.trim_end_matches('.'));
            return warning("Lần sao lưu vừa rồi bị lỗi", detail, StateButton::Backup("Thử lại"));
        }
        let button = StateButton::Backup("Sao lưu ngay");
        if view.last_success == 0 {
            return warning("Chưa có bản sao lưu", last, button);
        }
        let title = if view.period == Period::Manual {
            "Đã có bản sao lưu"
        } else {
            "Dữ liệu đang được bảo vệ"
        };
        let key = if view.files.enabled { ", nhãn và khóa mở tệp trên Drive" } else { " và nhãn" };
        let detail =
            format!("{last} {}\nGồm tin nhắn, cài đặt, danh bạ, ghi chú, công việc{key}.", next_run(view, now));
        Self { glyph: lucide::SHIELD_CHECK, tone: Tone::Good, title, detail, button }
    }

    /// Whether the card leads to what the files take on Drive.
    pub fn shows_storage(&self, view: &AutoBackupView) -> bool {
        matches!(self.button, StateButton::Backup(_)) && is_ready(view)
    }
}

pub const SIGN_IN_FOR_DRIVE: &str = "Hãy đăng nhập để xem dung lượng trên Google Drive.";
pub const NOT_CONNECTED: &str = "Chưa nối Google Drive";
pub const NOT_CONNECTED_ABOUT: &str = "Nối Drive ở trang Sao lưu để lưu tệp lên đó và xem dung lượng tại đây.";

/// State of the page for the signed-in account. Not `Debug`: it holds passwords.
#[derive(Default)]
pub struct BackupPage {
    pub step: Step,
    pub task: Task,
    /// The place step looks for old backups instead of setting a new one up.
    pub finding: bool,
    pub destination: Option<Destination>,
    pub folder: Option<PathBuf>,
    pub period: Period,
    pub password: Zeroizing<String>,
    pub show_password: bool,
    /// The user said that the password is written down.
    pub noted: bool,
    pub status: String,
    pub failed: bool,
    /// Saved settings, or why they cannot be read; read again after every task.
    saved: Option<Result<AutoBackupView, String>>,
    pub copies: Option<Vec<BackupCopy>>,
    pub copies_asked: bool,
    /// The copy whose password is asked for.
    pub restore: Option<RestoreChoice>,
    /// The restore that is running, asked for again after a wrong password.
    restoring: Option<RestoreChoice>,
    pub restore_password: Zeroizing<String>,
    /// Whether a restore waits for the next start, looked up once per account.
    pending: Option<bool>,
    /// Restore dialog of the first login, and its step to return to after a failure.
    pub welcome: Option<Welcome>,
    welcome_choice: Option<Welcome>,
    /// Why the files already on Drive cannot be used from this machine.
    pub files_refused: Option<String>,
}

impl BackupPage {
    pub fn open(&mut self, step: Step) {
        self.step = step;
        self.clear_status();
        self.password = Zeroizing::default();
        self.show_password = false;
        self.noted = false;
    }

    fn clear_status(&mut self) {
        self.status.clear();
        self.failed = false;
    }

    pub fn fail(&mut self, reason: String) {
        self.status = reason;
        self.failed = true;
    }

    /// Forget the listed copies, so that they are listed again.
    pub fn forget_copies(&mut self) {
        self.copies = None;
        self.copies_asked = false;
    }

    /// A task went to the worker, or could not: `status` then says why.
    pub fn started(&mut self, task: Task, status: &str, sent: bool) {
        if task == Task::List {
            self.copies_asked = true;
        }
        self.task = task;
        self.failed = !sent;
        status.clone_into(&mut self.status);
    }

    /// Saved settings of `uin`, read once until something changes them.
    pub fn saved(&mut self, uin: &str) -> Result<AutoBackupView, String> {
        let load = || auto_backup::load(&accounts_dir(), uin).map(|c| c.view()).map_err(|e| format!("{e:#}"));
        self.saved.get_or_insert_with(load).clone()
    }

    /// Change the saved settings; false when they could not be written.
    pub fn change(&mut self, uin: &str, change: impl FnOnce(&mut AutoBackup)) -> bool {
        match auto_backup::update(&accounts_dir(), uin, change) {
            Ok(config) => {
                self.saved = Some(Ok(config.view()));
                true
            }
            Err(e) => {
                self.fail(format!("Chưa lưu được thay đổi: {e:#}"));
                false
            }
        }
    }

    /// Start again with settings that cannot be read.
    pub fn set_up_again(&mut self, uin: &str) {
        if let Err(e) = auto_backup::remove(&accounts_dir(), uin) {
            self.fail(format!("Chưa thiết lập lại được: {e:#}"));
        }
        self.saved = None;
    }

    /// Text about settings that cannot be read.
    pub fn unreadable(reason: &str) -> String {
        format!("{reason}. Các bản sao lưu đã tạo vẫn còn.")
    }

    /// Whether a restore of `uin` waits for the next start.
    pub fn is_pending(&mut self, uin: &str) -> bool {
        *self.pending.get_or_insert_with(|| local_backup::is_pending(&AccountPaths::current(uin), uin))
    }

    /// What the card about it says.
    pub fn pending_detail(&self) -> String {
        let status = if self.failed { "" } else { self.status.as_str() };
        format!("{status} Mở lại ứng dụng để áp dụng.").trim().to_owned()
    }

    /// Give up the restore that waits for the next start.
    pub fn discard_pending(&mut self, uin: &str) {
        self.open(Step::Home);
        match local_backup::discard_pending(&AccountPaths::current(uin), uin) {
            Ok(()) => self.pending = Some(false),
            Err(e) => self.fail(format!("Chưa hủy được khôi phục: {e:#}")),
        }
    }

    /// Title and text of the card while the card at the top follows a task.
    pub fn working(&self) -> (&'static str, String) {
        let title = if self.task == Task::Restore { WORKING_TITLE } else { "Đang sao lưu" };
        (title, format!("{}\nBạn cứ tiếp tục dùng ứng dụng.", self.status))
    }

    /// Whether the running task is shown by the card at the top.
    pub fn is_big_task(&self) -> bool {
        matches!(self.task, Task::Backup | Task::Files | Task::Restore)
    }

    /// The running task was told to stop.
    pub fn stopping(&mut self) {
        "Đang dừng…".clone_into(&mut self.status);
    }

    /// Go to the choice of the place. `finding`: of old backups.
    pub fn choose_place(&mut self, finding: bool) {
        self.open(Step::Place);
        self.finding = finding;
    }

    /// Show the page for the file store to be turned on; at the choice of the place unless backups
    /// already go to Drive.
    pub fn open_for_files(&mut self, ready: bool) {
        self.open(if ready { Step::Home } else { Step::Place });
        self.finding = false;
        self.destination = Some(Destination::Drive);
    }

    pub fn place_title(&self, enabled: bool) -> &'static str {
        match (self.finding, enabled) {
            (true, _) => "Bản sao lưu của bạn đang ở đâu?",
            (_, true) => "Đổi nơi lưu",
            _ => "Bước 1/2: Chọn nơi lưu",
        }
    }

    /// The place picked now. Without Drive only a folder is left.
    pub fn chosen_place(&self) -> Destination {
        if !with_drive() {
            return Destination::Folder;
        }
        self.destination.unwrap_or(Destination::Drive)
    }

    /// Name and text of the choice that is not Drive.
    pub fn folder_choice(&self) -> (&'static str, &'static str) {
        if self.finding {
            ("Tệp trên máy hoặc ổ USB", "Chọn tệp có đuôi .1807backup.")
        } else {
            ("Thư mục trên máy hoặc ổ USB", "Không cần tài khoản. Nên chọn ổ khác với ổ của máy này.")
        }
    }

    /// Button that goes on from the choice of the place.
    pub fn place_button(&self, connected: bool) -> &'static str {
        match (self.chosen_place(), self.finding) {
            (Destination::Drive, _) if connected => "Tiếp tục",
            (Destination::Drive, _) => "Kết nối Google Drive…",
            (Destination::Folder, true) => "Chọn tệp…",
            (Destination::Folder, false) => "Chọn thư mục…",
        }
    }

    /// That button was clicked for the account `uin`.
    pub fn go_on(&mut self, uin: &str, connected: bool) -> Option<Job> {
        match (self.chosen_place(), self.finding) {
            (Destination::Drive, _) if connected => self.place_chosen(uin, Destination::Drive, None),
            (Destination::Drive, _) => Some(Job::connect_drive(false)),
            (Destination::Folder, true) => Some(Job::pick_file()),
            (Destination::Folder, false) => Some(Job::pick_folder()),
        }
    }

    /// The place step has its answer: go on with the setup, move an existing backup there, or look
    /// for old backups.
    fn place_chosen(&mut self, uin: &str, destination: Destination, folder: Option<PathBuf>) -> Option<Job> {
        if self.finding {
            self.open(Step::Found);
            self.forget_copies();
            return Some(Job::list(destination));
        }
        if !auto_backup::load(&accounts_dir(), uin).is_ok_and(|c| c.enabled) {
            self.open(Step::Password);
            self.destination = Some(destination);
            self.folder = folder;
            return None;
        }
        self.open(Step::Home);
        self.forget_copies();
        let moved = self.change(uin, |c| {
            c.destination = destination;
            if folder.is_some() {
                c.folder = folder;
            }
        });
        moved.then(|| Job::backup(false))
    }

    /// Stop backing up on this machine.
    pub fn turn_off(&mut self, uin: &str) {
        if self.change(uin, AutoBackup::disable) {
            self.open(Step::Home);
            self.forget_copies();
        }
    }

    /// Why the new password cannot be used yet; empty when it can.
    pub fn password_lacks(&self) -> String {
        let missing = local_backup::missing_password_chars(&self.password);
        if missing > 0 {
            format!("Mật khẩu còn thiếu {missing} ký tự.")
        } else if !self.noted {
            "Hãy ghi lại mật khẩu rồi đánh dấu vào ô ở trên.".to_owned()
        } else {
            String::new()
        }
    }

    /// Take the new password: turn the backup on, or, when it is on, use it from now on. `None` when
    /// it could not be used.
    pub fn use_password(&mut self, uin: &str, changing: bool) -> Option<Job> {
        if !self.password_lacks().is_empty() {
            return None;
        }
        let password = std::mem::take(&mut self.password);
        if changing {
            if !self.change(uin, |c| c.password = password) {
                return None;
            }
            self.open(Step::Home);
            return Some(Job::backup(false));
        }
        let (period, destination) = (self.period, self.destination.unwrap_or_default());
        let folder = self.folder.take();
        self.open(Step::Home);
        let command = move |operation| WorkerCmd::EnableAutoBackup { password, period, destination, folder, operation };
        Some(Job::new(Task::Backup, "Đang chuẩn bị…", command))
    }

    /// What the list of copies says when it has none; `None` when it has some.
    pub fn no_copies(&self, idle: bool) -> Option<&'static str> {
        match &self.copies {
            Some(found) if found.is_empty() => Some("Chưa có bản nào của tài khoản này."),
            None if !idle => Some("Đang tải danh sách…"),
            None => Some("Chưa tải được danh sách."),
            Some(_) => None,
        }
    }

    /// Ask for the password of `copy`.
    pub fn ask_restore(&mut self, copy: &BackupCopy) {
        self.clear_status();
        self.restore =
            Some(RestoreChoice { source: copy.source.clone(), title: format!("bản {}", made_at(copy.created_at)) });
    }

    /// The newest backup of another machine, when `reason` says that the store on Drive is its own.
    pub fn other_machine(&self, reason: &str) -> Option<BackupCopy> {
        let copy = self.copies.iter().flatten().find(|copy| !copy.own)?;
        reason.contains(drive_store::OTHER_MACHINE).then(|| copy.clone())
    }

    /// Restore the copy asked about with the typed password.
    pub fn start_restore(&mut self) -> Option<Job> {
        if self.restore_password.is_empty() {
            return None;
        }
        let choice = self.restore.take()?;
        let password = std::mem::take(&mut self.restore_password);
        self.open(Step::Home);
        let job = Job::restore(choice.source.clone(), password, false);
        self.restoring = Some(choice);
        Some(job)
    }

    /// Forget the passwords typed so far.
    pub fn forget_secrets(&mut self) {
        self.password = Zeroizing::default();
        self.restore_password = Zeroizing::default();
    }

    /// Leave the question for the password.
    pub fn drop_restore(&mut self) {
        self.restore = None;
        self.restore_password = Zeroizing::default();
        self.clear_status();
    }

    /// Take the result of the running task of `uin`.
    pub fn finish(&mut self, uin: &str, result: Result<LocalBackupDone, String>) -> Vec<After> {
        let task = std::mem::take(&mut self.task);
        let restoring = self.restoring.take();
        self.saved = None;
        self.status.clear();
        let result = match self.finish_welcome(task, result) {
            Ok(after) => return after,
            Err(result) => result,
        };
        match result {
            Ok(LocalBackupDone::Dismissed) => {}
            Ok(LocalBackupDone::Created(done)) => {
                self.forget_copies();
                let size = format_bytes(done.bytes);
                let mut told = format!("Đã sao lưu {} tin nhắn ({size})", done.messages);
                if task == Task::Files {
                    self.files_refused = None;
                    told = "Đã bật lưu tệp lên Google Drive".into();
                } else if task != Task::Backup {
                    told.push_str(&format!(" vào {}", done.path.display()));
                }
                return vec![After::Told(told)];
            }
            Ok(LocalBackupDone::Staged(done)) => {
                self.open(Step::Home);
                self.pending = Some(true);
                let mut status = format!(
                    "Bản ngày {} đã sẵn sàng: {} tin nhắn, thêm {} tệp.",
                    made_at(done.created_at),
                    done.messages,
                    done.files_added
                );
                for line in paused_lines(&done) {
                    status.push_str(&format!(" {line}."));
                }
                self.status = status;
            }
            Ok(LocalBackupDone::DriveConnected) => {
                self.destination = Some(Destination::Drive);
                let next =
                    if self.step == Step::Place { self.place_chosen(uin, Destination::Drive, None) } else { None };
                return std::iter::once(After::DriveConnected).chain(next.map(After::Start)).collect();
            }
            Ok(LocalBackupDone::DriveDisconnected { revoked }) => {
                self.forget_copies();
                self.status = if revoked {
                    "Đã ngắt kết nối Google Drive. Các bản sao lưu trên Drive vẫn còn."
                } else {
                    "Đã xóa kết nối trên máy này nhưng chưa báo được cho Google. Hãy gỡ quyền của ứng dụng tại myaccount.google.com/connections."
                }
                .into();
            }
            Ok(LocalBackupDone::Listed(copies)) => self.copies = Some(copies),
            Ok(LocalBackupDone::FolderPicked(folder)) => {
                let next = self.place_chosen(uin, Destination::Folder, Some(folder));
                return next.map(After::Start).into_iter().collect();
            }
            Ok(LocalBackupDone::FilePicked(path)) => {
                let title = format!("tệp {}", name_of(&path));
                self.restore = Some(RestoreChoice { source: BackupSource::File(path), title });
            }
            Ok(LocalBackupDone::AutoFailed { error, first }) => {
                if first {
                    return vec![After::Failed(format!("Tự động sao lưu chưa chạy được: {error}"))];
                }
            }
            Err(error) if task == Task::Files && drive_store::is_refusal(&error) => {
                self.files_refused = Some(error);
            }
            Err(error) => {
                if task != Task::Backup {
                    self.fail(error.clone());
                }
                if error == WRONG_PASSWORD {
                    self.restore = restoring;
                } else if task != Task::List {
                    return vec![After::Failed(error)];
                }
            }
        }
        Vec::new()
    }

    /// Take the result of a task started from the restore dialog. Gives back what it does not handle.
    fn finish_welcome(
        &mut self,
        task: Task,
        result: Result<LocalBackupDone, String>,
    ) -> Result<Vec<After>, Result<LocalBackupDone, String>> {
        if self.welcome.is_none() {
            return Err(result);
        }
        match result {
            Ok(LocalBackupDone::DriveConnected) => {
                self.forget_copies();
                self.welcome = Some(Welcome::Choose { file: None, picked: 0 });
                return Ok(vec![After::Start(Job::list(Destination::Drive))]);
            }
            Ok(LocalBackupDone::FilePicked(path)) => {
                let title = name_of(&path);
                let file = Some(RestoreChoice { source: BackupSource::File(path), title });
                self.welcome = Some(Welcome::Choose { file, picked: 0 });
            }
            Ok(LocalBackupDone::Staged(done)) => {
                self.pending = Some(true);
                self.restore_password = Zeroizing::default();
                self.welcome = Some(Welcome::Done(done));
            }
            Err(error) => {
                if task == Task::Restore {
                    self.welcome = Some(self.welcome_choice.take().unwrap_or(Welcome::Ask));
                }
                self.fail(error);
            }
            other => return Err(other),
        }
        Ok(Vec::new())
    }

    /// The worker found no history of the account that just signed in.
    pub fn offer_restore(&mut self) {
        if self.welcome.is_none() {
            self.welcome = Some(Welcome::Ask);
        }
    }

    /// "Bắt đầu mới": use the account as it is.
    pub fn start_empty(&mut self) {
        self.welcome = None;
        self.open(Step::Home);
        self.restore_password = Zeroizing::default();
    }

    /// Back to the first question of the restore dialog.
    pub fn welcome_back(&mut self) {
        self.open(Step::Home);
        self.restore_password = Zeroizing::default();
        self.welcome = Some(Welcome::Ask);
    }

    /// The copy chosen in the restore dialog.
    pub fn welcome_source(&self) -> Option<BackupSource> {
        match self.welcome.as_ref()? {
            Welcome::Choose { file: Some(file), .. } => Some(file.source.clone()),
            Welcome::Choose { file: None, picked } => {
                self.copies.as_ref()?.get(*picked).map(|copy| copy.source.clone())
            }
            _ => None,
        }
    }

    pub fn pick_copy(&mut self, place: usize) {
        if let Some(Welcome::Choose { picked, .. }) = &mut self.welcome {
            *picked = place;
        }
    }

    /// Restore the copy chosen in the dialog with the typed password. Follow with
    /// [`Self::welcome_started`].
    pub fn welcome_restore(&mut self) -> Option<Job> {
        let source = self.welcome_source().filter(|_| !self.restore_password.is_empty())?;
        Some(Job::restore(source, std::mem::take(&mut self.restore_password), true))
    }

    /// That task went to the worker, or could not.
    pub fn welcome_started(&mut self, sent: bool) {
        if sent {
            self.welcome_choice = self.welcome.replace(Welcome::Working);
        }
    }

    /// Steps of the restore that goes on, and the place of the one at work; `None` while it stops.
    pub fn restore_steps(&self, stopping: bool) -> Option<([&'static str; 4], usize)> {
        let phases = [PHASE_CHECK, PHASE_MESSAGES, PHASE_SETTINGS];
        let current = match phases.iter().position(|phase| *phase == self.status) {
            Some(at) => at + 1,
            None if stopping => return None,
            None => 0,
        };
        Some((["Lấy bản sao lưu", "Mở khóa và kiểm tra", "Tin nhắn", "Cài đặt và danh bạ"], current))
    }

    /// What was restored for `uin`, a line each.
    pub fn restored(&mut self, uin: &str) -> Vec<MarkLine> {
        let Some(Welcome::Done(done)) = &self.welcome else { return Vec::new() };
        let good = |line| (lucide::CHECK, Tone::Good, line);
        let warning = |line| (lucide::ALERT_TRIANGLE, Tone::Warning, line);
        let mut lines =
            vec![good(format!("{} tin nhắn, {} cuộc trò chuyện", count(done.messages), count(done.threads)))];
        if done.drive_files > 0 {
            let line = format!("{} tệp trên Drive, bấm xem mới tải", count(done.drive_files));
            lines.push((lucide::CLOUD, Tone::Working, line));
        }
        if done.contacts > 0 {
            lines.push(good(format!("{} bạn bè", count(done.contacts as u64))));
        }
        lines.push(if done.settings {
            good("Cài đặt, hội thoại ghim, ẩn và mã PIN".to_owned())
        } else {
            let line = "Bản này do phiên bản cũ tạo nên không có cài đặt. Hãy đặt lại trong Cài đặt.";
            warning(line.to_owned())
        });
        lines.extend(paused_lines(done).into_iter().map(warning));
        if self.saved(uin).is_ok_and(|view| view.enabled && view.period == Period::Daily) {
            lines.push(good("Máy này sẽ tự sao lưu mỗi ngày".to_owned()));
        }
        lines
    }
}

/// Whether this build can use Google Drive.
pub fn with_drive() -> bool {
    Credentials::built_in().is_some()
}

/// Text of the restore dialog and what can be brought back, with or without Google Drive.
pub fn welcome_lines(with_drive: bool) -> (&'static str, Vec<MarkLine>) {
    let intro = if with_drive {
        "Lấy lại tin nhắn, cài đặt và danh bạ từ bản sao lưu trên Google Drive."
    } else {
        "Lấy lại tin nhắn, cài đặt và danh bạ từ tệp sao lưu."
    };
    let good = |line: &str| (lucide::CHECK, Tone::Good, line.to_owned());
    let mut lines = vec![good("Tin nhắn, ghi chú, công việc và nhãn"), good("Cài đặt, danh bạ, hội thoại ghim và ẩn")];
    if with_drive {
        let line = "Ảnh, video và tệp đã lưu trên Drive, bấm xem mới tải";
        lines.push((lucide::CLOUD, Tone::Working, line.to_owned()));
    }
    lines.push((lucide::LOCK, Tone::Muted, "Cần mật khẩu bạn đã đặt khi bật sao lưu".to_owned()));
    (intro, lines)
}

/// Title of the password step.
pub fn password_title(changing: bool) -> &'static str {
    if changing {
        "Đổi mật khẩu sao lưu"
    } else {
        "Bước 2/2: Đặt mật khẩu"
    }
}

/// What happens when the password is lost.
pub fn password_warning(changing: bool) -> &'static str {
    if changing {
        "Mật khẩu mới chỉ dùng cho các bản tạo từ bây giờ. Các bản cũ vẫn cần mật khẩu cũ. Quên mật khẩu thì không ai mở lại được."
    } else {
        "Quên mật khẩu thì không ai mở lại được, kể cả chúng tôi. Hãy ghi vào nơi an toàn, ngoài máy này."
    }
}

pub fn password_button(changing: bool) -> &'static str {
    if changing {
        "Lưu mật khẩu mới"
    } else {
        "Bật và sao lưu ngay"
    }
}

/// How the period works.
pub fn period_about(period: Period) -> &'static str {
    if period == Period::Manual {
        "Ứng dụng không tự sao lưu. Hãy bấm Sao lưu ngay khi cần."
    } else {
        "Tự chạy khi ứng dụng đang mở. Vẫn có thể bấm Sao lưu ngay bất cứ lúc nào."
    }
}

/// How many copies are kept.
pub fn copies_about() -> String {
    format!("Giữ {} bản mới nhất của mỗi máy", auto_backup::KEEP)
}

/// When `copy` was made, and its size.
pub fn copy_texts(copy: &BackupCopy) -> (String, String) {
    let size = format_bytes(copy.bytes);
    (made_at(copy.created_at), if copy.own { size } else { format!("{size} · Máy khác") })
}

/// The same as a choice of the restore dialog; `newest` for the first one.
pub fn choice_texts(copy: &BackupCopy, newest: bool) -> (String, String) {
    let size = format_bytes(copy.bytes);
    (made_at(copy.created_at), if newest { format!("Mới nhất, {size}") } else { size })
}

pub fn place_name(view: &AutoBackupView) -> String {
    match view.destination {
        Destination::Drive => format!("Google Drive: {}", view.drive_email.as_deref().unwrap_or("chưa kết nối")),
        Destination::Folder => {
            format!("Thư mục: {}", view.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default())
        }
    }
}

/// When a backup was made, for the user.
pub fn made_at(unix: i64) -> String {
    local_time(unix, "%d/%m/%Y %H:%M")
}

fn local_time(unix: i64, format: &str) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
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

fn name_of(path: &std::path::Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// `value` with a dot before every third digit.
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
