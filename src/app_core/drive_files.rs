//! Work on chat files kept on Google Drive: the background uploader and bringing files back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use super::events::{GuiEvent, GuiTx};
use super::model::videos::Transfer;
use super::worker::{self, applied_proxy_blocking};
use crate::account_manager::AccountStamp;
use crate::chat::ChatMessage;
use crate::downloaded_files::{self, OnMachine};
use crate::drive_fetch::{self, Found, Wanted};
use crate::drive_local::{self, Month, MonthFile, Swept, Usage};
use crate::drive_store::{self, Choice, FileStore, Inbox, Item, Origin, ThreadFiles, Totals, When};
use crate::drive_sync::{self, FetchError, Uploading};
use crate::session::Session;

const OFFLINE: &str = "Không có mạng. Tệp này nằm trên Drive, hãy thử lại khi có mạng";
/// Pause between two looks at the waiting files.
const TICK: Duration = Duration::from_secs(30);
/// Seconds between two looks for copies kept long enough.
const SWEEP_SECS: i64 = 30 * 60;
/// Pause after Drive refused or could not be reached; the user's own actions end it.
const PAUSE: Duration = Duration::from_secs(600);
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
static CANCEL: AtomicBool = AtomicBool::new(false);
static RUN_ALL: AtomicBool = AtomicBool::new(false);
pub(crate) static SWEEP_NOW: AtomicBool = AtomicBool::new(false);
pub(crate) static INBOX: Mutex<Option<Inbox>> = Mutex::new(None);
pub(crate) static UPLOADING: Mutex<Option<Uploading>> = Mutex::new(None);
pub(crate) static FETCHING: Mutex<Vec<Fetching>> = Mutex::new(Vec::new());
static REPAINT: OnceLock<crate::app_core::UiWaker> = OnceLock::new();

/// A file on its way back from Drive.
pub(crate) struct Fetching {
    pub(crate) msg_id: String,
    pub(crate) done: u64,
    pub(crate) total: u64,
    cancelled: Arc<AtomicBool>,
}

/// Lists a [`Fetching`] for as long as it lives.
struct Listed(String);

impl Listed {
    /// Wait until no other fetch of this message runs, then list this one.
    fn wait(msg_id: &str, total: u64, cancelled: &Arc<AtomicBool>, runtime: &tokio::runtime::Handle) -> anyhow::Result<Self> {
        loop {
            anyhow::ensure!(!cancelled.load(Ordering::SeqCst), crate::local_backup::CANCELLED);
            {
                let mut list = locked(&FETCHING);
                if list.iter().all(|f| f.msg_id != msg_id) {
                    list.push(Fetching { msg_id: msg_id.to_owned(), done: 0, total, cancelled: cancelled.clone() });
                    return Ok(Self(msg_id.to_owned()));
                }
            }
            runtime.block_on(tokio::time::sleep(Duration::from_millis(100)));
        }
    }

    fn progress(&self, done: u64, total: u64) {
        let changed = locked(&FETCHING).iter_mut().find(|f| f.msg_id == self.0).is_some_and(|f| {
            let before = share(f.done, f.total);
            (f.done, f.total) = (done, total.max(f.total));
            share(f.done, f.total) != before
        });
        if changed {
            repaint();
        }
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        locked(&FETCHING).retain(|f| f.msg_id != self.0);
        repaint();
    }
}

pub(crate) fn repaint() {
    if let Some(waker) = REPAINT.get() {
        waker.wake();
    }
}

/// How a file is asked back from Drive.
pub(crate) struct Ask {
    pub wanted: Wanted,
    /// Only a picture is of use.
    pub picture: bool,
    /// Largest useful size.
    pub limit: u64,
    pub cancelled: Arc<AtomicBool>,
    pub progress: Arc<dyn Fn(u64, u64) + Send + Sync>,
}

