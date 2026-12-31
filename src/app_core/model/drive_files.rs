//! Chat files on Google Drive as the screens show them: the line under a file, the question for a
//! conversation in "Khác", its choice in the info panel and the settings card. The work itself
//! lives in [`crate::app_core::drive_files`].

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::downloads::{not_fetched, open_fetched, Told};
use super::drive_storage::{Storage, CHOICES};
use crate::account_manager::ensure_owner_image_cache_path;
use crate::app_core::drive_files::{
    in_background, keep_here, locked, percent, remember_saved, share, stop, stop_fetching, wake, Ask, DriveFilesEvent,
    FETCHING, INBOX, SWEEP_NOW, UPLOADING,
};
use crate::app_core::events::{GuiEvent, GuiTx};
use crate::auto_backup::{AutoBackupView, Destination};
use crate::drive_backup::RECONNECT;
use crate::drive_local;
use crate::drive_store::{
    self, Choice, FileState, FileStore, Inbox, Keep, Kind, Large, RowState, Rule, Scope, ThreadFiles, Totals, When,
};
use crate::drive_sync::Uploading;
use crate::storage_manager::format_bytes;
use crate::ui_core::lucide;

pub const LARGE_HINT: &str = "Đổi cách xử lý tệp lớn trong Cài đặt → Sao lưu.";
pub const SKIP: &str = "Bỏ qua";
pub const WILL_UPLOAD: &str = "Tệp sẽ được lưu lên Google Drive";
pub const UPLOADING_ALL: &str = "Đang tải các tệp đang chờ lên Google Drive";
pub const FETCHING_HERE: &str = "Đang tải tệp từ Google Drive về máy";
const KEPT: &str = "Tệp sẽ luôn được giữ trên máy này";
const NOT_KEPT: &str = "Tệp sẽ được dọn theo cài đặt chung";

pub const STORE_TITLE: &str = "Lưu ảnh, video và tệp lên Drive";
pub const STORE_ABOUT: &str = "Đã mã hóa trước khi rời máy. Để tệp còn mở được khi Zalo hết hạn hoặc khi đổi máy.";
pub const START_OVER_ABOUT: &str =
    "Kho mới bắt đầu trống. Các tệp đã lưu trước đó vẫn nằm trên Drive nhưng máy này sẽ không mở được.";
pub const WHEN_ABOUT: &str = "Ứng dụng cần đang mở.";
pub const WHO_ABOUT: &str = "Đổi riêng cho từng cuộc trò chuyện trong Thông tin hội thoại.";
pub const LARGE_ABOUT: &str = "Tệp lớn tốn nhiều dung lượng Drive và thời gian tải.";
pub const KEEP_ABOUT: &str = "Tính từ lần mở gần nhất. Tệp chưa lên Drive không bao giờ bị xóa.";
pub const KEEP_NOTE: &str = "Không đụng tới thư mục tải về và tệp gốc bạn đã gửi.";
pub const NEEDS_BACKUP: &str = "Chưa thể xóa bớt tệp trên máy";
pub const NEEDS_BACKUP_ABOUT: &str =
    "Cần một bản sao lưu mới có danh sách và khóa mở tệp trước, để không mất tệp nếu máy hỏng.";

pub const WHEN: [(When, &str); 3] =
    [(When::Now, "Ngay khi nhận hoặc gửi"), (When::Daily, "Hằng ngày"), (When::Manual, "Chỉ khi tôi bấm")];
pub const RULES: [(Rule, &str); 3] =
    [(Rule::Auto, "Tự động lưu"), (Rule::Ask, "Hỏi trước"), (Rule::Never, "Không lưu")];
/// Sizes in megabytes from which a file is large.
pub const SIZES: [(u32, &str); 4] = [(50, "50 MB"), (100, "100 MB"), (500, "500 MB"), (1024, "1 GB")];
pub const LARGE: [(Large, &str); 3] =
    [(Large::Ask, "Hỏi tôi"), (Large::Always, "Luôn tải lên"), (Large::Skip, "Bỏ qua")];
pub const KINDS: [(&str, Kind); 4] =
    [("Ảnh", Kind::Photo), ("Video", Kind::Video), ("Tài liệu", Kind::Document), ("Ghi âm", Kind::Voice)];
