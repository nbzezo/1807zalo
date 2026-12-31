//! Saves the files of conversations and plays voice messages, whichever screen is shown.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use gpui::{App, AsyncApp, Context, Entity, EventEmitter};

use crate::account_manager::{active_stamp, AccountStamp};
use crate::app_core::desktop::{open_external_url, reveal_in_file_manager};
use crate::app_core::drive_files::{
    ask_video, fetch_to_play, in_background, is_fetched, on_machine, play_file, play_file_of, remember_saved,
    video_file, voice_file, Ask, DriveFilesEvent, VOICE_LIMIT,
};
use crate::app_core::events::{GuiEvent, GuiTx};
use crate::app_core::model::downloads::{
    fetching_voice, link_to_open, not_fetched, open_fetched, Downloads, Reveal, Told, KEPT_COPY,
};
use crate::app_core::model::drive_files::{opening, Reporter};
use crate::app_core::model::videos::{Click, VideoState, Videos, PLAYING};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::downloaded_files::OnMachine;
use crate::drive_fetch::Wanted;
use crate::drive_local::touch;
use crate::local_backup::CANCELLED;

/// How often a thread that works for the user is asked whether it is done.
const ASK_EVERY: Duration = Duration::from_millis(100);

/// The answer of a thread. Waiting for it blocks none of the threads the app shares.
async fn answer_of<T>(answer: Receiver<T>, cx: &AsyncApp) -> Option<T> {
    loop {
        match answer.try_recv() {
            Ok(answer) => return Some(answer),
            Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => cx.background_executor().timer(ASK_EVERY).await,
        }
    }
}

/// How a file is opened that is not on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Away {
    /// From its copy on Drive, as the link at this address ends some day.
    Drive(String),
    /// At this address, in the browser.
    Link(String),
    /// It is brought to the download folder.
    Download(String),
}

/// What the user wants with a file of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAsk {
    /// Open it in its own program from this machine, else as `away` tells.
    Open { url: String, msg_id: String, file_name: String, away: Away },
    /// Keep a photo or video in the download folder.
    Save { url: String, file_name: String },
    /// Keep a file where the user picks.
    SaveAs { url: String, file_name: String },
    /// Bring a file to the download folder.
    Download { url: String, file_name: String },
    /// Show where it is on this machine.
    Reveal { url: String, msg_id: String, file_name: String, is_media: bool },
    /// Hear a voice message.
    Play { url: String, file_name: String, msg_id: String },
    /// See a video, or stop its download.
    Video(String),
}

pub struct Files {
    downloads: Downloads,
    settings: Entity<AppSettings>,
    videos: Videos,
    /// Told when a copy came to this machine.
    events: Option<GuiTx>,
}

impl EventEmitter<Told> for Files {}

impl Files {
    pub fn new(settings: Entity<AppSettings>) -> Self {
        Self { downloads: Downloads::default(), settings, videos: Videos::default(), events: None }
    }

    /// Tell what shows where files are, too, when a copy came to this machine.
    pub fn telling(mut self, events: GuiTx) -> Self {
        self.events = Some(events);
        self
    }

