//! Chat files on Google Drive in the interface: the background uploader, the line under a file,
//! the question for a conversation in "Khác", its choice in the info panel and the settings card.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::modals::{
    settings_btn_danger, settings_btn_primary, settings_btn_secondary, settings_card_frame,
    settings_pill_btn, settings_radio_row, settings_row_divider, settings_scroll_anchor,
    settings_toggle_row,
};
use super::*;
use crate::account_manager::AccountStamp;
use crate::auto_backup::{AutoBackupView, Destination};
use crate::drive_store::{self, Choice, FileState, FileStore, Inbox, Item, Large, Origin, Rule, Scope, ThreadFiles, Totals, When};
use crate::drive_sync::{FetchError, Sync, Uploading};
use crate::session::Session;
use crate::storage_manager::format_bytes;

/// Egui data slot with the messages of the open chat whose file can be asked onto Drive.
const UPLOADABLE: &str = "drive_uploadable_messages";
/// Pause between two looks at the waiting files.
const TICK: Duration = Duration::from_secs(30);
/// Pause after Drive refused or could not be reached; the user's own actions end it.
const PAUSE: Duration = Duration::from_secs(600);

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static CANCEL: AtomicBool = AtomicBool::new(false);
static RUN_ALL: AtomicBool = AtomicBool::new(false);
static INBOX: Mutex<Option<Inbox>> = Mutex::new(None);
static UPLOADING: Mutex<Option<Uploading>> = Mutex::new(None);

fn locked<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stop the upload in progress; the file stays waiting.
pub(super) fn stop() {
    CANCEL.store(true, Ordering::SeqCst);
}

fn wake(all: bool) {
    if all {
        RUN_ALL.store(true, Ordering::SeqCst);
    }
    WAKE.notify_one();
}

/// What the uploader and the store writer tell the interface.
#[derive(Debug)]
pub enum DriveFilesEvent {
    /// Files or choices changed, or an upload ended with this problem.
    Changed(Option<String>),
    Thread { thread_id: String, files: ThreadFiles },
    Totals(Totals),
}

/// State of the signed-in account.
#[derive(Default)]
pub(super) struct DriveFiles {
    inbox_known: bool,
    /// What [`INBOX`] was last made from.
    inbox_rev: Option<(u64, bool, bool)>,
    /// Bumped when stored files or choices change.
    rev: u64,
    thread: Option<(String, Arc<ThreadFiles>)>,
    asked: Option<(String, u64, u64)>,
    totals: Option<Totals>,
    totals_rev: Option<u64>,
    error: Option<String>,
}

/// Settings of the store when files of `uin` may go up now.
fn ready(origin: &AccountStamp) -> Option<(FileStore, Inbox)> {
    if crate::account_manager::active_stamp() != *origin || worker::backup_running() {
        return None;
    }
    let paths = crate::local_backup::AccountPaths::current(&origin.uin);
    if crate::local_backup::is_pending(&paths, &origin.uin) {
        return None;
    }
    let config = crate::auto_backup::load(&paths.accounts_root, &origin.uin).ok()?;
    let inbox = locked(&INBOX).clone().filter(|inbox| inbox.uin == origin.uin)?;
    config.view().keeps_files().then_some((config.files, inbox))
}

/// Upload waiting files for as long as the app runs.
pub(super) async fn run(
    session: Arc<tokio::sync::Mutex<Session>>,
    tx: GuiTx,
    ctx: egui::Context,
) {
    let mut wait = TICK;
    loop {
        tokio::select! {
            () = WAKE.notified() => {}
            () = tokio::time::sleep(wait) => {}
        }
        wait = TICK;
        let origin = crate::account_manager::active_stamp();
        if origin.uin.is_empty() {
            continue;
        }
        CANCEL.store(false, Ordering::SeqCst);
        let all = RUN_ALL.swap(false, Ordering::SeqCst);
        let (session, events, repaint) = (session.clone(), tx.clone(), ctx.clone());
        let runtime = tokio::runtime::Handle::current();
        let account = origin.uin.clone();
        let pass = tokio::task::spawn_blocking(move || upload_waiting(&origin, all, &runtime, &session, &events, &repaint));
        let error = match pass.await {
            Ok(Ok(false)) => continue,
            Ok(Ok(true)) => None,
            Ok(Err(e)) => Some(crate::local_backup::user_message(&e)),
            Err(_) => Some("Tác vụ tải tệp lên Drive kết thúc ngoài dự kiến".to_owned()),
        };
        *locked(&UPLOADING) = None;
        let stopped = error.as_deref() == Some(crate::local_backup::CANCELLED);
        if let Some(reason) = error.as_ref().filter(|_| !stopped) {
            crate::logger::log_error("gui::drive_files", &format!("upload stopped: {reason}"));
            wait = PAUSE;
        }
        let _ = tx.send(GuiEvent::DriveFiles {
            uin: account,
            event: DriveFilesEvent::Changed(error.filter(|_| !stopped)),
        });
        ctx.request_repaint();
    }
}