impl Ask {
    pub(crate) fn link(url: &str) -> Self {
        Self {
            wanted: Wanted { url: url.to_owned(), msg_id: None },
            picture: false,
            limit: u64::MAX,
            cancelled: Arc::default(),
            progress: Arc::new(|_, _| {}),
        }
    }

    pub(crate) fn message(url: &str, msg_id: &str) -> Self {
        let mut ask = Self::link(url);
        ask.wanted.msg_id = Some(msg_id.to_owned());
        ask
    }

    pub(crate) fn picture(url: &str) -> Self {
        Self { picture: true, ..Self::link(url) }
    }

    /// Put the file at `target`; `None` when it is not on Drive.
    pub(crate) async fn save(self, target: PathBuf) -> Result<Option<Found>, String> {
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || self.save_blocking(&target, &runtime))
            .await
            .map_err(|_| "Tác vụ tải tệp từ Drive kết thúc ngoài dự kiến".to_owned())?
            .map_err(|e| {
                let reason = format!("{e:#}");
                if reason.contains(crate::drive_backup::UNREACHABLE) {
                    return OFFLINE.to_owned();
                }
                crate::local_backup::user_message(&e)
            })
    }

    /// The content of the file; `None` when it is not on Drive.
    pub(crate) async fn read(self) -> Result<Option<Vec<u8>>, String> {
        let dir = crate::account_manager::ensure_media_cache_dir();
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).map_err(|_| "Không tạo được số ngẫu nhiên")?;
        let path = dir.join(format!(".{:016x}.read", u64::from_be_bytes(raw)));
        if self.save(path.clone()).await?.is_none() {
            return Ok(None);
        }
        let bytes = tokio::fs::read(&path).await.map_err(|e| format!("Không đọc được tệp: {e}"));
        let _ = tokio::fs::remove_file(&path).await;
        bytes.map(Some)
    }

    fn save_blocking(self, target: &Path, runtime: &tokio::runtime::Handle) -> anyhow::Result<Option<Found>> {
        let origin = crate::account_manager::active_stamp();
        if !crate::account_manager::is_safe_uin(&origin.uin) {
            return Ok(None);
        }
        let store = crate::auto_backup::load(&crate::account_manager::accounts_dir(), &origin.uin)?.files;
        if !store.has_key() {
            return Ok(None);
        }
        let db = PathBuf::from(crate::store::db_path_for_account(&origin.uin));
        let Some(found) = drive_fetch::find(&drive_store::connect(&db)?, &self.wanted)? else { return Ok(None) };
        if self.picture && !matches!(found.kind, drive_store::Kind::Photo | drive_store::Kind::Document) {
            return Ok(None);
        }
        anyhow::ensure!(found.stored.bytes <= self.limit, "Tệp quá lớn để xem trong ứng dụng, hãy lưu về máy");
        let listed = Listed::wait(&found.msg_id, found.stored.bytes, &self.cancelled, runtime)?;
        if let Some(copy) = opened_copy(&origin.uin, &found) {
            if copy != target {
                std::fs::copy(&copy, target)?;
            }
        } else {
            let drive = worker::connected_drive(&origin.uin)?;
            let progress = |done, total| {
                listed.progress(done, total);
                (self.progress)(done, total);
            };
            runtime.block_on(drive_fetch::fetch(&drive, &store, &found.stored, target, &self.cancelled, &progress))?;
        }
        if crate::account_manager::active_stamp() != origin {
            let _ = std::fs::remove_file(target);
            anyhow::bail!("Tài khoản đã thay đổi");
        }
        if let Some(thumb) = found.thumb.as_deref().filter(|_| self.picture) {
            let key = super::thumb_cache_key(thumb);
            let path = crate::account_manager::ensure_owner_image_cache_path(&origin.uin, &key);
            if let Some(path) = path.filter(|path| !path.exists()) {
                let _ = std::fs::copy(target, path);
            }
        }
        Ok(Some(found))
    }
}

/// Folder of the copy that "Mở" makes of a document.
fn opened_dir(uin: &str, found: &Found) -> PathBuf {
    drive_local::copy_dir(&crate::storage_manager::ensure_media_account_dir(uin), &found.stored.hash)
}

