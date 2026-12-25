//! Chat files on Google Drive in the interface: the line under a file, the question for a
//! conversation in "Khác", its choice in the info panel and the settings card. The work itself
//! lives in [`crate::app_core::drive_files`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::modals::{
    settings_btn_danger, settings_btn_primary, settings_btn_secondary, settings_card_frame,
    settings_pill_btn, settings_radio_row, settings_row_divider, settings_scroll_anchor,
    settings_toggle_row,
};
use super::*;
use crate::app_core::drive_files::*;
use crate::auto_backup::{AutoBackupView, Destination};
use crate::drive_backup::RECONNECT;
use crate::drive_fetch;
use crate::drive_local;
use crate::drive_store::{self, Choice, FileState, FileStore, Inbox, Keep, Large, RowState, Rule, Scope, ThreadFiles, Totals, When};
use crate::drive_sync::Uploading;
use crate::storage_manager::format_bytes;

/// Egui data slot with the messages of the open chat whose file can be asked onto Drive.
const UPLOADABLE: &str = "drive_uploadable_messages";
/// Egui data slot with the messages of the open chat whose stored file is also here, and whether
/// it always stays.
const KEPT_HERE: &str = "drive_files_kept_here";
/// Egui data slot with the messages of the open chat whose file is on Drive.
const ON_DRIVE: &str = "drive_stored_messages";
const KEPT: &str = "Tệp sẽ luôn được giữ trên máy này";
const LARGE_HINT: &str = "Đổi cách xử lý tệp lớn trong Cài đặt → Sao lưu.";

/// Whether the file of this message in the open chat is on Drive.
pub(super) fn is_on_drive(ctx: &egui::Context, msg_id: &str) -> bool {
    ctx.data(|d| d.get_temp::<Arc<HashSet<String>>>(Id::unique(ON_DRIVE)))
        .is_some_and(|ids| ids.contains(msg_id))
}

/// Whether the stored file of this message in the open chat always stays on this machine; `None`
/// when it has no copy here.
pub(super) fn kept_here(ctx: &egui::Context, msg_id: &str) -> Option<bool> {
    ctx.data(|d| d.get_temp::<Arc<HashMap<String, bool>>>(Id::unique(KEPT_HERE)))
        .and_then(|ids| ids.get(msg_id).copied())
}

/// What the tabs were read from: their revision, whether there are two, whether they are known.
type InboxRev = (u64, bool, bool);

/// State of the signed-in account.
#[derive(Default)]
pub(super) struct DriveFiles {
    inbox_known: bool,
    /// What [`INBOX`] was last made from.
    inbox_rev: Option<InboxRev>,
    /// Bumped when stored files or choices change.
    rev: u64,
    thread: Option<(String, Arc<ThreadFiles>)>,
    /// What `thread` was read for: conversation, messages, [`Self::rev`], writes, tabs. A message
    /// is on screen before it is stored, so its file is known only after a write.
    asked: Option<(String, u64, u64, u64, Option<InboxRev>)>,
    /// Files whose upload waits for the store to be set up.
    setup: Option<Vec<String>>,
    /// Turn the store on as soon as backups run on Drive.
    turn_on: bool,
    totals: Option<Totals>,
    totals_rev: Option<u64>,
    error: Option<String>,
    /// Copies stay because no backup carries their key and catalogue.
    needs_backup: bool,
    pub(super) storage: super::drive_storage::Storage,
}

/// Whether the menu of this message offers the upload.
pub(super) fn is_uploadable(ctx: &egui::Context, msg_id: &str) -> bool {
    ctx.data(|d| d.get_temp::<Arc<HashSet<String>>>(Id::unique(UPLOADABLE)))
        .is_some_and(|ids| ids.contains(msg_id))
}

/// A change of the settings picked on the card.
type Change = Box<dyn FnOnce(&mut FileStore)>;

/// What the line of a file asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum FileLineAction {
    /// Put the files of these messages on Drive.
    Upload(Vec<String>),
    /// Leave the files of these messages out, also while one goes up.
    Skip(Vec<String>),
    /// Stop bringing back the files of these messages.
    Stop(Vec<String>),
}