pub const KEEP: [(Keep, &str); 4] =
    [(Keep::Now, "Xóa ngay"), (Keep::Week, "7 ngày"), (Keep::Month, "30 ngày"), (Keep::Forever, "Không xóa")];

/// Which conversations each of the two rules is for.
pub fn rule_names(split: bool) -> (&'static str, &'static str) {
    if split {
        ("Cá nhân và nhóm trong mục Ưu tiên", "Mọi cuộc trò chuyện trong mục Khác")
    } else {
        ("Cá nhân", "Nhóm")
    }
}

/// What background work for the account `uin` answers through.
#[derive(Clone)]
pub struct Reporter {
    uin: String,
    events: GuiTx,
}

impl Reporter {
    pub fn new(uin: &str, events: GuiTx) -> Self {
        Self { uin: uin.to_owned(), events }
    }

    pub fn uin(&self) -> &str {
        &self.uin
    }

    pub fn send(&self, event: DriveFilesEvent) {
        let _ = self.events.send(GuiEvent::DriveFiles { uin: self.uin.clone(), event });
    }

    /// Queue `work` on the store writer and hand its answer back as an event.
    pub fn store_job(
        &self,
        label: &'static str,
        work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<DriveFilesEvent> + Send + 'static,
    ) {
        if !crate::account_manager::is_safe_uin(&self.uin) {
            return;
        }
        let reporter = self.clone();
        crate::store_jobs::shared().submit(crate::store::db_path_for_account(&self.uin), label, move |store| {
            reporter.send(work(&store.conn)?);
            Ok(())
        });
    }

    /// Change the catalogue, then let the uploader look again.
    pub fn change(&self, work: impl FnOnce(&rusqlite::Connection) -> anyhow::Result<()> + Send + 'static) {
        self.store_job("gui::drive_files_change", move |conn| {
            work(conn)?;
            wake(false);
            Ok(DriveFilesEvent::Changed(None))
        });
    }

    /// Note where the attachment at `url` was saved, so that it goes to Drive from there.
    pub fn remember_saved(&self, url: &str, path: &str) {
        let reporter = self.clone();
        remember_saved(&self.uin, url, path, move || reporter.send(DriveFilesEvent::Local));
    }

    /// The user asked for a picture that did not load: from Drive when it is there. Returns whether
    /// an answer will come.
    pub fn ask_picture(&self, key: String, url: String) -> bool {
        let cache = ensure_owner_image_cache_path(&self.uin, &key);
        let Some(target) = cache.filter(|_| key.starts_with("thumb_")) else { return false };
        let reporter = self.clone();
        in_background(move || async move {
            let error = Ask::picture(&url).save(target).await.err();
            reporter.send(DriveFilesEvent::Picture { key, url, error });
        });
        true
    }

    /// Bring the file of a message back from Drive to stay on this machine.
    pub fn fetch_and_keep(&self, msg_id: &str, title: &str, ts: i64) {
        let (reporter, msg_id, title) = (self.clone(), msg_id.to_owned(), title.to_owned());
        in_background(move || async move {
            let done = keep_here(&reporter.uin, &msg_id, title, ts).await;
            reporter.send(DriveFilesEvent::Kept(done));
        });
    }

    /// Keep the copy of a message's file on this machine for good, or let it go in time.
    pub fn keep(&self, msg_id: &str, keep: bool) -> &'static str {
        let id = msg_id.to_owned();
        self.change(move |conn| drive_local::set_pinned(conn, &id, keep));
        if keep {
            KEPT
        } else {
            NOT_KEPT
        }
    }

    /// Set what happens to the files of a conversation.
    pub fn choose(&self, thread_id: &str, choice: Option<Choice>) {
        let id = thread_id.to_owned();
        if choice == Some(Choice::Never) {
            stop();
        }
        self.change(move |conn| drive_store::set_choice(conn, &id, choice));
    }

    fn request(&self, ids: Vec<String>) {
        self.change(move |conn| ids.iter().try_for_each(|id| drive_store::request(conn, id).map(|_| ())));
    }

    fn skip(&self, ids: Vec<String>) {
        if locked(&UPLOADING).as_ref().is_some_and(|upload| ids.contains(&upload.msg_id)) {
            stop();
        }
        self.change(move |conn| ids.iter().try_for_each(|id| drive_store::give_up(conn, id, "")));
    }
}