fn opened_copy(uin: &str, found: &Found) -> Option<PathBuf> {
    drive_local::copy_of(&crate::storage_manager::ensure_media_account_dir(uin), &found.stored)
}

/// Where the file of a message of the account `uin` already is. Reads the database: not for the
/// UI thread.
pub(crate) fn on_machine(uin: &str, wanted: &Wanted) -> OnMachine {
    if !crate::account_manager::is_safe_uin(uin) {
        return OnMachine::default();
    }
    let db = crate::store::db_path_for_account(uin);
    let media = crate::storage_manager::media_account_dir(uin);
    let found = drive_store::connect(Path::new(&db)).and_then(|conn| downloaded_files::on_machine(&conn, &media, wanted));
    found.unwrap_or_else(|e| {
        crate::logger::log_error("drive_files::on_machine", &e.to_string());
        OnMachine::default()
    })
}

/// Save the file in `dir` under a free name made by `name` from the first bytes of the content;
/// `None` when it is not on Drive.
pub(crate) async fn save_in_folder(
    ask: Ask,
    dir: PathBuf,
    name: impl FnOnce(&[u8], &Found) -> String + Send + 'static,
) -> Result<Option<(String, String)>, String> {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).map_err(|_| "Không tạo được số ngẫu nhiên")?;
    let part = dir.join(format!(".{:016x}.part", u64::from_be_bytes(raw)));
    let Some(found) = ask.save(part.clone()).await? else { return Ok(None) };
    let saved = tokio::task::spawn_blocking(move || {
        use std::io::Read as _;
        let mut head = Vec::new();
        let _ = std::fs::File::open(&part).and_then(|file| file.take(64).read_to_end(&mut head));
        let placed = crate::storage_manager::create_unique_file_atomic(&dir, &name(&head, &found)).and_then(
            |(file, name, path)| {
                drop(file);
                std::fs::rename(&part, &path).map_err(|e| format!("Không ghi được tệp: {e}"))?;
                Ok((name, path.display().to_string()))
            },
        );
        if placed.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        placed
    });
    saved.await.map_err(|_| "Tác vụ lưu tệp kết thúc ngoài dự kiến".to_owned())?.map(Some)
}

/// Open a document that is on Drive in its own program: from the copy of an earlier time, from
/// Drive, else from Zalo.
async fn open_document(
    session: &tokio::sync::Mutex<Session>,
    url: &str,
    msg_id: &str,
    file_name: &str,
) -> Result<PathBuf, String> {
    let origin = crate::account_manager::active_stamp();
    let db = PathBuf::from(crate::store::db_path_for_account(&origin.uin));
    let wanted = Wanted { url: url.to_owned(), msg_id: Some(msg_id.to_owned()) };
    let uin = origin.uin.clone();
    let found = tokio::task::spawn_blocking(move || {
        let found = drive_fetch::find(&drive_store::connect(&db)?, &wanted)?;
        anyhow::Ok(found.map(|found| (opened_copy(&uin, &found), opened_dir(&uin, &found))))
    });
    let found = found.await.map_err(|_| "Tác vụ mở tệp kết thúc ngoài dự kiến")?;
    let (copy, dir) = found.map_err(|e| crate::local_backup::user_message(&e))?.ok_or("Tệp không còn trên Google Drive")?;
    if let Some(copy) = copy {
        drive_local::touch(&copy);
        return Ok(copy);
    }
    let target = dir.join(crate::chat::resolve_attachment_file_name(Some(file_name), file_name, url));
    let reason = match Ask::message(url, msg_id).save(target.clone()).await {
        Ok(Some(_)) => return Ok(target),
        Ok(None) => "Tệp không còn trên Google Drive".to_owned(),
        Err(reason) => reason,
    };
    if reason == crate::local_backup::CANCELLED || !crate::endpoints::is_zalo_media_url(url) {
        return Err(reason);
    }
    let client = session.lock().await.media_store_client(true).map_err(|_| reason.clone())?;
    tokio::fs::create_dir_all(&dir).await.map_err(|_| reason.clone())?;
    let path = worker::fetch_for_store(client, url.to_owned(), dir, u64::MAX, &|_, _| {}).await.map_err(|_| reason.clone())?;
    tokio::fs::rename(&path, &target).await.map_err(|_| reason)?;
    Ok(target)
}