    /// What tells it for the account `uin`, from any thread.
    fn copied(&self, uin: String) -> impl FnOnce() + Send + 'static {
        let events = self.events.clone();
        move || {
            if let Some(events) = events {
                Reporter::new(&uin, events).send(DriveFilesEvent::Local);
            }
        }
    }

    /// Files on their way to the account `shown`, with how far each is.
    pub fn progress(&self, shown: &AccountStamp) -> Vec<(u64, String)> {
        self.downloads.progress(shown)
    }

    /// Where the file at `url` was saved.
    pub fn path_for(&self, url: &str) -> Option<&Path> {
        self.downloads.path_for(url)
    }

    /// How far the video at `url` is, for the account `uin`.
    pub fn video(&self, url: &str, uin: &str) -> VideoState {
        self.videos.state(url, || is_fetched(&video_file(uin, url)))
    }

    /// Another account is on screen: the videos of the last one stop.
    pub fn leave_account(&mut self) {
        self.videos = Videos::default();
    }

    /// The app or the hidden conversations are locked: no video on its way is played any more.
    pub fn stop_videos(&mut self) {
        self.videos.stop_all();
    }

    /// Do what the user of the account `origin` asked for.
    pub fn ask(&mut self, ask: FileAsk, origin: AccountStamp, cx: &mut Context<Self>) {
        match ask {
            FileAsk::Open { url, msg_id, file_name, away } => {
                self.open(Wanted { url, msg_id: Some(msg_id) }, file_name, away, origin, cx);
            }
            FileAsk::Save { url, file_name } => self.save(url, file_name, None, cx),
            FileAsk::SaveAs { url, file_name } => self.save_as(url, &file_name, origin, cx),
            FileAsk::Download { url, file_name } => {
                let dir = &self.settings.read(cx).download_dir;
                let (command, told) = self.downloads.download_file(url, file_name, origin, dir);
                cx.emit(told);
                send_command(command);
            }
            FileAsk::Reveal { url, msg_id, file_name, is_media } => {
                self.reveal(Wanted { url, msg_id: Some(msg_id) }, file_name, is_media, origin, cx);
            }
            FileAsk::Play { url, file_name, msg_id } => self.play(&url, &file_name, &msg_id, origin.uin, cx),
            FileAsk::Video(url) => self.click_video(url, origin.uin, cx),
        }
    }

    /// Keep a photo or video in the download folder, from the copy at `cached` if there is one.
    fn save(&mut self, url: String, file_name: String, cached: Option<PathBuf>, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx);
        let told = self.downloads.save_media(url, file_name, cached, settings, send_command);
        cx.emit(told);
    }

    /// Look for a file on this machine, then go on with what was found, unless another account is
    /// on screen by then.
    fn look_for(
        &self,
        wanted: Wanted,
        origin: AccountStamp,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, OnMachine, &mut Context<Self>) + 'static,
    ) {
        let uin = origin.uin.clone();
        let (done, look) = channel();
        std::thread::spawn(move || done.send(on_machine(&uin, &wanted)));
        cx.spawn(async move |files, cx| {
            let here = answer_of(look, cx).await.unwrap_or_default();
            let _ = files.update(cx, |files, cx| {
                if active_stamp() == origin {
                    then(files, here, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Open a file from this machine, else from where it is.
    fn open(&mut self, wanted: Wanted, name: String, away: Away, origin: AccountStamp, cx: &mut Context<Self>) {
        let (url, by) = (wanted.url.clone(), origin.clone());
        self.look_for(wanted.clone(), origin, cx, move |files, here, cx| {
            let kept = here.kept.clone();
            if let Some(path) = files.downloads.to_open(&url, here) {
                if kept.as_ref() == Some(&path) {
                    touch(&path);
                    files.copied(by.uin)();
                }
                if let Some(told) = open_fetched(&path) {
                    cx.emit(told);
                }
                return;
            }
            match away {
                Away::Drive(url) => {
                    cx.emit(Told::Info(opening(&name)));
                    let msg_id = wanted.msg_id.unwrap_or_default();
                    send_command(WorkerCmd::OpenStoredFile { url, msg_id, file_name: name });
                }
                Away::Link(url) => {
                    let opened = link_to_open(&url).and_then(|url| open_external_url(url).map_err(Told::Failed));
                    if let Err(told) = opened {
                        cx.emit(told);
                    }
                }
                Away::Download(url) => files.ask(FileAsk::Download { url, file_name: name }, by, cx),
            }
        });
    }

    /// Show where a file is on this machine. One that is not here is saved first.
    fn reveal(&mut self, wanted: Wanted, name: String, is_media: bool, origin: AccountStamp, cx: &mut Context<Self>) {
        if let Some(path) = self.downloads.path_for(&wanted.url).filter(|path| path.is_file()) {
            return reveal_in_file_manager(&path.display().to_string());
        }
        let (url, by) = (wanted.url.clone(), origin.clone());
        self.look_for(wanted, origin, cx, move |files, here, cx| {
            let settings = files.settings.read(cx);
            match files.downloads.reveal(&url, &name, is_media, here, settings, send_command) {
                Reveal::At(path) => reveal_in_file_manager(&path.display().to_string()),
                Reveal::Kept(path) => {
                    touch(&path);
                    reveal_in_file_manager(&path.display().to_string());
                    files.copied(by.uin)();
                    cx.emit(Told::Info(KEPT_COPY.to_owned()));
                }
                Reveal::AskWhere => files.save_as(url, &name, by, cx),
                Reveal::Saving { waits, told } => {
                    cx.emit(Told::Info(waits));
                    cx.emit(told);
                }
            }
        });
    }

    /// Ask where a file goes, then download it there and show it.
    fn save_as(&mut self, url: String, file_name: &str, origin: AccountStamp, cx: &mut Context<Self>) {
        if url.is_empty() {
            return;
        }
        let dialog = match self.downloads.ask_where(&url, file_name, self.settings.read(cx)) {
            Ok(dialog) => dialog,
            Err(told) => return cx.emit(told),
        };
        let (done, pick) = channel();
        std::thread::spawn(move || done.send(dialog.pick()));
        cx.spawn(async move |files, cx| {
            let picked = answer_of(pick, cx).await;
            let _ = files.update(cx, |files, cx| {
                files.downloads.dialog_open = false;
                let Some(picked) = picked.filter(|_| active_stamp() == origin) else { return };
                let downloads = &mut files.downloads;
                let answer =
                    files.settings.update(cx, |settings, _| downloads.picked_where(url, picked, origin, settings));
                if let Some((command, told)) = answer {
                    cx.emit(told);
                    command.map(send_command);
                }
            });
        })
        .detach();
    }

    /// Play a voice message in the default player: from this machine, else once it is downloaded.
    fn play(&mut self, url: &str, file_name: &str, msg_id: &str, uin: String, cx: &mut Context<Self>) {
        let target = voice_file(&uin, msg_id, file_name, url);
        if is_fetched(&target) {
            return play_file(&target);
        }
        cx.emit(fetching_voice(file_name));
        let (ask, player) = (Ask::message(url, msg_id), uin.clone());
        let (done, answer) = channel();
        in_background(move || async move {
            let fetched = fetch_to_play(ask, &target, VOICE_LIMIT).await;
            if fetched.is_ok() {
                play_file_of(&player, &target);
            }
            let _ = done.send(fetched);
        });
        cx.spawn(async move |files, cx| {
            let Some(answer) = answer_of(answer, cx).await else { return };
            if active_stamp().uin != uin {
                return;
            }
            let _ = files.update(cx, |files, cx| match answer {
                Ok(()) => files.copied(uin)(),
                Err(why) => cx.emit(not_fetched(why)),
            });
        })
        .detach();
    }

    /// Play a video in the default player: from this machine, else once it is downloaded. Another
    /// click stops the download.
    fn click_video(&mut self, url: String, uin: String, cx: &mut Context<Self>) {
        let target = video_file(&uin, &url);
        let transfer = match self.videos.click(&url, is_fetched(&target), chrono::Utc::now().timestamp_millis()) {
            Click::Play => return self.show_video(&target, cx),
            Click::Stopped | Click::Repeated => return cx.notify(),
            Click::Fetch(transfer) => transfer,
        };
        let (ask, file) = (ask_video(&url, &transfer, || {}), target.clone());
        let (done, answer) = channel();
        in_background(move || async move {
            let _ = done.send(fetch_to_play(ask, &file, u64::MAX).await);
        });
        cx.spawn(async move |files, cx| {
            let mut told = transfer.percent();
            let fetched = loop {
                match answer.try_recv() {
                    Ok(fetched) => break fetched,
                    Err(TryRecvError::Disconnected) => break Err("Tác vụ tải video kết thúc ngoài dự kiến".to_owned()),
                    Err(TryRecvError::Empty) => {}
                }
                if told != transfer.percent() {
                    told = transfer.percent();
                    let _ = files.update(cx, |_, cx| cx.notify());
                }
                cx.background_executor().timer(ASK_EVERY).await;
            };
            let _ = files.update(cx, |files, cx| {
                if active_stamp().uin != uin {
                    return;
                }
                if fetched.is_ok() {
                    files.copied(uin)();
                }
                let wanted = files.videos.ended(&url, transfer.stopped(), fetched.is_ok());
                match fetched {
                    Ok(()) if wanted => files.show_video(&target, cx),
                    Err(why) if why != CANCELLED => cx.emit(not_fetched(why)),
                    Ok(()) | Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_video(&mut self, path: &Path, cx: &mut Context<Self>) {
        play_file(path);
        cx.emit(Told::Info(PLAYING.into()));
    }

    /// Take the worker's news about a file. `is_ours` tells whether an account is still on screen.
    pub fn came(&mut self, event: GuiEvent, is_ours: impl Fn(&AccountStamp, &App) -> bool, cx: &mut Context<Self>) {
        let came = match event {
            GuiEvent::DownloadStarted { id, origin, file_name, url } => {
                if is_ours(&origin, cx) {
                    self.downloads.started(id, origin, file_name, url);
                }
                None
            }
            GuiEvent::DownloadProgress { id, origin, received, total } => {
                self.downloads.progressed(id, &origin, received, total);
                None
            }
            GuiEvent::DownloadFinished { id, origin, result } => {
                let result = result.filter(|_| is_ours(&origin, cx));
                self.downloads.finished(id, result).map(|(url, told)| (active_stamp().uin, url, told))
            }
            GuiEvent::FileDownloaded { url, result } => {
                let told = self.downloads.fetched(&url, result);
                Some((active_stamp().uin, url, told))
            }
            GuiEvent::MediaSaved { url, result } => {
                let uin = self.downloads.saved_for(&url);
                let told = self.downloads.media_saved(&url, result);
                Some((uin, url, told))
            }
            _ => None,
        };
        if let Some((uin, url, told)) = came {
            if let Told::Saved { path, .. } = &told {
                remember_saved(&uin, &url, path, self.copied(uin.clone()));
            }
            cx.emit(told);
        }
        cx.notify();
    }

    /// Stop the download `id`.
    pub fn stop(&self, id: u64) {
        send_command(WorkerCmd::CancelDownload { id });
    }
}