/// What the line of a file asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileLineAction {
    /// Put the files of these messages on Drive.
    Upload(Vec<String>),
    /// Leave the files of these messages out, also while one goes up.
    Skip(Vec<String>),
    /// Stop bringing back the files of these messages.
    Stop(Vec<String>),
}

/// The button that goes with a [`Status`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Upload,
    /// Upload or leave out a large file.
    Large,
    Retry,
    StopUpload,
    StopFetch,
}

impl Offer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Upload | Self::Large => "Lưu lên Drive",
            Self::Retry => "Thử lại",
            Self::StopUpload | Self::StopFetch => "Dừng",
        }
    }

    pub fn stops(self) -> bool {
        matches!(self, Self::StopUpload | Self::StopFetch)
    }

    pub fn action(self, ids: Vec<String>) -> FileLineAction {
        match self {
            Self::Upload | Self::Large | Self::Retry => FileLineAction::Upload(ids),
            Self::StopUpload => FileLineAction::Skip(ids),
            Self::StopFetch => FileLineAction::Stop(ids),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Working,
    Warning,
}

/// Where the files of one message or album are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub glyph: &'static str,
    pub line: String,
    pub tone: Tone,
    pub offer: Option<Offer>,
    /// Messages the button works on.
    pub ids: Vec<String>,
}

impl Status {
    /// The upload of the file, when it is the thing to do.
    pub fn upload(&self) -> Option<FileLineAction> {
        let offer = self.offer.filter(|offer| matches!(offer, Offer::Upload | Offer::Large | Offer::Retry))?;
        Some(offer.action(self.ids.clone()))
    }

    /// What the line says when pointed at.
    pub fn hint(&self) -> &str {
        if self.offer == Some(Offer::Large) {
            LARGE_HINT
        } else {
            &self.line
        }
    }
}

/// What the chat needs to draw the line of each file.
#[derive(Clone)]
pub struct FileLines {
    /// `None` while the store is off.
    store: Option<FileStore>,
    files: Arc<ThreadFiles>,
    uploading: Option<Uploading>,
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
    pub fn status(&self, ids: &[&str]) -> Option<Status> {
        let row = self.files.row(self.store.as_ref(), ids)?;
        let every = || ids.iter().map(|id| (*id).to_owned()).collect();
        let status = |glyph, line, tone, offer, ids| Some(Status { glyph, line, tone, offer, ids });
        let fetching = {
            let list = locked(&FETCHING);
            let mine = list.iter().filter(|f| ids.contains(&f.msg_id.as_str()));
            mine.map(|f| (f.done, f.total)).reduce(|a, b| (a.0 + b.0, a.1 + b.1))
        };
        if let Some((done, total)) = fetching {
            let line = format!("Đang tải từ Drive… {}%", share(done, total));
            return status(lucide::CLOUD, line, Tone::Working, Some(Offer::StopFetch), every());
        }
        if let Some(upload) = self.uploading.as_ref().filter(|u| ids.contains(&u.msg_id.as_str())) {
            let line = format!("Đang lưu lên Drive… {}%", percent(upload));
            return status(lucide::CLOUD, line, Tone::Working, Some(Offer::StopUpload), vec![upload.msg_id.clone()]);
        }
        let part = match row.bytes {
            _ if row.stored > 0 && row.stored < row.total => format!("{}/{} tệp trên Drive · ", row.stored, row.total),
            Some(bytes) => format!("{} · ", format_bytes(bytes)),
            None => String::new(),
        };
        let warning = |line| (lucide::ALERT_TRIANGLE, Tone::Warning, line);
        let ((glyph, tone, line), offer) = match row.state {
            RowState::Stored => {
                let kept = if self.store.is_some() { self.kept(ids) } else { String::new() };
                ((lucide::CLOUD, Tone::Muted, format!("{part}Trên Drive{kept}")), None)
            }
            RowState::Expired if row.total == 1 => {
                (warning("Đã hết hạn trên Zalo, không lưu được nữa".to_owned()), None)
            }
            RowState::Expired => (warning(format!("{part}{} tệp đã hết hạn trên Zalo", row.total - row.stored)), None),
            RowState::Large => (warning(format!("{part}Tệp lớn, chưa lưu lên Drive")), Some(Offer::Large)),
            RowState::Failed(error) => (warning(format!("Chưa lưu được: {error}")), Some(Offer::Retry)),
            RowState::Queued { soon } => {
                let offer = (!soon).then_some(Offer::Upload);
                ((lucide::CLOCK, Tone::Muted, format!("{part}Đang chờ tải lên")), offer)
            }
            RowState::Missing => {
                ((lucide::CLOUD_OFF, Tone::Muted, format!("{part}Chưa lưu lên Drive")), Some(Offer::Upload))
            }
        };
        status(glyph, line, tone, offer, row.ids)
    }