/// Fetch the file of a message from Drive into the folder of its copies, marked to stay there.
pub(crate) async fn keep_here(uin: &str, msg_id: &str, title: String, ts: i64) -> Result<(), String> {
    const GONE: &str = "Tệp không còn trên Google Drive";
    let db = PathBuf::from(crate::store::db_path_for_account(uin));
    let pin = |on: bool| drive_local::set_pinned(&drive_store::connect(&db)?, msg_id, on);
    let explain = |e: anyhow::Error| crate::local_backup::user_message(&e);
    let ask = Ask::message("", msg_id);
    let found = drive_store::connect(&db).and_then(|conn| drive_fetch::find(&conn, &ask.wanted)).map_err(explain)?.ok_or(GONE)?;
    let dir = opened_dir(uin, &found);
    tokio::fs::create_dir_all(&dir).await.map_err(|e| format!("Không tạo được thư mục: {e}"))?;
    pin(true).map_err(explain)?;
    let kind = found.kind;
    let saved = match opened_copy(uin, &found) {
        Some(_) => Ok(()),
        None => {
            let name = move |head: &[u8], _: &_| worker::stored_file_name(head, kind, &title, "", ts);
            save_in_folder(ask, dir, name).await.and_then(|saved| saved.map(|_| ()).ok_or_else(|| GONE.to_owned()))
        }
    };
    if saved.is_err() {
        let _ = pin(false);
    }
    saved
}

/// Stop bringing back the files of these messages; every file when `ids` is `None`.
pub(crate) fn stop_fetching(ids: Option<&[String]>) {
    for file in locked(&FETCHING).iter() {
        if ids.is_none_or(|ids| ids.contains(&file.msg_id)) {
            file.cancelled.store(true, Ordering::SeqCst);
        }
    }
}