/// One pass; `false` when there was nothing to do.
fn upload_waiting(
    origin: &AccountStamp,
    all: bool,
    runtime: &tokio::runtime::Handle,
    session: &tokio::sync::Mutex<Session>,
    tx: &GuiTx,
    ctx: &egui::Context,
) -> anyhow::Result<bool> {
    let uin = origin.uin.as_str();
    let db = PathBuf::from(crate::store::db_path_for_account(uin));
    let Some((store, inbox)) = ready(origin) else { return Ok(false) };
    if !crate::drive_sync::has_work(&db, &store, &inbox, all)? {
        return Ok(false);
    }
    let drive = worker::connected_drive(uin)?;
    let work = crate::account_manager::accounts_dir().join(uin).join("drive_work");
    let shown = std::cell::RefCell::new((String::new(), 0));
    let progress = |now: Option<Uploading>| {
        let key = now.as_ref().map(|u| (u.msg_id.clone(), percent(u))).unwrap_or_default();
        let new_file = shown.borrow().0 != key.0;
        *locked(&UPLOADING) = now;
        if shown.replace(key.clone()) != key {
            if new_file {
                let event = DriveFilesEvent::Changed(None);
                let _ = tx.send(GuiEvent::DriveFiles { uin: uin.to_owned(), event });
            }
            ctx.request_repaint();
        }
    };
    runtime.block_on(
        Sync {
            drive: &drive,
            db: &db,
            uin,
            work: &work,
            settings: &|| ready(origin),
            all,
            cancelled: &CANCEL,
            progress: &progress,
        }
        .run(&|item, from, dir, limit| Box::pin(fetch(session, origin, item, from, dir, limit))),
    )?;
    if store.when == When::Daily && (all || crate::drive_sync::is_due(&store, crate::login::unix_now())) {
        let root = crate::account_manager::accounts_dir();
        crate::auto_backup::update(&root, uin, |c| c.files.last_run = crate::login::unix_now())?;
    }
    Ok(true)
}

fn percent(upload: &Uploading) -> u64 {
    upload.done.saturating_mul(100).checked_div(upload.total).unwrap_or(0)
}

/// Read the original of a message again: from a restored Zalo backup, else from Zalo.
async fn fetch(
    session: &tokio::sync::Mutex<Session>,
    origin: &AccountStamp,
    item: Item,
    from: Origin,
    dir: PathBuf,
    limit: u64,
) -> Result<PathBuf, FetchError> {
    if from.restored {
        return restored_file(&origin.uin, &item.msg_id, &dir, limit);
    }
    if from.urls.is_empty() {
        return Err(FetchError::Other("Tin nhắn chưa có liên kết tệp".into()));
    }
    let client = {
        let session = session.lock().await;
        if session.login.as_ref().is_none_or(|login| login.uin != origin.uin) {
            return Err(FetchError::Offline);
        }
        session.media_store_client().map_err(|_| FetchError::Offline)?
    };
    let mut failure = FetchError::Gone;
    for url in from.urls {
        match worker::fetch_for_store(client.clone(), url, dir.clone(), limit).await {
            Ok(path) if is_error_page(&path, item.kind) => {}
            Err(FetchError::Gone) => {}
            Err(FetchError::TooLarge(bytes)) => return Err(FetchError::TooLarge(bytes)),
            Err(other) => failure = other,
            Ok(path) => return Ok(path),
        }
    }
    Err(failure)
}

