//! The call recordings of the signed-in account: which there are, and the one that is heard.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{Context, EventEmitter, Task};

use crate::app_core::desktop::reveal_in_file_manager;
use crate::call_card::CallOutcome;
use crate::call_library::{self, CallLine, Recording};
use crate::call_playback::{system_output, OpenOutput, Playback, Progress};
use crate::call_recording::{recordings_dir_for, unfinished_in, Unfinished};

/// How often the place in the recording is shown anew.
const HEARD_EVERY: Duration = Duration::from_millis(200);
/// How often a file that is still being written is looked at, and how many times.
const SAVED_EVERY: Duration = Duration::from_millis(300);
const SAVED_LOOKS: usize = 100;
const SPEEDS: [f32; 3] = [1.0, 1.5, 2.0];

/// What the card of a call says about its recording.
#[derive(Debug, Clone, PartialEq)]
pub enum CallAudio {
    /// The file is still being written.
    Saving,
    /// There was one, but its file is gone.
    Gone,
    Here(Heard),
}

/// A recording that can be heard.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub path: PathBuf,
    pub at_ms: u64,
    pub length_ms: u64,
    pub playing: bool,
    pub speed: f32,
}

/// What a click on the player of a card asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum HearAsk {
    /// Play, or stop playing.
    Toggle(PathBuf),
    /// Go to this part of the recording, from 0 to 1.
    Seek(PathBuf, f32),
    Faster,
    Reveal(PathBuf),
}

pub enum RecordingsEvent {
    /// Other cards have a recording than before.
    Listed,
    Failed(String),
}

pub struct Recordings {
    dir: Option<PathBuf>,
    output: OpenOutput,
    all: Vec<Recording>,
    saving: Vec<Unfinished>,
    /// Where each recording goes on.
    places: HashMap<PathBuf, u64>,
    speed: f32,
    heard: Option<(PathBuf, Playback)>,
    looks: Option<Task<()>>,
    clock: Option<Task<()>>,
}

impl EventEmitter<RecordingsEvent> for Recordings {}

impl Recordings {
    pub fn new(uin: &str) -> Self {
        Self {
            dir: recordings_dir_for(uin),
            output: system_output,
            all: Vec::new(),
            saving: Vec::new(),
            places: HashMap::new(),
            speed: 1.0,
            heard: None,
            looks: None,
            clock: None,
        }
    }

    /// Play on something else than the loudspeaker of the system, for tests.
    pub fn play_on(&mut self, output: OpenOutput) {
        self.output = output;
    }

    /// Look which recordings there are, until those of calls that ended by now are complete.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.dir.clone() else { return };
        let asked_ms = chrono::Utc::now().timestamp_millis();
        self.looks = Some(cx.spawn(async move |view, cx| {
            for _ in 0..SAVED_LOOKS {
                let dir = dir.clone();
                let looked = cx.background_executor().spawn(async move {
                    let unfinished = unfinished_in(&dir);
                    let paths: Vec<_> = unfinished.iter().map(|one| one.path.clone()).collect();
                    (call_library::read(&dir, &paths), unfinished)
                });
                let (all, mut saving) = looked.await;
                saving.retain(|one| one.started_ms <= asked_ms);
                let waits = !saving.is_empty();
                if view.update(cx, |view, cx| view.listed(all, saving, cx)).is_err() || !waits {
                    return;
                }
                cx.background_executor().timer(SAVED_EVERY).await;
            }
            let _ = view.update(cx, |view, cx| view.listed(view.all.clone(), Vec::new(), cx));
        }));
    }

    fn listed(&mut self, all: Vec<Recording>, saving: Vec<Unfinished>, cx: &mut Context<Self>) {
        if self.all != all || self.saving != saving {
            (self.all, self.saving) = (all, saving);
            cx.emit(RecordingsEvent::Listed);
            cx.notify();
        }
    }

    /// What there is to hear of the call `line` is about.
    pub fn of(&self, line: &CallLine<'_>) -> Option<CallAudio> {
        let saves = |one: &Unfinished| one.thread_id == line.thread_id && line.ts_ms >= one.started_ms - 1000;
        if line.card.outcome == CallOutcome::Ended && self.saving.iter().any(saves) {
            return Some(CallAudio::Saving);
        }
        let found = call_library::find(&self.all, line)?;
        if !found.exists {
            return Some(CallAudio::Gone);
        }
        let playing = self.heard.as_ref().filter(|(path, _)| *path == found.path);
        let at_ms = match playing {
            Some((_, playback)) => playback.at_ms(),
            None => self.places.get(&found.path).copied().unwrap_or(0),
        };
        Some(CallAudio::Here(Heard {
            path: found.path.clone(),
            at_ms: at_ms.min(found.duration_ms),
            length_ms: found.duration_ms,
            playing: playing.is_some(),
            speed: self.speed,
        }))
    }

    pub fn ask(&mut self, ask: HearAsk, cx: &mut Context<Self>) {
        match ask {
            HearAsk::Toggle(path) => {
                let was_heard = self.heard.as_ref().is_some_and(|(heard, _)| *heard == path);
                self.pause(cx);
                if !was_heard {
                    self.play(path, cx);
                }
            }
            HearAsk::Seek(path, part) => {
                let length = self.all.iter().find(|one| one.path == path).map_or(0, |one| one.duration_ms);
                let to = (length as f64 * f64::from(part.clamp(0.0, 1.0))) as u64;
                match &self.heard {
                    Some((heard, playback)) if *heard == path => playback.jump(to),
                    _ => {
                        self.places.insert(path, to);
                    }
                }
            }
            HearAsk::Faster => {
                let next = SPEEDS.iter().position(|speed| *speed == self.speed).map_or(0, |at| at + 1);
                self.speed = SPEEDS.get(next).copied().unwrap_or(1.0);
                if let Some((_, playback)) = &self.heard {
                    playback.set_speed(self.speed);
                }
            }
            HearAsk::Reveal(path) => {
                if path.is_file() {
                    reveal_in_file_manager(&path.display().to_string());
                } else {
                    self.look(cx);
                }
            }
        }
        cx.notify();
    }

    fn play(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !path.is_file() {
            return self.look(cx);
        }
        let from = self.places.get(&path).copied().unwrap_or(0);
        let from = if from >= self.length_of(&path) { 0 } else { from };
        let playback = Playback::start(path.clone(), from, self.speed, self.output);
        self.heard = Some((path, playback));
        self.clock = Some(cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(HEARD_EVERY).await;
            if !view.update(cx, Self::follow).unwrap_or(false) {
                return;
            }
        }));
    }

    fn length_of(&self, path: &Path) -> u64 {
        self.all.iter().find(|one| one.path == path).map_or(0, |one| one.duration_ms)
    }

    /// Show how far the recording is. Returns whether it goes on.
    fn follow(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((path, playback)) = &self.heard else { return false };
        cx.notify();
        match playback.progress() {
            Progress::Playing => return true,
            Progress::Ended => {
                self.places.remove(path);
            }
            Progress::Failed(why) => {
                self.places.insert(path.clone(), playback.at_ms());
                cx.emit(RecordingsEvent::Failed(format!("Không phát được ghi âm: {why}")));
            }
        }
        self.heard = None;
        false
    }

    /// Be silent, and remember where to go on.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some((path, playback)) = self.heard.take() {
            self.places.insert(path, playback.at_ms());
            self.clock = None;
            cx.notify();
        }
    }
}