pub(crate) fn locked<T>(slot: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stop the upload in progress; the file stays waiting.
pub(crate) fn stop() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub(crate) fn wake(all: bool) {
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
    /// Copies on this machine came or went.
    Local,
    Swept(Swept),
    Storage(StorageEvent),
    /// A document is on this machine and can be opened.
    Opened(Result<PathBuf, String>),
    /// A picture was asked from Drive; look for it again.
    Picture { key: String, url: String, error: Option<String> },
    /// The video or voice message at this link was brought here, or could not be. `stopped` is the
    /// switch of the request.
    Playback { url: String, stopped: Arc<AtomicBool>, result: Result<PathBuf, String> },
    /// A file was fetched to stay on this machine.
    Kept(Result<(), String>),
    /// About the documents opened with Google.
    Google(super::google_copies::GoogleEvent),
}

/// Settings of the store when files of `uin` may go up now.
pub(crate) fn ready(origin: &AccountStamp) -> Option<(FileStore, Inbox)> {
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
pub(crate) async fn run(
    session: Arc<tokio::sync::Mutex<Session>>,
    tx: GuiTx,
) {
    let _ = REPAINT.set(tx.waker().clone());
    let mut wait = TICK;
    let mut swept = (String::new(), 0);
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
        let (session, events) = (session.clone(), tx.clone());
        let runtime = tokio::runtime::Handle::current();
        let account = origin.uin.clone();
        let now = crate::login::unix_now();
        let sweep = SWEEP_NOW.swap(false, Ordering::SeqCst) || swept.0 != account || swept.1 > now || now - swept.1 >= SWEEP_SECS;
        if sweep {
            swept = (account.clone(), now);
        }
        let pass = tokio::task::spawn_blocking(move || {
            let sent = upload_waiting(&origin, all, &runtime, &session, &events);
            if sweep {
                match sweep_copies(&origin, &runtime) {
                    Ok(Some(done)) => {
                        let event = DriveFilesEvent::Swept(done);
                        let _ = events.send(GuiEvent::DriveFiles { uin: origin.uin.clone(), event });
                    }
                    Ok(None) => {}
                    Err(e) => crate::logger::log_error("gui::drive_files", &format!("copies kept: {}", crate::local_backup::user_message(&e))),
                }
            }
            sent
        });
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
    }
}

/// Remove the copies that were kept long enough; `None` when the store is off.
fn sweep_copies(origin: &AccountStamp, runtime: &tokio::runtime::Handle) -> anyhow::Result<Option<Swept>> {
    let Some((store, _)) = ready(origin) else { return Ok(None) };
    if store.keep.secs().is_none() {
        return Ok(Some(Swept::default()));
    }
    let uin = origin.uin.as_str();
    let config = crate::auto_backup::load(&crate::account_manager::accounts_dir(), uin)?;
    let db = crate::store::db_path_for_account(uin);
    let sweep = drive_local::Sweep {
        drive: &worker::connected_drive(uin)?,
        db: Path::new(&db),
        media: &crate::storage_manager::media_account_dir(uin),
        store: &store,
        last_backup: config.last_success,
        now: crate::login::unix_now(),
        cancelled: &CANCEL,
    };
    runtime.block_on(sweep.run()).map(Some)
}

/// One pass; `false` when there was nothing to do.
fn upload_waiting(
    origin: &AccountStamp,
    all: bool,
    runtime: &tokio::runtime::Handle,
    session: &tokio::sync::Mutex<Session>,
    tx: &GuiTx,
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
            tx.wake();
        }
    };
    runtime.block_on(
        drive_sync::Sync {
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

pub(crate) fn percent(upload: &Uploading) -> u64 {
    share(upload.done, upload.total)
}

pub(crate) fn share(done: u64, total: u64) -> u64 {
    done.saturating_mul(100).checked_div(total).unwrap_or(0).min(100)
}

/// Run a task of the interface that waits for the network on a thread of its own.
pub(crate) fn in_background<F: std::future::Future<Output = ()>>(work: impl FnOnce() -> F + Send + 'static) {
    std::thread::spawn(move || match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime.block_on(work()),
        Err(e) => crate::logger::log_error("gui::drive_files", &format!("runtime: {e}")),
    });
}

/// Note where the attachment at `url` was saved, so that it goes to Drive from there and is found
/// there again after a restart. `done` runs once that is stored.
pub(crate) fn remember_saved(uin: &str, url: &str, path: &str, done: impl FnOnce() + Send + 'static) {
    let of_message = url.starts_with("http") || url.starts_with("backup-media:");
    if !of_message || !crate::account_manager::is_safe_uin(uin) {
        return;
    }
    let (db, url, path) = (crate::store::db_path_for_account(uin), url.to_owned(), PathBuf::from(path));
    crate::store_jobs::shared().submit(db, "drive_files_source", move |store| {
        drive_store::remember_source(&store.conn, &[&url], &path)?;
        wake(false);
        done();
        Ok(())
    });
}

/// Longest voice message that is played.
pub(crate) const VOICE_LIMIT: u64 = 16 * 1024 * 1024;

/// Where the local copy of a voice message of the account `uin` is kept.
pub(crate) fn voice_file(uin: &str, msg_id: &str, file_name: &str, url: &str) -> PathBuf {
    let voices = crate::storage_manager::MediaCategory::Voices;
    let name = crate::chat::voice_playback_file_name(msg_id, file_name, url);
    crate::storage_manager::ensure_media_category_dir(uin, voices).join(name)
}

/// Whether a video or voice message was downloaded to `path`.
pub(crate) fn is_fetched(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.len() > 0)
}