/// Whether a server sent a web page in place of a photo, video or voice message.
fn is_error_page(path: &Path, kind: drive_store::Kind) -> bool {
    use std::io::Read as _;
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(256).read_to_end(&mut head));
    let head = String::from_utf8_lossy(&head).trim_start().to_ascii_lowercase();
    kind != drive_store::Kind::Document && read.is_ok() && (head.starts_with("<!doctype html") || head.starts_with("<html"))
}

fn restored_file(uin: &str, msg_id: &str, dir: &Path, limit: u64) -> Result<PathBuf, FetchError> {
    let failed = || FetchError::Other("Không đọc được tệp đã khôi phục".into());
    let store = crate::store::MessageStore::open_for_backup_account(uin).map_err(|_| failed())?;
    let path = dir.join("restored");
    let mut file = crate::local_backup::new_archive_file(&path).map_err(|_| failed())?;
    let bytes = crate::backup::copy_backup_media(&store, msg_id, &mut file).map_err(|_| failed())?;
    if bytes > limit {
        return Err(FetchError::TooLarge(bytes));
    }
    Ok(path)
}

/// Whether the menu of this message offers the upload.
pub(super) fn is_uploadable(ctx: &egui::Context, msg_id: &str) -> bool {
    ctx.data(|d| d.get_temp::<Arc<HashSet<String>>>(Id::unique(UPLOADABLE)))
        .is_some_and(|ids| ids.contains(msg_id))
}

/// A change of the settings picked on the card.
type Change = Box<dyn FnOnce(&mut FileStore)>;

/// What the line under a file asks for.
pub(super) enum FileLineAction {
    Upload,
    Skip,
}

/// What the chat needs to draw the line under each file.
pub(super) struct FileLines {
    store: FileStore,
    files: Arc<ThreadFiles>,
    uploading: Option<Uploading>,
}

impl FileLines {
    /// Draw the state of the file of `ids`, the messages of one row.
    pub(super) fn show(&self, ui: &mut egui::Ui, pal: &ThemePalette, ids: &[&str], outgoing: bool) -> Option<FileLineAction> {
        let states: Vec<&FileState> = ids.iter().filter_map(|id| self.files.files.get(*id)).collect();
        if states.is_empty() {
            return None;
        }
        let uploading = self.uploading.as_ref().filter(|u| ids.contains(&u.msg_id.as_str()));
        let mut ask = false;
        let (icon, line, color) = if let Some(upload) = uploading {
            (lucide::CLOUD, format!("Đang lưu lên Drive… {}%", percent(upload)), pal.link_text)
        } else if states.len() == ids.len() && states.iter().all(|s| matches!(s, FileState::Stored { .. })) {
            (lucide::CLOUD, "Đã lưu trên Drive".to_owned(), pal.text_muted)
        } else if let [state] = states[..] {
            match state {
                FileState::Waiting { bytes: Some(bytes), .. } if self.store.large == Large::Ask && self.store.is_large(*bytes) => {
                    ask = true;
                    let line = format!("{} · Tệp lớn, chưa lưu lên Drive", format_bytes(*bytes));
                    (lucide::ALERT_TRIANGLE, line, pal.warning_fg)
                }
                FileState::Waiting { error, .. } if !error.is_empty() => {
                    (lucide::ALERT_TRIANGLE, format!("Chưa lưu được lên Drive: {error}"), pal.text_muted)
                }
                FileState::Skipped { error } if !error.is_empty() => {
                    (lucide::ALERT_TRIANGLE, format!("Chưa lưu lên Drive: {error}"), pal.text_muted)
                }
                _ => return None,
            }
        } else {
            return None;
        };
        let mut action = None;
        let align = if outgoing { Align::Max } else { Align::Min };
        ui.with_layout(Layout::top_down(align), |ui| {
            ui.set_max_width(ui.available_width() - 16.0);
            let margin = if outgoing { Margin::same(2) } else { Margin { left: 44, right: 2, top: 2, bottom: 2 } };
            egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                ui.label(RichText::new(format!("{icon} {line}")).role(TextRole::Caption).color(color));
                if ask {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if settings_btn_primary(ui, "Lưu lên Drive", pal).clicked() {
                            action = Some(FileLineAction::Upload);
                        }
                        if settings_btn_secondary(ui, "Bỏ qua", pal).clicked() {
                            action = Some(FileLineAction::Skip);
                        }
                    });
                }
            });
        });
        action
    }
}