    /// The same for the line below a row of the chat. While the store is off it only tells where
    /// files are.
    pub fn below(&self, ids: &[&str]) -> Option<Status> {
        self.status(ids).filter(|status| self.store.is_some() || status.offer.is_none())
    }
}

/// What can be done with the files of the open conversation, by message.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct FileMarks {
    uploadable: HashSet<String>,
    on_drive: HashSet<String>,
    kept: HashMap<String, bool>,
}

impl FileMarks {
    /// `on`: the store is on.
    fn of(files: &ThreadFiles, on: bool) -> Self {
        let mut marks = Self::default();
        for (id, state) in &files.files {
            if !matches!(state, FileState::Stored { .. }) {
                marks.uploadable.insert(id.clone());
            } else if on {
                marks.on_drive.insert(id.clone());
            }
        }
        marks.kept = files.local.values().map(|copy| (copy.msg_id.clone(), copy.pinned)).collect();
        marks
    }

    /// Whether the menu of this message offers the upload.
    pub fn is_uploadable(&self, msg_id: &str) -> bool {
        self.uploadable.contains(msg_id)
    }

    /// Whether the file of this message is on Drive.
    pub fn is_on_drive(&self, msg_id: &str) -> bool {
        self.on_drive.contains(msg_id)
    }

    /// Whether the stored file of this message always stays on this machine; `None` when it has no
    /// copy here.
    pub fn kept_here(&self, msg_id: &str) -> Option<bool> {
        self.kept.get(msg_id).copied()
    }
}

/// What the tabs were read from: their revision, whether there are two, whether they are known.
type InboxRev = (u64, bool, bool);

/// Conversation, messages, [`DriveFiles::rev`], writes, tabs, settings.
type LinesKey = (String, u64, u64, u64, Option<InboxRev>, Option<FileStore>);

/// The open conversation: its id, whether it is a group, and the version of its messages.
#[derive(Clone, Copy)]
pub struct OpenThread<'a> {
    pub id: &'a str,
    pub is_group: bool,
    pub version: u64,
}

/// News that the frontend has to act on.
pub enum News {
    Told(Told),
    /// Look for this picture again.
    Picture {
        key: String,
        url: String,
    },
    /// Something else for the frontend that asked.
    Other(DriveFilesEvent),
}

/// What is known of the files of the signed-in account.
#[derive(Default)]
pub struct DriveFiles {
    /// Account whose tabs were published.
    uin: String,
    inbox_known: bool,
    /// What [`INBOX`] was last made from.
    inbox_rev: Option<InboxRev>,
    /// Bumped when stored files or choices change.
    rev: u64,
    thread: Option<(String, Arc<ThreadFiles>)>,
    marks: Arc<FileMarks>,
    /// What `thread` was read for. A message is on screen before it is stored, so its file is known
    /// only after a write.
    asked: Option<LinesKey>,
    /// Files whose upload waits for the store to be set up.
    setup: Option<Vec<String>>,
    /// Turn the store on as soon as backups run on Drive.
    turn_on: bool,
    totals: Option<Totals>,
    totals_rev: Option<u64>,
    error: Option<String>,
    /// Copies stay because no backup carries their key and catalogue.
    needs_backup: bool,
    pub storage: Storage,
}

