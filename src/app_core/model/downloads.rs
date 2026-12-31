//! Files saved from conversations: which are on their way, where they went, and what the user is told.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::account_manager::{active_stamp, AccountStamp};
use crate::app_core::attachments::pick_save_path;
use crate::app_core::desktop::{open_external_url, reveal_in_file_manager, FolderPick};
use crate::app_core::settings::AppSettings;
use crate::app_core::textures::backup_media_scope;
use crate::app_core::worker::WorkerCmd;
use crate::chat::resolve_attachment_file_name;
use crate::download::{progress_text, DownloadError};
use crate::downloaded_files::{locate_saved_file, save_dialog_start_dir, DownloadedFiles, OnMachine, SaveTarget};
use crate::storage_manager::{ensure_user_download_dir, resolve_user_download_dir_path};

/// Name and full path of a saved file, or why there is none.
pub type SaveResult = Result<(String, String), String>;

/// What the user is told about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    Info(String),
    Failed(String),
    /// Saving the photo or video at `url` can be tried again.
    NotSaved {
        text: String,
        url: String,
        file_name: String,
    },
    /// The file is at `path`, which can be shown.
    Saved {
        text: String,
        path: String,
    },
}

/// Told when the folder that opens is the one of the app.
pub const KEPT_COPY: &str = "Đây là bản ứng dụng đang giữ và có thể tự dọn. Muốn giữ lâu dài, hãy lưu về máy";

/// What becomes of the wish to see where a file was saved.
#[derive(Debug, PartialEq, Eq)]
pub enum Reveal {
    At(PathBuf),
    /// Only the app has a copy.
    Kept(PathBuf),
    /// It is saved first, where the user picks.
    AskWhere,
    /// It is saved first and shown after that.
    Saving {
        waits: String,
        told: Told,
    },
}

struct Download {
    origin: AccountStamp,
    file_name: String,
    url: String,
    received: u64,
    total: Option<u64>,
}

/// The dialog that asks where a file goes.
pub struct SaveDialog {
    last_dir: String,
    download_dir: String,
    file_name: String,
}

impl SaveDialog {
    /// Show it. Blocks until it closes. The second answer tells whether the picked file existed.
    pub(crate) fn pick(self) -> (FolderPick, bool) {
        let fallback =
            ensure_user_download_dir(&self.download_dir).unwrap_or_else(|_| crate::account_manager::os_downloads_dir());
        let start = save_dialog_start_dir(&self.last_dir, &fallback, Path::is_dir);
        let pick = pick_save_path(&start, &self.file_name);
        let replace = matches!(&pick, FolderPick::Picked(path) if path.exists());
        (pick, replace)
    }
}

#[derive(Default)]
pub struct Downloads {
    /// Photos and videos being saved, each with the account that asked for it.
    saving: HashMap<String, String>,
    /// Files the worker fetches, by its number for them.
    running: BTreeMap<u64, Download>,
    saved: DownloadedFiles,
    pub dialog_open: bool,
}

impl Downloads {
    /// Where the file at `url` was saved.
    pub fn path_for(&self, url: &str) -> Option<&Path> {
        self.saved.path_for(url)
    }

    /// Save a photo or video in the download folder, from the copy at `cached` if there is one.
    pub fn save_media(
        &mut self,
        url: String,
        file_name: String,
        cached: Option<PathBuf>,
        settings: &AppSettings,
        send: impl FnOnce(WorkerCmd) -> bool,
    ) -> Told {
        let key = match &cached {
            Some(path) if url.is_empty() => path.display().to_string(),
            _ => url.clone(),
        };
        if !key.is_empty() && self.saving.contains_key(&key) {
            return Told::Info("Đang tải, vui lòng chờ…".to_owned());
        }
        let again = !url.is_empty() && cached.is_none();
        let sent = send(WorkerCmd::SaveMedia {
            url: key.clone(),
            file_name: file_name.clone(),
            download_dir: settings.download_dir.clone(),
            cached_path: cached,
            backup_scope: backup_media_scope(),
        });
        if sent {
            if !key.is_empty() {
                self.saving.insert(key, active_stamp().uin);
            }
            return Told::Info("Đang lưu tập tin về máy…".to_owned());
        }
        let text = "Không thể khởi động tác vụ lưu tập tin".to_owned();
        if again {
            Told::NotSaved { text, url, file_name }
        } else {
            Told::Failed(text)
        }
    }