impl ZaloGuiApp {
    /// Settings of the store while it is on and its Drive is connected.
    fn active_store(&mut self) -> Option<FileStore> {
        if !self.is_logged_in || self.user_uin.is_empty() {
            return None;
        }
        self.saved_backup().ok().filter(AutoBackupView::keeps_files).map(|view| view.files)
    }

    pub(super) fn reset_drive_files(&mut self) {
        stop();
        self.drive_files = DriveFiles::default();
        *locked(&INBOX) = None;
    }

    /// The server's list of "Khác" is here; before that no tab rule uploads anything.
    pub(super) fn drive_inbox_known(&mut self, known: bool) {
        self.drive_files.inbox_known = known;
    }

    /// Hand the current tabs to the uploader when they changed.
    pub(super) fn publish_drive_inbox(&mut self) {
        let key = (self.archived_ui_rev, self.settings.split_priority_inbox, self.drive_files.inbox_known);
        if !self.is_logged_in || self.user_uin.is_empty() || self.drive_files.inbox_rev == Some(key) {
            return;
        }
        self.drive_files.inbox_rev = Some(key);
        *locked(&INBOX) = Some(Inbox {
            uin: self.user_uin.clone(),
            split: key.1,
            known: key.2,
            other: self.archived_state.archived_threads.clone(),
        });
    }

    pub(super) fn on_drive_files_event(&mut self, uin: &str, event: DriveFilesEvent) {
        if uin != self.user_uin {
            return;
        }
        match event {
            DriveFilesEvent::Changed(error) => {
                let new = error.is_some() && error != self.drive_files.error;
                if new && error.as_deref() != Some(crate::drive_sync::NO_CONNECTION) {
                    let reason = error.clone().unwrap_or_default();
                    self.show_error_toast(format!("Chưa lưu được tệp lên Drive: {reason}"), None);
                }
                if locked(&UPLOADING).is_none() {
                    self.drive_files.error = error;
                }
                self.drive_files.rev += 1;
            }
            DriveFilesEvent::Thread { thread_id, files } => {
                let can_ask = |state: &FileState| !matches!(state, FileState::Stored { .. });
                let ids: HashSet<String> =
                    files.files.iter().filter(|(_, s)| can_ask(s)).map(|(id, _)| id.clone()).collect();
                self.repaint_ctx.data_mut(|d| d.insert_temp(Id::unique(UPLOADABLE), Arc::new(ids)));
                self.drive_files.thread = Some((thread_id, Arc::new(files)));
            }
            DriveFilesEvent::Totals(totals) => self.drive_files.totals = Some(totals),
        }
    }

    /// Queue `work` on the store writer and hand its answer back as an event.
    fn drive_store_job(
        &self,
        label: &'static str,
        work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<DriveFilesEvent> + Send + 'static,
    ) {
        if !crate::account_manager::is_safe_uin(&self.user_uin) {
            return;
        }
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        crate::store_jobs::shared().submit(crate::store::db_path_for_account(&uin), label, move |store| {
            let event = work(&store.conn)?;
            let _ = tx.send(GuiEvent::DriveFiles { uin, event });
            ctx.request_repaint();
            Ok(())
        });
    }

    /// Change the catalogue, then let the uploader look again.
    fn change_drive_files(&self, work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<()> + Send + 'static) {
        self.drive_store_job("gui::drive_files_change", move |conn| {
            work(conn)?;
            wake(false);
            Ok(DriveFilesEvent::Changed(None))
        });
    }

    /// Lines for the files of the open conversation, read again when something changed. `None`
    /// while the store is off.
    pub(super) fn drive_file_lines(&mut self, ctx: &egui::Context, thread_id: &str, version: u64) -> Option<FileLines> {
        let Some(store) = self.active_store() else {
            if self.drive_files.asked.take().is_some() {
                ctx.data_mut(|d| d.remove::<Arc<HashSet<String>>>(Id::unique(UPLOADABLE)));
            }
            return None;
        };
        let key = (thread_id.to_owned(), version, self.drive_files.rev);
        if self.drive_files.asked.as_ref() != Some(&key) {
            self.drive_files.asked = Some(key);
            let thread_id = thread_id.to_owned();
            self.drive_store_job("gui::drive_files_thread", move |conn| {
                let files = drive_store::thread_files(conn, &thread_id)?;
                Ok(DriveFilesEvent::Thread { thread_id, files })
            });
        }
        let files = self.open_thread_files(thread_id)?;
        Some(FileLines { store, files, uploading: locked(&UPLOADING).clone() })
    }