impl Drop for DriveFiles {
    /// Another account is coming: nothing of this one goes on.
    fn drop(&mut self) {
        if self.inbox_rev.is_none() {
            return;
        }
        stop();
        stop_fetching(None);
        let mut inbox = locked(&INBOX);
        if inbox.as_ref().is_some_and(|inbox| inbox.uin == self.uin) {
            *inbox = None;
        }
    }
}

impl DriveFiles {
    /// The server's list of "Khác" is here; before that no tab rule uploads anything.
    pub fn tabs_known(&mut self, known: bool) {
        self.inbox_known = known;
    }

    pub fn are_tabs_known(&self) -> bool {
        self.inbox_known
    }

    /// Hand the current tabs of `uin` to the uploader when they changed. `rev` tells that `other`,
    /// the conversations in "Khác", did.
    pub fn publish_tabs(&mut self, uin: &str, split: bool, rev: u64, other: &HashSet<String>) {
        let key = (rev, split, self.inbox_known);
        let mut inbox = locked(&INBOX);
        if uin.is_empty() || (self.inbox_rev == Some(key) && inbox.as_ref().is_some_and(|inbox| inbox.uin == uin)) {
            return;
        }
        self.inbox_rev = Some(key);
        uin.clone_into(&mut self.uin);
        *inbox = Some(Inbox { uin: uin.to_owned(), split, known: self.inbox_known, other: other.clone() });
    }

    /// What can be done with the files of the open conversation.
    pub fn marks(&self) -> &Arc<FileMarks> {
        &self.marks
    }

    /// Read again what is shown.
    pub fn changed(&mut self) {
        self.rev += 1;
    }

    /// Take news. `on`: the store is on and its Drive is connected.
    pub fn came(&mut self, event: DriveFilesEvent, on: bool, reporter: &Reporter) -> Vec<News> {
        let failed = |error| News::Told(not_fetched(error));
        match event {
            DriveFilesEvent::Changed(error) => {
                let new = error.is_some() && error != self.error;
                let reason = error.clone().filter(|error| new && error != crate::drive_sync::NO_CONNECTION);
                if locked(&UPLOADING).is_none() {
                    self.error = error;
                }
                self.rev += 1;
                let told = reason.map(|reason| Told::Failed(format!("Chưa lưu được tệp lên Drive: {reason}")));
                return told.map(News::Told).into_iter().collect();
            }
            DriveFilesEvent::Thread { thread_id, files } => {
                self.marks = Arc::new(FileMarks::of(&files, on));
                self.thread = Some((thread_id, Arc::new(files)));
            }
            DriveFilesEvent::Totals(totals) => self.totals = Some(totals),
            DriveFilesEvent::Local => self.rev += 1,
            DriveFilesEvent::Swept(done) => {
                self.needs_backup = done.needs_backup;
                self.rev += u64::from(done.removed > 0);
            }
            DriveFilesEvent::Storage(event) => {
                let (told, again) = self.storage.came(event);
                if again {
                    self.retry(reporter);
                }
                self.rev += u64::from(told.is_some());
                return told.map(News::Told).into_iter().collect();
            }
            DriveFilesEvent::Opened(Ok(path)) => {
                self.rev += 1;
                return open_fetched(&path).map(News::Told).into_iter().collect();
            }
            DriveFilesEvent::Opened(Err(error)) => return vec![failed(error)],
            DriveFilesEvent::Picture { key, url, error } => {
                let told = error.map(failed);
                return told.into_iter().chain([News::Picture { key, url }]).collect();
            }
            DriveFilesEvent::Kept(done) => {
                self.rev += 1;
                return vec![done.map_or_else(failed, |()| News::Told(Told::Info(KEPT.into())))];
            }
            DriveFilesEvent::Playback { ref result, .. } => {
                self.rev += u64::from(result.is_ok());
                return vec![News::Other(event)];
            }
            DriveFilesEvent::Google(_) => return vec![News::Other(event)],
        }
        Vec::new()
    }