/// The button that goes with a [`Status`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Offer {
    Upload,
    /// Upload or leave out a large file.
    Large,
    Retry,
    StopUpload,
    StopFetch,
}

impl Offer {
    fn label(self) -> &'static str {
        match self {
            Self::Upload | Self::Large => "Lưu lên Drive",
            Self::Retry => "Thử lại",
            Self::StopUpload | Self::StopFetch => "Dừng",
        }
    }

    fn action(self, ids: Vec<String>) -> FileLineAction {
        match self {
            Self::Upload | Self::Large | Self::Retry => FileLineAction::Upload(ids),
            Self::StopUpload => FileLineAction::Skip(ids),
            Self::StopFetch => FileLineAction::Stop(ids),
        }
    }
}

/// Where the files of one message or album are.
pub(super) struct Status {
    icon: &'static str,
    pub(super) line: String,
    color: Color32,
    offer: Option<Offer>,
    /// Messages the button works on.
    ids: Vec<String>,
}

impl Status {
    /// Icon and line, for a row that has no room for the button's label.
    pub(super) fn text(&self) -> RichText {
        RichText::new(format!("{} {}", self.icon, self.line)).role(TextRole::Caption).color(self.color)
    }

    /// The upload of the file, when it is the thing to do.
    pub(super) fn upload(&self) -> Option<FileLineAction> {
        let offer = self.offer.filter(|offer| matches!(offer, Offer::Upload | Offer::Large | Offer::Retry))?;
        Some(offer.action(self.ids.clone()))
    }
}

/// Egui data slot with the [`FileLines`] of the open chat, for the document cards.
const LINES: &str = "drive_file_lines";

/// What the chat needs to draw the line of each file.
pub(super) struct FileLines {
    /// `None` while the store is off.
    store: Option<FileStore>,
    files: Arc<ThreadFiles>,
    uploading: Option<Uploading>,
    /// Messages whose card already shows the line.
    in_card: Mutex<HashSet<String>>,
}

/// Lines of the open chat.
pub(super) fn lines(ctx: &egui::Context) -> Option<Arc<FileLines>> {
    ctx.data(|d| d.get_temp::<Arc<FileLines>>(Id::unique(LINES)))
}

/// Last row of a document card: where the file is and what can be done about it.
pub(super) fn card_line(ui: &mut egui::Ui, pal: &ThemePalette, msg_id: &str) -> Option<FileLineAction> {
    let lines = lines(ui.ctx())?;
    let status = lines.status(pal, &[msg_id])?;
    locked(&lines.in_card).insert(msg_id.to_owned());
    let mut action = None;
    ui.add_space(6.0);
    let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, CornerRadius::ZERO, pal.border);
    ui.add_space(4.0);
    let row = Vec2::new(ui.available_width(), 28.0);
    ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(offer) = status.offer {
            let (ink, fill) = if matches!(offer, Offer::StopUpload | Offer::StopFetch) {
                (pal.text_primary, pal.bg_elevated)
            } else {
                (pal.primary_hover, pal.soft_tint(pal.primary))
            };
            let label = match offer {
                Offer::Upload | Offer::Large => format!("{} {}", lucide::CLOUD_UPLOAD, offer.label()),
                _ => offer.label().to_owned(),
            };
            let button = egui::Button::new(RichText::new(label).role(TextRole::Label).color(ink).strong())
                .fill(fill)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(0.0, 28.0));
            if ui.add(button).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                action = Some(offer.action(status.ids.clone()));
            }
            if offer == Offer::Large {
                let skip = RichText::new("Bỏ qua").role(TextRole::Label).color(pal.text_secondary);
                if ui.add(egui::Button::new(skip).frame(false)).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    action = Some(FileLineAction::Skip(status.ids.clone()));
                }
            }
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let label = ui.add(egui::Label::new(status.text()).truncate().show_tooltip_when_elided(false));
            label.on_hover_text(if status.offer == Some(Offer::Large) { LARGE_HINT } else { &status.line });
        });
    });
    action
}