/// Where the local copy of the video at `url` is kept for the account `uin`.
pub(crate) fn video_file(uin: &str, url: &str) -> PathBuf {
    let videos = crate::storage_manager::MediaCategory::Videos;
    crate::storage_manager::ensure_media_category_dir(uin, videos).join(drive_local::video_name(url))
}

/// Play a video or voice message in the default player.
pub(crate) fn play_file(path: &Path) {
    drive_local::touch(path);
    if let Err(e) = super::desktop::open_external_url(&path.display().to_string()) {
        crate::logger::log_error("app_core::playback", &e);
    }
}

/// The same once it is downloaded, unless another account than `uin` is on screen by then.
pub(crate) fn play_file_of(uin: &str, path: &Path) {
    if crate::account_manager::active_stamp().uin == uin {
        play_file(path);
    }
}

/// Ask for the video at `url`, telling `transfer` how far it is; `moved` runs when the percent
/// changed.
pub(crate) fn ask_video(url: &str, transfer: &Arc<Transfer>, moved: impl Fn() + Send + Sync + 'static) -> Ask {
    let told = transfer.clone();
    let progress = move |done, total| {
        if told.report(done, total) {
            moved();
        }
    };
    Ask { cancelled: transfer.stopped().clone(), progress: Arc::new(progress), ..Ask::link(url) }
}