    fn open_thread_files(&self, thread_id: &str) -> Option<Arc<ThreadFiles>> {
        self.drive_files.thread.as_ref().filter(|(id, _)| id == thread_id).map(|(_, files)| files.clone())
    }

    /// Upload the file of a message now, whatever the settings say.
    pub(super) fn upload_message_file(&mut self, msg_id: &str) {
        let id = msg_id.to_owned();
        self.change_drive_files(move |conn| drive_store::request(conn, &id).map(|_| ()));
        self.show_toast("Tệp sẽ được lưu lên Google Drive");
    }

    pub(super) fn skip_message_file(&mut self, msg_id: &str) {
        let id = msg_id.to_owned();
        self.change_drive_files(move |conn| drive_store::give_up(conn, &id, ""));
    }

    fn choose_drive_files(&mut self, thread_id: &str, choice: Option<Choice>) {
        let id = thread_id.to_owned();
        if choice == Some(Choice::Never) {
            stop();
        }
        self.change_drive_files(move |conn| drive_store::set_choice(conn, &id, choice));
    }

    fn drive_scope(&mut self, store: &FileStore, choice: Option<Choice>, thread_id: &str, is_group: bool) -> Option<Scope> {
        self.publish_drive_inbox();
        let inbox = locked(&INBOX);
        let inbox = inbox.as_ref().filter(|inbox| inbox.known || !inbox.split)?;
        Some(inbox.scope(store, choice, thread_id, is_group))
    }

