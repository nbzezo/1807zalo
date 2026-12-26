//! Saves the files of conversations and plays voice messages, whichever screen is shown.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

use gpui::{App, AsyncApp, Context, Entity, EventEmitter};

use crate::account_manager::{active_stamp, AccountStamp};
use crate::app_core::desktop::reveal_in_file_manager;
use crate::app_core::drive_files::{
    fetch_to_play, in_background, is_fetched, play_voice, play_voice_of, remember_saved, voice_file, Ask, VOICE_LIMIT,
};
use crate::app_core::events::GuiEvent;
use crate::app_core::model::downloads::{fetching_voice, not_fetched, Downloads, Reveal, Told};
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::{send_command, WorkerCmd};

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

/// What the user wants with a file of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAsk {
    /// Keep a photo or video in the download folder.
    Save { url: String, file_name: String },
    /// Keep a file where the user picks.
    SaveAs { url: String, file_name: String },
    /// Bring a file to the download folder.
    Download { url: String, file_name: String },
    /// Show where it was saved.
    Reveal { url: String, file_name: String, is_media: bool },
    /// Hear a voice message.
    Play { url: String, file_name: String, msg_id: String },
}

pub struct Files {
    downloads: Downloads,
    settings: Entity<AppSettings>,
}

impl EventEmitter<Told> for Files {}

impl Files {
    pub fn new(settings: Entity<AppSettings>) -> Self {
        Self { downloads: Downloads::default(), settings }
    }

    /// Files on their way to the account `shown`, with how far each is.
    pub fn progress(&self, shown: &AccountStamp) -> Vec<(u64, String)> {
        self.downloads.progress(shown)
    }

    /// Where the file at `url` was saved.
    pub fn path_for(&self, url: &str) -> Option<&Path> {
        self.downloads.path_for(url)
    }

    /// Do what the user of the account `origin` asked for.
    pub fn ask(&mut self, ask: FileAsk, origin: AccountStamp, cx: &mut Context<Self>) {
        match ask {
            FileAsk::Save { url, file_name } => self.save(url, file_name, None, cx),
            FileAsk::SaveAs { url, file_name } => self.save_as(url, &file_name, origin, cx),
            FileAsk::Download { url, file_name } => {
                let dir = &self.settings.read(cx).download_dir;
                let (command, told) = self.downloads.download_file(url, file_name, origin, dir);
                cx.emit(told);
                send_command(command);
            }
            FileAsk::Reveal { url, file_name, is_media } => {
                let settings = self.settings.read(cx);
                match self.downloads.reveal(&url, &file_name, is_media, settings, send_command) {
                    Reveal::At(path) => reveal_in_file_manager(&path.display().to_string()),
                    Reveal::AskWhere => self.save_as(url, &file_name, origin, cx),
                    Reveal::Saving { waits, told } => {
                        cx.emit(Told::Info(waits));
                        cx.emit(told);
                    }
                }
            }
            FileAsk::Play { url, file_name, msg_id } => self.play(&url, &file_name, &msg_id, origin.uin, cx),
        }
    }

    /// Keep a photo or video in the download folder, from the copy at `cached` if there is one.
    fn save(&mut self, url: String, file_name: String, cached: Option<PathBuf>, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx);
        let told = self.downloads.save_media(url, file_name, cached, settings, send_command);
        cx.emit(told);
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
            return play_voice(&target);
        }
        cx.emit(fetching_voice(file_name));
        let (ask, player) = (Ask::message(url, msg_id), uin.clone());
        let (done, answer) = channel();
        in_background(move || async move {
            let fetched = fetch_to_play(ask, &target, VOICE_LIMIT).await;
            if fetched.is_ok() {
                play_voice_of(&player, &target);
            }
            let _ = done.send(fetched);
        });
        cx.spawn(async move |files, cx| {
            if let Some(Err(why)) = answer_of(answer, cx).await {
                if active_stamp().uin == uin {
                    let _ = files.update(cx, |_, cx| cx.emit(not_fetched(why)));
                }
            }
        })
        .detach();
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
                remember_saved(&uin, &url, path, || {});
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