/// Bring a video or voice message to `target`: from Drive if it is there, else from Zalo.
pub(crate) async fn fetch_to_play(ask: Ask, target: &Path, max: u64) -> Result<(), String> {
    let (url, cancelled, progress) = (ask.wanted.url.clone(), ask.cancelled.clone(), ask.progress.clone());
    let from_drive = match ask.save(target.to_owned()).await {
        Ok(Some(_)) => return Ok(()),
        Err(error) if error == crate::local_backup::CANCELLED => return Err(error),
        from_drive => from_drive.err(),
    };
    let stopped = async {
        while !cancelled.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::select! {
        () = stopped => {
            if let Some(dir) = playback_dir(&url, target) {
                let _ = tokio::fs::remove_dir_all(dir).await;
            }
            Err(crate::local_backup::CANCELLED.to_owned())
        }
        done = download_playback(&url, target, max, progress.as_ref()) => done.map_err(|error| from_drive.unwrap_or(error)),
    }
}

/// Where the file of `url` is written before it is whole.
fn playback_dir(url: &str, target: &Path) -> Option<PathBuf> {
    Some(target.parent()?.join(format!(".tai_{}", crate::crypto::md5_hex(url))))
}

/// Download a video or voice message from Zalo to `target`.
async fn download_playback(
    url: &str,
    target: &Path,
    max: u64,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<(), String> {
    const FAILED: &str = "Không tải được tệp từ Zalo, hãy thử lại";
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("Tin nhắn chưa có liên kết tệp".into());
    }
    let client = playback_client(true).await.ok_or(FAILED)?;
    let dir = playback_dir(url, target).ok_or(FAILED)?;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await.map_err(|_| "Không ghi được tệp vào máy")?;
    let done = worker::fetch_for_store(client, url.to_owned(), dir.clone(), max, progress).await;
    let done = match done {
        Ok(path) if is_error_page(&path, drive_store::Kind::Video) => Err(drive_sync::EXPIRED.to_owned()),
        Ok(path) => tokio::fs::rename(&path, target).await.map_err(|_| "Không ghi được tệp vào máy".to_owned()),
        Err(FetchError::Gone) => Err(drive_sync::EXPIRED.to_owned()),
        Err(FetchError::TooLarge(_)) => Err("Tệp quá lớn để phát trong ứng dụng".to_owned()),
        Err(FetchError::Offline | FetchError::Other(_)) => Err(FAILED.to_owned()),
    };
    let _ = tokio::fs::remove_dir_all(&dir).await;
    done
}

/// Handle [`worker::WorkerCmd::OpenStoredFile`].
pub(crate) async fn open_stored(session: Arc<tokio::sync::Mutex<Session>>, tx: GuiTx, url: String, msg_id: String, file_name: String) {
    let uin = crate::account_manager::active_uin();
    let result = open_document(&session, &url, &msg_id, &file_name).await;
    let _ = tx.send(GuiEvent::DriveFiles { uin, event: DriveFilesEvent::Opened(result) });
    repaint();
}

/// Note which file on this machine was sent as `message`, so that it goes to Drive from there.
/// Photos are left out: Zalo re-encodes them.
pub(crate) async fn remember_sent_file(uin: &str, message: &ChatMessage, path: &Path) {
    use crate::message_model::MessageKind;
    if !matches!(message.kind, MessageKind::File | MessageKind::Video) || !crate::account_manager::is_safe_uin(uin) {
        return;
    }
    let db = crate::store::db_path_for_account(uin);
    let link = message.link_url.clone().unwrap_or_default();
    let (id, client, path) = (message.id.clone(), message.client_message_id.clone(), path.to_owned());
    let noted = tokio::task::spawn_blocking(move || {
        drive_store::remember_source(&drive_store::connect(Path::new(&db))?, &[&id, &client, &link], &path)
    });
    if let Ok(Err(error)) = noted.await {
        crate::logger::log_error("drive_files::sent", &error.to_string());
    }
}

/// Read the original of a message again: from a restored Zalo backup, else from the user's own
/// copy, else from Zalo.
async fn fetch(
    session: &tokio::sync::Mutex<Session>,
    origin: &AccountStamp,
    item: Item,
    from: Origin,
    dir: PathBuf,
    limit: u64,
) -> Result<PathBuf, FetchError> {
    if from.restored {
        let (uin, msg_id) = (origin.uin.clone(), item.msg_id);
        let copied = tokio::task::spawn_blocking(move || restored_file(&uin, &msg_id, &dir, limit)).await;
        return copied.unwrap_or_else(|_| Err(FetchError::Other("Không đọc được tệp đã khôi phục".into())));
    }
    let video = item.kind == drive_store::Kind::Video;
    let played = from.link.as_deref().filter(|_| video).map(|link| {
        crate::storage_manager::media_account_dir(&origin.uin).join("videos").join(drive_local::video_name(link))
    });
    let target = dir.join("local");
    let copy = target.clone();
    let copied = tokio::task::spawn_blocking(move || {
        let played = played.and_then(|path| drive_store::LocalSource::read(&path)).filter(|file| file.bytes > 0);
        let sources = from.local.into_iter().chain(played);
        sources.map(|source| (source.bytes, source.bytes > limit || source.copy_to(&copy))).find(|(_, usable)| *usable)
    });
    match copied.await.ok().flatten() {
        Some((bytes, _)) if bytes > limit => return Err(FetchError::TooLarge(bytes)),
        Some(_) if !is_error_page(&target, item.kind) => return Ok(target),
        _ => {}
    }
    let mut urls = from.urls;
    if let Some(link) = from.link.filter(|link| !urls.contains(link)) {
        if item.forced {
            urls.push(link);
        } else if urls.is_empty() {
            let host = reqwest::Url::parse(&link).ok().and_then(|url| url.host_str().map(str::to_owned));
            return Err(FetchError::Other(worker::other_host(&host.unwrap_or_default())));
        }
    }
    if urls.is_empty() {
        return Err(FetchError::Other("Tin nhắn chưa có liên kết tệp".into()));
    }
    let mut clients = Vec::new();
    if video {
        clients.extend(playback_client(item.forced).await);
    }
    {
        let session = session.lock().await;
        if session.login.as_ref().is_none_or(|login| login.uin != origin.uin) {
            return Err(FetchError::Offline);
        }
        clients.push(session.media_store_client(item.forced).map_err(|_| FetchError::Offline)?);
    }
    let mut failure = FetchError::Gone;
    for url in urls {
        for client in &clients {
            match worker::fetch_for_store(client.clone(), url.clone(), dir.clone(), limit, &|_, _| {}).await {
                Ok(path) if is_error_page(&path, item.kind) => {}
                Err(FetchError::Gone) => {}
                Err(FetchError::TooLarge(bytes)) => return Err(FetchError::TooLarge(bytes)),
                Err(other) => failure = other,
                Ok(path) => return Ok(path),
            }
        }
    }
    Err(failure)
}

/// Bring the file of `msg` into `dir` under `name`, to send it on: from a copy on this machine
/// or Zalo, else from Drive.
pub(crate) async fn fetch_to_share(
    session: &tokio::sync::Mutex<Session>,
    origin: &AccountStamp,
    msg: &ChatMessage,
    name: &str,
    dir: &Path,
) -> Result<PathBuf, String> {
    const FAILED: &str = "Không tải được tệp, hãy thử lại";
    let voice = crate::file_forward::is_voice(msg);
    let kind = match crate::file_forward::is_video(msg) {
        _ if voice => drive_store::Kind::Voice,
        true => drive_store::Kind::Video,
        false => drive_store::Kind::Document,
    };
    let (db, id) = (crate::store::db_path_for_account(&origin.uin), msg.id.clone());
    let known = tokio::task::spawn_blocking(move || drive_store::origin(&drive_store::connect(Path::new(&db))?, &id));
    let mut from = known.await.ok().and_then(Result::ok).unwrap_or_default();
    let link = if voice { msg.voice_playback_url() } else { msg.link_url.clone() }.unwrap_or_default();
    let link = link.trim();
    if link.starts_with("https://") || link.starts_with("http://") {
        from.link = Some(link.to_owned());
    }
    let item = Item {
        msg_id: msg.id.clone(),
        thread_id: String::new(),
        kind,
        ts: msg.ts,
        bytes: None,
        forced: true,
    };
    let (fetched, sent) = (dir.join("fetched"), dir.join("sent"));
    for folder in [&fetched, &sent] {
        tokio::fs::create_dir(folder).await.map_err(|_| "Không ghi được tệp vào máy")?;
    }
    let target = sent.join(name);
    let reason = match fetch(session, origin, item, from, fetched, u64::MAX).await {
        Ok(path) if crate::file_forward::is_whole(&path, name) => {
            tokio::fs::rename(&path, &target).await.map_err(|_| "Không ghi được tệp vào máy")?;
            return Ok(target);
        }
        Ok(_) | Err(FetchError::Gone) => drive_sync::EXPIRED.to_owned(),
        Err(FetchError::Other(reason)) => reason,
        Err(FetchError::Offline | FetchError::TooLarge(_)) => FAILED.to_owned(),
    };
    match Ask::message(link, &msg.id).save(target.clone()).await {
        Ok(Some(_)) => Ok(target),
        Ok(None) => Err(reason),
        Err(from_drive) => Err(from_drive),
    }
}

/// Client that plays videos: the proxy of the account, without its cookies. The video servers
/// answer it where they may refuse the one of the session.
async fn playback_client(asked: bool) -> Option<reqwest::Client> {
    let proxy = tokio::task::spawn_blocking(applied_proxy_blocking).await.ok().flatten()?;
    let mut client = crate::session::proxied_client_builder(proxy.as_deref()).ok()?;
    if !asked {
        client = client.redirect(crate::endpoints::zalo_media_redirect_policy());
    }
    client.connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(30)).build().ok()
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

/// What the work behind the page reports.
#[derive(Debug)]
pub enum StorageEvent {
    Usage(Usage, HashMap<String, Choice>),
    /// Bytes used in the Google account and its limit.
    Room(Result<(u64, Option<u64>), String>),
    /// The files of the month the user wants to remove.
    Month(Month, Vec<MonthFile>),
    Progress(String),
    /// The month was saved to this folder.
    Saved(Result<PathBuf, String>),
    Deleted(Result<usize, String>),
}