    /// Lines for the files of the open conversation, read again when something changed. `store`:
    /// the settings while the store is on.
    pub fn lines(&mut self, store: Option<FileStore>, thread: OpenThread, reporter: &Reporter) -> Option<FileLines> {
        let written = crate::persist_queue::settled();
        let key = (thread.id.to_owned(), thread.version, self.rev, written, self.inbox_rev, store.clone());
        if self.asked.as_ref() != Some(&key) {
            self.asked = Some(key);
            let (thread_id, is_group) = (thread.id.to_owned(), thread.is_group);
            let media = crate::storage_manager::media_account_dir(reporter.uin());
            let (inbox, store) = (locked(&INBOX).clone(), store.clone());
            reporter.store_job("gui::drive_files_thread", move |conn| {
                let mut files = drive_store::thread_files(conn, &thread_id)?;
                if let Some(store) = store {
                    let copies = drive_local::copies(conn, &media, Some(&thread_id))?;
                    files.local = copies.into_iter().map(|copy| (copy.msg_id.clone(), copy)).collect();
                    let scope =
                        inbox.map_or(Scope::Ask, |inbox| inbox.scope(&store, files.choice, &thread_id, is_group));
                    files.queued = drive_store::queued(conn, &store, &thread_id, scope)?;
                }
                Ok(DriveFilesEvent::Thread { thread_id, files })
            });
        }
        let files = self.thread_files(thread.id)?.clone();
        let uploading = store.as_ref().and_then(|_| locked(&UPLOADING).clone());
        Some(FileLines { store, files, uploading })
    }

    fn thread_files(&self, thread_id: &str) -> Option<&Arc<ThreadFiles>> {
        self.thread.as_ref().filter(|(id, _)| id == thread_id).map(|(_, files)| files)
    }