    /// The account that asked for the photo or video at `url`, which may no longer be on screen.
    pub fn saved_for(&self, url: &str) -> String {
        self.saving.get(url).cloned().unwrap_or_else(|| active_stamp().uin)
    }

    pub fn media_saved(&mut self, url: &str, result: SaveResult) -> Told {
        self.saving.remove(url);
        self.note(url, &result);
        match result {
            Ok((name, path)) => Told::Saved { text: format!("Đã lưu \"{name}\" tại {path}"), path },
            Err(why) => Told::Failed(format!("Lỗi tải về: {why}")),
        }
    }

    /// Fetch a file into the download folder.
    pub fn download_file(&self, url: String, file_name: String, origin: AccountStamp, dir: &str) -> (WorkerCmd, Told) {
        let told = Told::Info(format!("⏳ Đang tải tập tin \"{file_name}\"…"));
        let (download_dir, backup_scope) = (dir.to_owned(), backup_media_scope());
        (WorkerCmd::DownloadFile { origin, url, file_name, download_dir, target: None, backup_scope }, told)
    }

    /// Ask where a file goes, unless that is asked already.
    pub fn ask_where(&mut self, url: &str, file_name: &str, settings: &AppSettings) -> Result<SaveDialog, Told> {
        if self.dialog_open {
            return Err(Told::Info("Hộp thoại chọn nơi lưu đang mở".to_owned()));
        }
        self.dialog_open = true;
        Ok(SaveDialog {
            last_dir: settings.last_save_dir.clone(),
            download_dir: settings.download_dir.clone(),
            file_name: resolve_attachment_file_name(Some(file_name), file_name, url),
        })
    }

    /// The dialog closed: fetch the file to the place picked. It is shown there once it came.
    pub(crate) fn picked_where(
        &mut self,
        url: String,
        (pick, replace): (FolderPick, bool),
        origin: AccountStamp,
        settings: &mut AppSettings,
    ) -> Option<(Option<WorkerCmd>, Told)> {
        let path = match pick {
            FolderPick::Picked(path) => path,
            FolderPick::Cancelled => return None,
            FolderPick::LaunchFailed(why) => return Some((None, Told::Failed(why))),
        };
        let target = SaveTarget { path, replace };
        let dir = target.dir().display().to_string();
        if settings.last_save_dir != dir {
            settings.last_save_dir = dir;
            settings.save();
        }
        self.saved.reveal_when_done(&url);
        let (mut command, told) = self.download_file(url, target.file_name(), origin, &settings.download_dir);
        if let WorkerCmd::DownloadFile { target: place, .. } = &mut command {
            *place = Some(target);
        }
        Some((Some(command), told))
    }

    /// Show where a file is. `here` tells what the database knows of it. One that is not on this
    /// machine is saved first.
    pub fn reveal(
        &mut self,
        url: &str,
        file_name: &str,
        is_media: bool,
        here: OnMachine,
        settings: &AppSettings,
        send: impl FnOnce(WorkerCmd) -> bool,
    ) -> Reveal {
        let dir = resolve_user_download_dir_path(&settings.download_dir);
        let name = resolve_attachment_file_name(Some(file_name), file_name, url);
        let is_file = |path: &Path| path.is_file();
        if let Some(path) = here.saved.filter(|_| !self.saved.path_for(url).is_some_and(is_file)) {
            self.saved.record(url, path);
        }
        let found = locate_saved_file(self.saved.path_for(url), &dir, &name, is_file).or_else(|| {
            let last = settings.last_save_dir.trim();
            let picked = !is_media && !last.is_empty();
            picked.then(|| locate_saved_file(None, last.as_ref(), &name, is_file)).flatten()
        });
        if let Some(path) = found {
            return Reveal::At(path);
        }
        self.saved.forget(url);
        if let Some(path) = here.kept.filter(|path| is_file(path)) {
            return Reveal::Kept(path);
        }
        if !is_media {
            return Reveal::AskWhere;
        }
        self.saved.reveal_when_done(url);
        let waits = format!("⏳ Tập tin chưa có trên máy, đang tải \"{name}\" rồi mở thư mục…");
        let told = self.save_media(url.to_owned(), file_name.to_owned(), None, settings, send);
        Reveal::Saving { waits, told }
    }