impl FileLines {
    /// How long the copies of `ids` stay on this machine, once all of them are here.
    fn kept(&self, ids: &[&str]) -> String {
        let Some(copies) = ids.iter().map(|id| self.files.local.get(*id)).collect::<Option<Vec<_>>>() else {
            return String::new();
        };
        if copies.iter().all(|copy| copy.pinned) {
            return " · Luôn giữ trên máy".into();
        }
        let left = |copy: &&drive_local::LocalCopy| {
            let store = self.store.as_ref()?;
            drive_local::days_left(store, copy.opened, crate::login::unix_now()).filter(|_| store.keep != Keep::Now)
        };
        match copies.iter().filter(|copy| !copy.pinned).map(left).min().flatten() {
            Some(days) => format!(" · Giữ trên máy {days} ngày"),
            _ => " · Có trên máy".into(),
        }
    }

    /// Where the files of `ids` are, the messages of one row; `None` when none of them has a file.
    pub(super) fn status(&self, pal: &ThemePalette, ids: &[&str]) -> Option<Status> {
        let row = self.files.row(self.store.as_ref(), ids)?;
        let every = || ids.iter().map(|id| (*id).to_owned()).collect();
        let status = |icon, line, color, offer, ids| Some(Status { icon, line, color, offer, ids });
        let fetching = {
            let list = locked(&FETCHING);
            let mine = list.iter().filter(|f| ids.contains(&f.msg_id.as_str()));
            mine.map(|f| (f.done, f.total)).reduce(|a, b| (a.0 + b.0, a.1 + b.1))
        };
        if let Some((done, total)) = fetching {
            let line = format!("Đang tải từ Drive… {}%", share(done, total));
            return status(lucide::CLOUD, line, pal.link_text, Some(Offer::StopFetch), every());
        }
        if let Some(upload) = self.uploading.as_ref().filter(|u| ids.contains(&u.msg_id.as_str())) {
            let line = format!("Đang lưu lên Drive… {}%", percent(upload));
            return status(lucide::CLOUD, line, pal.link_text, Some(Offer::StopUpload), vec![upload.msg_id.clone()]);
        }
        let part = match row.bytes {
            _ if row.stored > 0 && row.stored < row.total => format!("{}/{} tệp trên Drive · ", row.stored, row.total),
            Some(bytes) => format!("{} · ", format_bytes(bytes)),
            None => String::new(),
        };
        let warn = (lucide::ALERT_TRIANGLE, pal.warning_fg);
        let ((icon, color), line, offer) = match row.state {
            RowState::Stored => {
                let kept = if self.store.is_some() { self.kept(ids) } else { String::new() };
                ((lucide::CLOUD, pal.text_muted), format!("{part}Trên Drive{kept}"), None)
            }
            RowState::Expired if row.total == 1 => (warn, "Đã hết hạn trên Zalo, không lưu được nữa".to_owned(), None),
            RowState::Expired => {
                (warn, format!("{part}{} tệp đã hết hạn trên Zalo", row.total - row.stored), None)
            }
            RowState::Large => (warn, format!("{part}Tệp lớn, chưa lưu lên Drive"), Some(Offer::Large)),
            RowState::Failed(error) => (warn, format!("Chưa lưu được: {error}"), Some(Offer::Retry)),
            RowState::Queued { soon } => {
                ((lucide::CLOCK, pal.text_muted), format!("{part}Đang chờ tải lên"), (!soon).then_some(Offer::Upload))
            }
            RowState::Missing => {
                ((lucide::CLOUD_OFF, pal.text_muted), format!("{part}Chưa lưu lên Drive"), Some(Offer::Upload))
            }
        };
        status(icon, line, color, offer, row.ids)
    }