    /// Upload the files of these messages now, whatever the settings say. While the store is off,
    /// ask to set it up first. Returns what the user is told.
    pub fn upload(&mut self, ids: Vec<String>, on: bool, reporter: &Reporter) -> Option<&'static str> {
        if !on {
            self.setup = Some(ids);
            return None;
        }
        self.error = None;
        reporter.request(ids);
        Some(WILL_UPLOAD)
    }

    /// Do what the line of a file asks for. Returns what the user is told.
    pub fn act(&mut self, action: FileLineAction, on: bool, reporter: &Reporter) -> Option<&'static str> {
        match action {
            FileLineAction::Upload(ids) => return self.upload(ids, on, reporter),
            FileLineAction::Skip(ids) => reporter.skip(ids),
            FileLineAction::Stop(ids) => stop_fetching(Some(&ids)),
        }
        None
    }

    /// Whether files wait for the store to be set up, which the user is asked about.
    pub fn asks_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// The question about it was answered. Returns whether the settings open.
    pub fn setup_answered(&mut self, yes: bool, reporter: &Reporter) -> bool {
        let ids = self.setup.take().unwrap_or_default();
        if yes {
            reporter.request(ids);
            self.turn_on = true;
        }
        yes
    }

    /// Whether the store can be turned on now, as the user wanted before a backup was on Drive.
    pub fn may_turn_on(&mut self, view: &AutoBackupView) -> bool {
        if !self.turn_on || (!view.files.enabled && (!is_ready(view) || view.last_success == 0)) {
            return false;
        }
        self.turn_on = false;
        !view.files.enabled
    }

    /// Drive can be used again: go on with everything that waits.
    pub fn retry(&mut self, reporter: &Reporter) {
        self.error = None;
        reporter.change(drive_store::retry_now);
    }

    fn scope(store: &FileStore, choice: Option<Choice>, thread: OpenThread) -> Option<Scope> {
        let inbox = locked(&INBOX);
        let inbox = inbox.as_ref().filter(|inbox| inbox.known || !inbox.split)?;
        Some(inbox.scope(store, choice, thread.id, thread.is_group))
    }

    /// The question at the top of a conversation whose files wait for a decision.
    pub fn question(&self, store: Option<&FileStore>, thread: OpenThread) -> Option<Question> {
        let files = self.thread_files(thread.id)?;
        let waiting = files.files.values().any(|s| matches!(s, FileState::Waiting { .. }));
        if files.choice.is_some() || !waiting || Self::scope(store?, None, thread) != Some(Scope::Ask) {
            return None;
        }
        let who = if thread.is_group { "nhóm này" } else { "cuộc trò chuyện này" };
        Some(Question { title: format!("Lưu ảnh và tệp của {who} lên Google Drive?") })
    }

    /// Section of the info panel: the choice of this conversation and what it holds.
    pub fn section(&self, store: &FileStore, thread: OpenThread) -> Option<ThreadSection> {
        let files = self.thread_files(thread.id)?;
        let by_tab = match Self::scope(store, None, thread) {
            Some(Scope::New | Scope::All) => "Đang tự động lưu",
            Some(Scope::Ask) => "Hỏi trước khi lưu",
            Some(Scope::Never) => "Đang không lưu",
            None => "Đang chờ danh sách hội thoại",
        };
        let choice = files.choice.filter(|choice| *choice != Choice::Later);
        let stored = files.files.values();
        let stored: Vec<u64> =
            stored.filter_map(|s| if let FileState::Stored { bytes } = s { Some(*bytes) } else { None }).collect();
        let here: HashMap<&Path, u64> = files.local.values().map(|copy| (copy.path.as_path(), copy.bytes)).collect();
        let waiting = files.queued.len();
        Some(ThreadSection {
            choice,
            summary: summary(
                choice,
                by_tab,
                (stored.len(), stored.iter().sum()),
                (here.len(), here.values().sum()),
                waiting,
            ),
            waiting,
            scope: Self::scope(store, choice, thread).unwrap_or(Scope::Ask),
        })
    }

    /// Upload what waits in a conversation now.
    pub fn upload_waiting(&mut self, store: FileStore, thread_id: &str, scope: Scope, reporter: &Reporter) {
        let id = thread_id.to_owned();
        self.error = None;
        reporter.change(move |conn| drive_store::request_queued(conn, &store, &id, scope));
    }

    /// Row of the settings about what is on Drive; counted again when something changed.
    pub fn totals(&mut self, view: &AutoBackupView, reporter: &Reporter) -> TotalsRow {
        if self.totals_rev != Some(self.rev) {
            self.totals_rev = Some(self.rev);
            let (store, inbox) = (view.files.clone(), locked(&INBOX).clone().unwrap_or_default());
            reporter.store_job("gui::drive_files_totals", move |conn| {
                let choices = drive_store::choices(conn)?;
                let scope =
                    |thread: &str, is_group| inbox.scope(&store, choices.get(thread).copied(), thread, is_group);
                Ok(DriveFilesEvent::Totals(drive_store::totals(conn, &store, &scope)?))
            });
        }
        let totals = self.totals.clone().unwrap_or_default();
        let detail = match (&self.error, totals.waiting) {
            _ if !view.keeps_files() => "Đang dừng. Hãy bật sao lưu và kết nối Google Drive để tiếp tục.".to_owned(),
            (Some(error), waiting) => format!("{error}. Còn {waiting} tệp đang chờ, không tệp nào bị xóa."),
            (None, 0) => "Không có tệp nào đang chờ tải lên".to_owned(),
            (None, waiting) => format!("Còn {waiting} tệp đang chờ tải lên"),
        };
        let reconnect = self.error.as_deref() == Some(RECONNECT);
        let button = match &self.error {
            Some(_) if reconnect => "Kết nối lại",
            Some(_) => "Thử lại",
            None => "Tải lên ngay",
        };
        TotalsRow {
            title: format!("{} tệp · {} trên Drive", totals.stored, format_bytes(totals.bytes)),
            detail,
            button,
            reconnect,
            can_send: view.keeps_files() && (totals.waiting > 0 || reconnect),
        }
    }

    /// Upload everything that waits now.
    pub fn send_all(&mut self, reporter: &Reporter) {
        self.retry(reporter);
        wake(true);
    }

    /// Whether the card asks for a backup before copies here can be removed.
    pub fn wants_backup(&self, store: &FileStore) -> bool {
        self.needs_backup && store.keep != Keep::Forever
    }
}

/// The question at the top of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
}