    /// The copy on this machine that opens as the file at `url`: the one of the user, else the one
    /// of the app. A file that only has the same name may hold something else, so none is guessed.
    pub fn to_open(&mut self, url: &str, here: OnMachine) -> Option<PathBuf> {
        if let Some(path) = self.saved.path_for(url).filter(|path| path.is_file()) {
            return Some(path.to_owned());
        }
        if let Some(path) = here.saved.filter(|path| path.is_file()) {
            if !url.is_empty() {
                self.saved.record(url, path.clone());
            }
            return Some(path);
        }
        here.kept.filter(|path| path.is_file())
    }

    pub fn started(&mut self, id: u64, origin: AccountStamp, file_name: String, url: String) {
        self.running.insert(id, Download { origin, file_name, url, received: 0, total: None });
    }

    pub fn progressed(&mut self, id: u64, origin: &AccountStamp, received: u64, total: Option<u64>) {
        if let Some(download) = self.running.get_mut(&id).filter(|download| download.origin == *origin) {
            (download.received, download.total) = (received, total);
        }
    }

    /// Download `id` ended. `result` is `None` when it was dropped or belongs to another account.
    /// The address of the file comes with what the user is told.
    pub fn finished(&mut self, id: u64, result: Option<SaveResult>) -> Option<(String, Told)> {
        let url = self.running.remove(&id).map(|download| download.url).unwrap_or_default();
        let Some(result) = result else {
            self.saved.cancel_reveal(&url);
            return None;
        };
        let told = self.fetched(&url, result);
        Some((url, told))
    }

    pub fn fetched(&mut self, url: &str, result: SaveResult) -> Told {
        self.note(url, &result);
        match result {
            Ok((name, path)) => Told::Saved { text: format!("✅ Đã lưu tập tin \"{name}\" tại {path}"), path },
            Err(why) if why == DownloadError::Cancelled.to_string() => Told::Info(why),
            Err(why) => Told::Failed(format!("⚠️ Lỗi lưu tập tin: {why}")),
        }
    }

    /// Files on their way to the account `shown`, with how far each is.
    pub fn progress(&self, shown: &AccountStamp) -> Vec<(u64, String)> {
        let ours = self.running.iter().filter(|(_, download)| download.origin == *shown);
        let text = |download: &Download| progress_text(&download.file_name, download.received, download.total);
        ours.map(|(id, download)| (*id, text(download))).collect()
    }

    fn note(&mut self, url: &str, result: &SaveResult) {
        match result {
            Ok((_, path)) => {
                self.saved.record(url, path.as_str());
                if self.saved.take_reveal(url) {
                    reveal_in_file_manager(path);
                }
            }
            Err(_) => self.saved.cancel_reveal(url),
        }
    }
}

pub fn fetching_voice(file_name: &str) -> Told {
    Told::Info(format!("⏳ Đang tải thoại \"{file_name}\"…"))
}

/// A file could not be brought to this machine, or the user stopped it.
pub fn not_fetched(error: String) -> Told {
    if error == crate::local_backup::CANCELLED {
        Told::Info("Đã dừng tải tệp".to_owned())
    } else {
        Told::Failed(error)
    }
}

/// The address at which the browser opens a file. It comes from the sender, so one that is no web
/// page is refused: it could name a program on this machine or on the network.
pub fn link_to_open(url: &str) -> Result<&str, Told> {
    let url = url.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        return Ok(url);
    }
    Err(Told::Failed("Tin nhắn chưa có liên kết tệp".to_owned()))
}

/// Open a file brought to this machine. One that could run is only shown in its folder.
pub(crate) fn open_fetched(path: &Path) -> Option<Told> {
    let path = path.display().to_string();
    if crate::drive_fetch::may_run(&path) {
        reveal_in_file_manager(&path);
        let text = "Tệp này có thể chạy chương trình, nên ứng dụng chỉ mở thư mục chứa tệp";
        return Some(Told::Info(text.to_owned()));
    }
    open_external_url(&path).err().map(Told::Failed)
}