    /// Draw the state of the files of `ids`, the messages of one row, below them. Their buttons to
    /// upload only show under the pointer: a chat can be full of pictures.
    pub(super) fn show(&self, ui: &mut egui::Ui, pal: &ThemePalette, ids: &[&str], outgoing: bool) -> Option<FileLineAction> {
        if ids.iter().any(|id| locked(&self.in_card).contains(*id)) {
            return None;
        }
        let status = self.status(pal, ids).filter(|status| self.store.is_some() || status.offer.is_none())?;
        let hovered = ui.rect_contains_pointer(ui.min_rect().expand2(Vec2::new(0.0, 24.0)));
        let mut action = None;
        let align = if outgoing { Align::Max } else { Align::Min };
        ui.with_layout(Layout::top_down(align), |ui| {
            ui.set_max_width(ui.available_width() - 16.0);
            let margin = if outgoing { Margin::same(2) } else { Margin { left: 44, right: 2, top: 2, bottom: 2 } };
            egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                if status.offer == Some(Offer::Large) {
                    ui.label(status.text());
                    ui.label(RichText::new(LARGE_HINT).role(TextRole::Caption).color(pal.text_muted));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if settings_btn_primary(ui, "Lưu lên Drive", pal).clicked() {
                            action = Some(FileLineAction::Upload(status.ids.clone()));
                        }
                        if settings_btn_secondary(ui, "Bỏ qua", pal).clicked() {
                            action = Some(FileLineAction::Skip(status.ids.clone()));
                        }
                    });
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(status.text());
                    let Some(offer) = status.offer.filter(|offer| hovered || *offer != Offer::Upload) else { return };
                    let label = RichText::new(offer.label()).role(TextRole::Caption).color(pal.link_text).strong();
                    let link = ui.add(egui::Label::new(label).sense(Sense::click()));
                    if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        action = Some(offer.action(status.ids.clone()));
                    }
                });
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
        stop_fetching(None);
        self.repaint_ctx.data_mut(|d| {
            d.remove::<Arc<HashSet<String>>>(Id::unique(ON_DRIVE));
            d.remove::<Arc<HashMap<String, bool>>>(Id::unique(KEPT_HERE));
        });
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
                let on = self.active_store().is_some();
                let stored: HashSet<String> =
                    files.files.iter().filter(|(_, s)| on && !can_ask(s)).map(|(id, _)| id.clone()).collect();
                let kept: HashMap<String, bool> = files.local.values().map(|copy| (copy.msg_id.clone(), copy.pinned)).collect();
                self.repaint_ctx.data_mut(|d| {
                    d.insert_temp(Id::unique(KEPT_HERE), Arc::new(kept));
                    d.insert_temp(Id::unique(UPLOADABLE), Arc::new(ids));
                    d.insert_temp(Id::unique(ON_DRIVE), Arc::new(stored));
                });
                self.drive_files.thread = Some((thread_id, Arc::new(files)));
            }
            DriveFilesEvent::Totals(totals) => self.drive_files.totals = Some(totals),
            DriveFilesEvent::Local => self.drive_files.rev += 1,
            DriveFilesEvent::Swept(done) => {
                self.drive_files.needs_backup = done.needs_backup;
                self.drive_files.rev += u64::from(done.removed > 0);
            }
            DriveFilesEvent::Storage(event) => self.on_drive_storage_event(event),
            DriveFilesEvent::Opened(Ok(path)) => {
                self.drive_files.rev += 1;
                self.open_fetched(&path);
            }
            DriveFilesEvent::Opened(Err(error)) => self.report_fetch_error(error),
            DriveFilesEvent::Picture { key, url, error } => {
                if let Some(error) = error {
                    self.report_fetch_error(error);
                }
                self.retry_picture(key, url);
            }
            DriveFilesEvent::Kept(done) => {
                self.drive_files.rev += 1;
                match done {
                    Ok(()) => self.show_toast(KEPT),
                    Err(error) => self.report_fetch_error(error),
                }
            }
            DriveFilesEvent::PlaybackFailed { url, error } => {
                if let Some(player) = self.acct.dialogs.video_player.as_mut().filter(|player| player.url == url) {
                    player.is_downloading = false;
                    player.play_on_download = false;
                }
                self.report_fetch_error(error);
            }
        }
    }

    pub(super) fn report_fetch_error(&mut self, error: String) {
        if error == crate::local_backup::CANCELLED {
            self.show_toast("Đã dừng tải tệp");
        } else {
            self.show_error_toast(error, None);
        }
    }

    fn open_fetched(&mut self, path: &Path) {
        let shown = path.display().to_string();
        if drive_fetch::may_run(&shown) {
            reveal_in_file_manager(&shown);
            self.show_toast("Tệp này có thể chạy chương trình, nên ứng dụng chỉ mở thư mục chứa tệp");
        } else if let Err(error) = open_external_url(&shown) {
            self.show_error_toast(error, None);
        }
    }

    fn retry_picture(&mut self, key: String, url: String) {
        self.failed_stickers.remove(&key);
        self.loading_stickers.remove(&key);
        // The server's picture of a pixel or two, which stands for "none".
        if self.sticker_textures.get(&key).is_some_and(|tex| tex.resolution()[0].min(tex.resolution()[1]) <= 2) {
            self.sticker_textures.remove(&key);
        }
        self.request_sticker_image(key, url);
        self.repaint_ctx.request_repaint();
    }

    /// The user asked for a picture that did not load: from Drive when it is there, else from
    /// Zalo again.
    pub(super) fn ask_picture_again(&mut self, key: String, url: String) {
        let cache = crate::account_manager::ensure_owner_image_cache_path(&self.user_uin, &key);
        let Some(target) = cache.filter(|_| key.starts_with("thumb_")) else {
            self.retry_picture(key, url);
            return;
        };
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        in_background(move || async move {
            let error = Ask::picture(&url).save(target).await.err();
            let _ = tx.send(GuiEvent::DriveFiles { uin, event: DriveFilesEvent::Picture { key, url, error } });
            ctx.request_repaint();
        });
    }

    /// Get a video or voice message to `target`: from Drive, else from Zalo. `then` runs once it
    /// is there.
    pub(super) fn fetch_playback(&self, ask: Ask, target: PathBuf, max: u64, then: impl FnOnce(&Path) + Send + 'static) {
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        in_background(move || async move {
            let url = ask.wanted.url.clone();
            let done = match ask.save(target.clone()).await {
                Ok(Some(_)) => Ok(()),
                Err(error) if error == crate::local_backup::CANCELLED => Err(error),
                from_drive => download_playback(&url, &target, max).await.map_err(|error| from_drive.err().unwrap_or(error)),
            };
            match done {
                Ok(()) => {
                    then(&target);
                    let _ = tx.send(GuiEvent::DriveFiles { uin, event: DriveFilesEvent::Local });
                }
                Err(error) => {
                    let event = DriveFilesEvent::PlaybackFailed { url, error };
                    let _ = tx.send(GuiEvent::DriveFiles { uin, event });
                }
            }
            ctx.request_repaint();
        });
    }

    /// Queue `work` on the store writer and hand its answer back as an event.
    pub(super) fn drive_store_job(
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

    /// Note where the attachment at `url` was saved, so that it goes to Drive from there.
    pub(super) fn remember_saved_file(&self, url: &str, path: &str) {
        if url.starts_with("http") {
            let (url, path) = (url.to_owned(), PathBuf::from(path));
            self.drive_store_job("gui::drive_files_source", move |conn| {
                drive_store::remember_source(conn, &[&url], &path)?;
                wake(false);
                Ok(DriveFilesEvent::Local)
            });
        }
    }

    /// Change the catalogue, then let the uploader look again.
    fn change_drive_files(&self, work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<()> + Send + 'static) {
        self.drive_store_job("gui::drive_files_change", move |conn| {
            work(conn)?;
            wake(false);
            Ok(DriveFilesEvent::Changed(None))
        });
    }

    /// Lines for the files of the open conversation, read again when something changed. `None` in
    /// an app without Google Drive.
    pub(super) fn drive_file_lines(
        &mut self,
        ctx: &egui::Context,
        thread_id: &str,
        is_group: bool,
        version: u64,
    ) -> Option<Arc<FileLines>> {
        let store = self.active_store();
        let usable = store.is_some() || (self.is_logged_in && crate::drive_backup::Credentials::built_in().is_some());
        let lines = usable.then(|| self.read_file_lines(store, thread_id, is_group, version)).flatten();
        ctx.data_mut(|d| match &lines {
            Some(lines) => {
                d.insert_temp(Id::unique(LINES), lines.clone());
            }
            None => d.remove::<Arc<FileLines>>(Id::unique(LINES)),
        });
        lines
    }

    fn read_file_lines(
        &mut self,
        store: Option<FileStore>,
        thread_id: &str,
        is_group: bool,
        version: u64,
    ) -> Option<Arc<FileLines>> {
        self.publish_drive_inbox();
        let written = crate::persist_queue::settled();
        let key = (thread_id.to_owned(), version, self.drive_files.rev, written, self.drive_files.inbox_rev);
        if self.drive_files.asked.as_ref() != Some(&key) {
            self.drive_files.asked = Some(key);
            let thread_id = thread_id.to_owned();
            let media = crate::storage_manager::media_account_dir(&self.user_uin);
            let (inbox, store) = (locked(&INBOX).clone(), store.clone());
            self.drive_store_job("gui::drive_files_thread", move |conn| {
                let mut files = drive_store::thread_files(conn, &thread_id)?;
                if let Some(store) = store {
                    let copies = drive_local::copies(conn, &media, Some(&thread_id))?;
                    files.local = copies.into_iter().map(|copy| (copy.msg_id.clone(), copy)).collect();
                    let scope = inbox.map_or(Scope::Ask, |inbox| inbox.scope(&store, files.choice, &thread_id, is_group));
                    files.queued = drive_store::queued(conn, &store, &thread_id, scope)?;
                }
                Ok(DriveFilesEvent::Thread { thread_id, files })
            });
        }
        let files = self.open_thread_files(thread_id)?;
        let uploading = store.as_ref().and_then(|_| locked(&UPLOADING).clone());
        Some(Arc::new(FileLines { store, files, uploading, in_card: Mutex::default() }))
    }

    fn open_thread_files(&self, thread_id: &str) -> Option<Arc<ThreadFiles>> {
        self.drive_files.thread.as_ref().filter(|(id, _)| id == thread_id).map(|(_, files)| files.clone())
    }

    pub(super) fn on_file_line(&mut self, action: FileLineAction) {
        match action {
            FileLineAction::Upload(ids) => self.upload_files(ids),
            FileLineAction::Skip(ids) => self.skip_files(ids),
            FileLineAction::Stop(ids) => stop_fetching(Some(&ids)),
        }
    }

    /// Upload the files of these messages now, whatever the settings say. While the store is off,
    /// ask to set it up first.
    pub(super) fn upload_files(&mut self, ids: Vec<String>) {
        if self.active_store().is_none() {
            self.drive_files.setup = Some(ids);
            return;
        }
        self.drive_files.error = None;
        self.request_files(ids);
        self.show_toast("Tệp sẽ được lưu lên Google Drive");
    }

    fn request_files(&self, ids: Vec<String>) {
        self.change_drive_files(move |conn| ids.iter().try_for_each(|id| drive_store::request(conn, id).map(|_| ())));
    }

    fn skip_files(&mut self, ids: Vec<String>) {
        if locked(&UPLOADING).as_ref().is_some_and(|upload| ids.contains(&upload.msg_id)) {
            stop();
        }
        self.change_drive_files(move |conn| ids.iter().try_for_each(|id| drive_store::give_up(conn, id, "")));
    }

    /// The question after "Lưu lên Drive" while the store is off.
    pub(super) fn drive_setup_dialog(&mut self, ctx: &egui::Context, pal: &ThemePalette) {
        if self.drive_files.setup.is_none() {
            return;
        }
        let view = self.saved_backup().unwrap_or_default();
        let auto = if view.files.priority != Rule::Auto {
            ""
        } else if self.settings.split_priority_inbox {
            " Từ lúc bật, ảnh và tệp mới của cá nhân và nhóm trong mục Ưu tiên cũng được tự lưu."
        } else {
            " Từ lúc bật, ảnh và tệp mới của các cuộc trò chuyện cá nhân cũng được tự lưu."
        };
        let ready = view.enabled && view.destination == Destination::Drive && view.drive_email.is_some();
        let need = if ready { "" } else { "\n\nCần kết nối Google Drive và đặt mật khẩu sao lưu trước." };
        let body = format!(
            "Tệp được mã hóa trên máy rồi lưu vào Drive của bạn, để vẫn mở được khi Zalo hết hạn hoặc khi đổi máy.\n\nTệp bạn vừa chọn được lưu ngay sau khi bật.{auto}{need}"
        );
        let spec = super::controls::Confirm {
            title: "Bật lưu tệp lên Google Drive?",
            body: &body,
            confirm: if ready { "Bật" } else { "Thiết lập…" },
            cancel: "Để sau",
            danger: false,
            enabled: true,
            alternate: None,
        };
        let Some(yes) = super::controls::confirm_dialog(ctx, pal, Id::unique("drive_setup_dialog"), &spec) else { return };
        let ids = self.drive_files.setup.take().unwrap_or_default();
        if yes {
            self.request_files(ids);
            self.drive_files.turn_on = true;
            self.open_backup_settings(ready);
        }
    }

    /// Go on with what [`Self::drive_setup_dialog`] began once a backup is on Drive.
    pub(super) fn finish_drive_setup(&mut self) {
        if !self.drive_files.turn_on || self.backup_operation.is_some() || !self.is_logged_in {
            return;
        }
        let Ok(view) = self.saved_backup() else { return };
        if view.files.enabled {
            self.drive_files.turn_on = false;
        } else if view.enabled && view.destination == Destination::Drive && view.drive_email.is_some() && view.last_success > 0 {
            self.drive_files.turn_on = false;
            self.start_keeping_files(false);
        }
    }

    /// Bring the file of a message back from Drive to stay on this machine.
    pub(super) fn fetch_and_keep(&mut self, msg_id: &str, title: &str, ts: i64) {
        let (uin, tx, ctx) = (self.user_uin.clone(), self.event_tx.clone(), self.repaint_ctx.clone());
        let (msg_id, title) = (msg_id.to_owned(), title.to_owned());
        self.show_toast("Đang tải tệp từ Google Drive về máy");
        in_background(move || async move {
            let done = keep_here(&uin, &msg_id, title, ts).await;
            let _ = tx.send(GuiEvent::DriveFiles { uin, event: DriveFilesEvent::Kept(done) });
            ctx.request_repaint();
        });
    }

    /// Keep the copy of a message's file on this machine for good, or let it go in time.
    pub(super) fn keep_message_file(&mut self, msg_id: &str, keep: bool) {
        let id = msg_id.to_owned();
        self.change_drive_files(move |conn| drive_local::set_pinned(conn, &id, keep));
        self.show_toast(if keep { KEPT } else { "Tệp sẽ được dọn theo cài đặt chung" });
    }

    /// Drive can be used again: go on with everything that waits.
    pub(super) fn retry_drive_files(&mut self) {
        self.drive_files.error = None;
        self.change_drive_files(drive_store::retry_now);
    }

    pub(super) fn choose_drive_files(&mut self, thread_id: &str, choice: Option<Choice>) {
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
        let scope = self.drive_scope(&store, choice, thread_id, is_group);
        let (mut picked, mut send) = (None, false);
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
            let here: HashMap<&Path, u64> = files.local.values().map(|copy| (copy.path.as_path(), copy.bytes)).collect();
            let waiting = files.queued.len();
            ui.add_space(6.0);
            for (label, value) in [
                ("Trên Drive", format!("{} tệp · {}", stored.len(), format_bytes(stored.iter().sum()))),
                ("Trên máy này", format!("{} tệp · {}", here.len(), format_bytes(here.values().sum()))),
                ("Đang chờ tải lên", format!("{waiting} tệp")),
            ] {
                ui.horizontal(|ui| {
                    ui.set_width(width);
                    ui.label(RichText::new(label).role(TextRole::Label).color(pal.text_secondary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(value).role(TextRole::Label).color(pal.text_primary).strong());
                    });
                });
            }
            if waiting > 0 {
                ui.add_space(6.0);
                send = settings_btn_primary(ui, format!("Tải lên ngay {waiting} tệp"), pal).clicked();
            }
        });
        if send {
            let (id, scope) = (thread_id.to_owned(), scope.unwrap_or(Scope::Ask));
            self.drive_files.error = None;
            self.change_drive_files(move |conn| drive_store::request_queued(conn, &store, &id, scope));
            self.show_toast("Đang tải các tệp đang chờ lên Google Drive");
        }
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
                settings_row_divider(ui, card_w, pal);
                settings_scroll_anchor(ui, "Giữ bản trên máy sau khi đã lên Drive");
                let detail = "Tính từ lần mở gần nhất. Tệp chưa lên Drive không bao giờ bị xóa.";
                heading(ui, pal, "Giữ bản trên máy sau khi đã lên Drive", detail);
                let options = [(Keep::Now, "Xóa ngay"), (Keep::Week, "7 ngày"), (Keep::Month, "30 ngày"), (Keep::Forever, "Không xóa")];
                if let Some(keep) = pills(ui, pal, store.keep, &options) {
                    SWEEP_NOW.store(true, Ordering::SeqCst);
                    change = Some(Box::new(move |s| s.keep = keep));
                }
                ui.add_space(6.0);
                let detail = format!("{} Không đụng tới thư mục tải về và tệp gốc bạn đã gửi.", lucide::INFO);
                ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
                if self.drive_files.needs_backup && store.keep != Keep::Forever {
                    ui.add_space(6.0);
                    let title = "Chưa thể xóa bớt tệp trên máy";
                    let detail = "Cần một bản sao lưu mới có danh sách và khóa mở tệp trước, để không mất tệp nếu máy hỏng.";
                    if super::backup_page::button_row(ui, pal, card_w, title, detail, "Sao lưu ngay") {
                        self.run_backup(false);
                    }
                }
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
        let reconnect = self.drive_files.error.as_deref() == Some(RECONNECT);
        let button = if reconnect {
            "Kết nối lại"
        } else if self.drive_files.error.is_some() {
            "Thử lại"
        } else {
            "Tải lên ngay"
        };
        settings_scroll_anchor(ui, "Dung lượng trên Drive");
        ui.label(RichText::new(title).role(TextRole::Body).color(pal.text_primary).strong());
        ui.add_space(2.0);
        ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
        ui.add_space(6.0);
        let (mut send, mut manage) = (false, false);
        ui.horizontal(|ui| {
            ui.set_width(card_w);
            ui.add_enabled_ui(view.keeps_files() && (totals.waiting > 0 || reconnect), |ui| {
                send = settings_btn_secondary(ui, button, pal).clicked();
            });
            ui.add_enabled_ui(view.drive_email.is_some(), |ui| {
                manage = settings_btn_secondary(ui, "Quản lý dung lượng…", pal).clicked();
            });
        });
        if send && reconnect {
            self.connect_drive(false);
        } else if send {
            self.retry_drive_files();
            wake(true);
            self.show_toast("Đang tải các tệp đang chờ lên Google Drive");
        }
        if manage {
            self.open_drive_storage();
        }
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
        ui.label(RichText::new(&reason).role(TextRole::Body).color(pal.warning_fg));
        ui.add_space(4.0);
        let detail = "Kho mới bắt đầu trống. Các tệp đã lưu trước đó vẫn nằm trên Drive nhưng máy này sẽ không mở được.";
        ui.label(RichText::new(detail).role(TextRole::Caption).color(pal.text_muted));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            self.enter_other_password(ui, pal, &reason);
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