impl Question {
    pub const DETAIL: &'static str =
        "Chưa lưu thì tệp có thể hết hạn trên Zalo và không mở lại được. Đổi lại trong Thông tin hội thoại.";
    pub const ANSWERS: [(&'static str, Choice); 3] =
        [("Luôn lưu", Choice::Always), ("Không lưu", Choice::Never), ("Để sau", Choice::Later)];
}

/// What the info panel shows about the files of a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSection {
    pub choice: Option<Choice>,
    /// What the choice means now, and what is where.
    pub summary: String,
    pub waiting: usize,
    /// What the uploader does with the files now.
    pub scope: Scope,
}

/// `stored` and `here`: files on Drive and on this machine, and their bytes.
fn summary(choice: Option<Choice>, by_tab: &str, stored: (usize, u64), here: (usize, u64), waiting: usize) -> String {
    let mut lines = match choice {
        None | Some(Choice::Later) => vec![format!("{by_tab}.")],
        Some(Choice::Always) => vec!["Lưu cả tệp cũ còn tải được từ Zalo.".to_owned()],
        Some(Choice::Never) => Vec::new(),
    };
    let kept = if choice == Some(Choice::Never) { ", vẫn được giữ" } else { "" };
    lines.push(match stored {
        (0, _) => "Chưa có tệp nào trên Drive.".to_owned(),
        (count, bytes) => format!("Đã có {count} tệp trên Drive ({}){kept}.", format_bytes(bytes)),
    });
    if here.0 > 0 {
        lines.push(format!("Trên máy này có {} tệp ({}).", here.0, format_bytes(here.1)));
    }
    if waiting > 0 {
        lines.push(format!("{waiting} tệp đang chờ tải lên."));
    }
    lines.join(" ")
}

impl ThreadSection {
    /// Place of the choice in [`CHOICES`], and its name.
    pub fn chosen(&self) -> (usize, &'static str) {
        let place = CHOICES.iter().position(|(choice, _)| *choice == self.choice).unwrap_or(0);
        (place, CHOICES[place].1)
    }

    pub fn button(&self) -> Option<String> {
        (self.waiting > 0).then(|| format!("Tải lên ngay {} tệp", self.waiting))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TotalsRow {
    pub title: String,
    pub detail: String,
    pub button: &'static str,
    /// The button connects Drive again.
    pub reconnect: bool,
    pub can_send: bool,
}

/// Whether the store can be turned on: backups go to a connected Drive.
pub fn is_ready(view: &AutoBackupView) -> bool {
    view.enabled && view.destination == Destination::Drive && view.drive_email.is_some()
}

/// Whether the settings show the card of the store.
pub fn shows_card(view: &AutoBackupView) -> bool {
    view.destination == Destination::Drive || view.files.enabled
}

pub const SETUP_TITLE: &str = "Bật lưu tệp lên Google Drive?";

/// The question after "Lưu lên Drive" while the store is off: its text and the button that says yes.
/// `split`: the list has the tabs "Ưu tiên" and "Khác".
pub fn setup_question(view: &AutoBackupView, split: bool) -> (String, &'static str) {
    let auto = if view.files.priority != Rule::Auto {
        ""
    } else if split {
        " Từ lúc bật, ảnh và tệp mới của cá nhân và nhóm trong mục Ưu tiên cũng được tự lưu."
    } else {
        " Từ lúc bật, ảnh và tệp mới của các cuộc trò chuyện cá nhân cũng được tự lưu."
    };
    let ready = is_ready(view);
    let need = if ready { "" } else { "\n\nCần kết nối Google Drive và đặt mật khẩu sao lưu trước." };
    let body = format!(
        "Tệp được mã hóa trên máy rồi lưu vào Drive của bạn, để vẫn mở được khi Zalo hết hạn hoặc khi đổi máy.\n\nTệp bạn vừa chọn được lưu ngay sau khi bật.{auto}{need}"
    );
    (body, if ready { "Bật" } else { "Thiết lập…" })
}

/// How long copies stay changed: look for old ones at once.
pub fn sweep_now() {
    SWEEP_NOW.store(true, Ordering::SeqCst);
}

/// The store was turned off: stop what goes up.
pub fn stop_uploading() {
    stop();
}

/// The settings of the store changed: let the uploader look again.
pub fn settings_changed() {
    wake(false);
}

/// Told while a document is brought from Drive to be opened.
pub fn opening(file_name: &str) -> String {
    format!("Đang mở \"{file_name}\"…")
}