    /// The question at the top of a conversation whose files wait for a decision.
    pub(super) fn drive_question_strip(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str, is_group: bool) {
        let Some(files) = self.open_thread_files(thread_id) else { return };
        let waiting = files.files.values().any(|s| matches!(s, FileState::Waiting { .. }));
        if files.choice.is_some() || !waiting {
            return;
        }
        let Some(store) = self.active_store() else { return };
        if self.drive_scope(&store, None, thread_id, is_group) != Some(Scope::Ask) {
            return;
        }
        let mut choice = None;
        egui::Frame::new()
            .fill(pal.soft_tint(pal.primary))
            .inner_margin(Margin::symmetric(16, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(lucide::CLOUD).role(TextRole::Title).color(pal.link_text));
                    let who = if is_group { "nhóm này" } else { "cuộc trò chuyện này" };
                    let title = format!("Lưu ảnh và tệp của {who} lên Google Drive?");
                    ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary).strong());
                });
                let detail = "Chưa lưu thì tệp có thể hết hạn trên Zalo và không mở lại được. Đổi lại trong Thông tin hội thoại.";
                ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_secondary));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (label, answer) in
                        [("Luôn lưu", Choice::Always), ("Không lưu", Choice::Never), ("Để sau", Choice::Later)]
                    {
                        let button = if answer == Choice::Always { settings_btn_primary } else { settings_btn_secondary };
                        if button(ui, label, pal).clicked() {
                            choice = Some(answer);
                        }
                    }
                });
            });
        if choice.is_some() {
            self.choose_drive_files(thread_id, choice);
        }
    }

    /// Section of the info panel: the choice of this conversation and what it holds.
    pub(super) fn drive_files_section(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, thread_id: &str, is_group: bool) {
        let Some(store) = self.active_store() else { return };
        let Some(files) = self.open_thread_files(thread_id) else { return };
        let by_tab = match self.drive_scope(&store, None, thread_id, is_group) {
            Some(Scope::New | Scope::All) => "Đang tự động lưu",
            Some(Scope::Ask) => "Hỏi trước khi lưu",
            Some(Scope::Never) => "Đang không lưu",
            None => "Đang chờ danh sách hội thoại",
        };
        let choice = files.choice.filter(|choice| *choice != Choice::Later);
        let mut picked = None;
        egui::Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            let width = ui.available_width();
            ui.label(
                RichText::new(format!("{} Lưu tệp lên Drive", lucide::CLOUD))
                    .role(TextRole::Body)
                    .color(pal.text_primary)
                    .strong(),
            );
            ui.add_space(4.0);
            for (value, title, detail) in [
                (None, "Theo cài đặt chung", by_tab),
                (Some(Choice::Always), "Luôn lưu", "Cả tệp cũ còn tải được từ Zalo"),
                (Some(Choice::Never), "Không lưu", "Tệp đã lên Drive vẫn giữ"),
            ] {
                if settings_radio_row(ui, width, choice == value, title, Some(detail), pal) && choice != value {
                    picked = Some(value);
                }
            }
            let stored: Vec<u64> = files
                .files
                .values()
                .filter_map(|s| if let FileState::Stored { bytes } = s { Some(*bytes) } else { None })
                .collect();
            let line = format!("Trên Drive: {} tệp · {}", stored.len(), format_bytes(stored.iter().sum()));
            ui.add_space(4.0);
            ui.label(RichText::new(line).role(TextRole::Caption).color(pal.text_muted));
        });
        if let Some(choice) = picked {
            self.choose_drive_files(thread_id, choice);
        }
    }

    /// Settings of the store, below those of the backup.
    pub(super) fn drive_files_card(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView, idle: bool) {
        if view.destination != Destination::Drive && !view.files.enabled {
            return;
        }
        let store = &view.files;
        let mut change: Option<Change> = None;
        settings_card_frame(pal).show(ui, |ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(idle, |ui| {
                let mut on = store.enabled;
                let title = "Lưu ảnh, video và tệp lên Drive";
                let detail = "Đã mã hóa trước khi rời máy. Để tệp còn mở được khi Zalo hết hạn hoặc khi đổi máy.";
                if settings_toggle_row(ui, card_w, title, Some(detail), &mut on, pal).changed() {
                    if on {
                        self.start_keeping_files(false);
                    } else {
                        stop();
                        change = Some(Box::new(|s| s.enabled = false));
                    }
                }
                self.drive_start_over(ui, pal, card_w);
                if !store.enabled {
                    return;
                }
                settings_row_divider(ui, card_w, pal);
                self.drive_totals_row(ui, pal, card_w, view);
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Khi nào tải lên");
                heading(ui, pal, "Khi nào tải lên", "Ứng dụng cần đang mở.");
                let options =
                    [(When::Now, "Ngay khi nhận hoặc gửi"), (When::Daily, "Hằng ngày"), (When::Manual, "Chỉ khi tôi bấm")];
                if let Some(when) = pills(ui, pal, store.when, &options) {
                    change = Some(Box::new(move |s| s.when = when));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Cuộc trò chuyện nào");
                heading(ui, pal, "Cuộc trò chuyện nào", "Đổi riêng cho từng cuộc trò chuyện trong Thông tin hội thoại.");
                let (first, second) = if self.settings.split_priority_inbox {
                    ("Cá nhân và nhóm trong mục Ưu tiên", "Mọi cuộc trò chuyện trong mục Khác")
                } else {
                    ("Cá nhân", "Nhóm")
                };
                let rules = [(Rule::Auto, "Tự động lưu"), (Rule::Ask, "Hỏi trước"), (Rule::Never, "Không lưu")];
                ui.label(RichText::new(first).role(TextRole::Label).color(pal.text_secondary));
                if let Some(rule) = pills(ui, pal, store.priority, &rules) {
                    change = Some(Box::new(move |s| s.priority = rule));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(second).role(TextRole::Label).color(pal.text_secondary));
                if let Some(rule) = ui.push_id("other", |ui| pills(ui, pal, store.other, &rules)).inner {
                    change = Some(Box::new(move |s| s.other = rule));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Tệp lớn");
                heading(ui, pal, "Tệp lớn hơn", "Tệp lớn tốn nhiều dung lượng Drive và thời gian tải.");
                let sizes = [(50, "50 MB"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB")];
                if let Some(size) = pills(ui, pal, store.large_mb, &sizes) {
                    change = Some(Box::new(move |s| s.large_mb = size));
                }
                ui.add_space(6.0);
                let options = [(Large::Ask, "Hỏi tôi"), (Large::Always, "Luôn tải lên"), (Large::Skip, "Bỏ qua")];
                if let Some(large) = pills(ui, pal, store.large, &options) {
                    change = Some(Box::new(move |s| s.large = large));
                }
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Loại tệp");
                ui.label(RichText::new("Loại tệp").role(TextRole::Body).color(pal.text_primary).strong());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    use drive_store::Kind;
                    for (label, kind) in
                        [("Ảnh", Kind::Photo), ("Video", Kind::Video), ("Tài liệu", Kind::Document), ("Ghi âm", Kind::Voice)]
                    {
                        let mut on = store.wants(kind);
                        let label = RichText::new(label).role(TextRole::Body).color(pal.text_primary);
                        if ui.checkbox(&mut on, label).changed() {
                            change = Some(Box::new(move |s| s.set_wanted(kind, on)));
                        }
                        ui.add_space(12.0);
                    }
                });
            });
        });
        if let Some(change) = change {
            if self.change_backup(|c| change(&mut c.files)) {
                self.drive_files.rev += 1;
                wake(false);
            }
        }
        ui.add_space(10.0);
    }

    fn drive_totals_row(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32, view: &AutoBackupView) {
        if self.drive_files.totals_rev != Some(self.drive_files.rev) {
            self.drive_files.totals_rev = Some(self.drive_files.rev);
            self.publish_drive_inbox();
            let (store, inbox) = (view.files.clone(), locked(&INBOX).clone().unwrap_or_default());
            self.drive_store_job("gui::drive_files_totals", move |conn| {
                let choices = drive_store::choices(conn)?;
                let scope = |thread: &str, is_group| inbox.scope(&store, choices.get(thread).copied(), thread, is_group);
                Ok(DriveFilesEvent::Totals(drive_store::totals(conn, &store, &scope)?))
            });
        }
        let totals = self.drive_files.totals.clone().unwrap_or_default();
        let title = format!("{} tệp · {} trên Drive", totals.stored, format_bytes(totals.bytes));
        let detail = match (&self.drive_files.error, totals.waiting) {
            _ if !view.keeps_files() => "Đang dừng. Hãy bật sao lưu và kết nối Google Drive để tiếp tục.".to_owned(),
            (Some(error), waiting) => format!("{error}. Còn {waiting} tệp đang chờ, không tệp nào bị xóa."),
            (None, 0) => "Không có tệp nào đang chờ tải lên".to_owned(),
            (None, waiting) => format!("Còn {waiting} tệp đang chờ tải lên"),
        };
        let button = if self.drive_files.error.is_some() { "Thử lại" } else { "Tải lên ngay" };
        ui.add_enabled_ui(view.keeps_files() && totals.waiting > 0, |ui| {
            if super::backup_page::button_row(ui, pal, card_w, &title, &detail, button) {
                self.change_drive_files(drive_store::retry_now);
                wake(true);
                self.show_toast("Đang tải các tệp đang chờ lên Google Drive");
            }
        });
    }

    fn start_keeping_files(&mut self, start_over: bool) {
        self.start_backup_task(super::backup_page::Task::Files, "Đang bật lưu tệp…", |operation| {
            WorkerCmd::KeepFiles { start_over, operation }
        });
    }

    /// Way out when the store on Drive cannot be used from here.
    fn drive_start_over(&mut self, ui: &mut egui::Ui, pal: &ThemePalette, card_w: f32) {
        let Some(reason) = self.local_backup.files_refused.clone() else { return };
        settings_row_divider(ui, card_w, pal);
        ui.label(RichText::new(reason).role(TextRole::Body).color(pal.warning_fg));
        ui.add_space(4.0);
        let detail = "Kho mới bắt đầu trống. Các tệp đã lưu trước đó vẫn nằm trên Drive nhưng máy này sẽ không mở được.";
        ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if settings_btn_danger(ui, "Bắt đầu kho mới", pal).clicked() {
                self.start_keeping_files(true);
            }
            if settings_btn_secondary(ui, "Để sau", pal).clicked() {
                self.local_backup.files_refused = None;
            }
        });
    }
}

fn heading(ui: &mut egui::Ui, pal: &ThemePalette, title: &str, detail: &str) {
    ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary).strong());
    ui.add_space(2.0);
    ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
    ui.add_space(6.0);
}

fn pills<T: Copy + PartialEq>(ui: &mut egui::Ui, pal: &ThemePalette, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (value, label) in options {
            if settings_pill_btn(ui, label, *value == current, pal).clicked() {
                picked = Some(*value);
            }
        }
    });
    picked.filter(|value| *value != current)
}
