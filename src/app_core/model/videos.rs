//! Videos of conversations: a click brings one to this machine, then hands it to the default
//! player. How far it is shows on its picture.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

pub const PLAYING: &str = "🎬 Đang mở video bằng trình phát của máy…";
pub const TRY_AGAIN: &str = "Thử lại";
pub const LINK_COPIED: &str = "Đã sao chép liên kết video vào bộ nhớ tạm";

const UNKNOWN: u8 = u8::MAX;
/// Clicks on one video this near to each other, in milliseconds, are one double click.
const DOUBLE_CLICK_MS: i64 = 400;

/// A download, shared with the thread that does it.
#[derive(Debug)]
pub struct Transfer {
    percent: AtomicU8,
    stopped: Arc<AtomicBool>,
}

impl Default for Transfer {
    fn default() -> Self {
        Self { percent: AtomicU8::new(UNKNOWN), stopped: Arc::default() }
    }
}

impl Transfer {
    /// `done` of `total` bytes are here; `total` is 0 when nobody told it. Returns whether that
    /// is another percent than before.
    pub fn report(&self, done: u64, total: u64) -> bool {
        if total == 0 {
            return false;
        }
        let percent = (u128::from(done.min(total)) * 100 / u128::from(total)) as u8;
        self.percent.swap(percent, Ordering::Relaxed) != percent
    }

    pub fn percent(&self) -> Option<u8> {
        Some(self.percent.load(Ordering::Relaxed)).filter(|percent| *percent != UNKNOWN)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Turns true when the download has to end.
    pub fn stopped(&self) -> &Arc<AtomicBool> {
        &self.stopped
    }
}

/// What the picture of a video shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VideoState {
    #[default]
    Idle,
    /// It is on this machine.
    Here,
    /// On its way, with how many percent are here.
    Coming(Option<u8>),
    Failed,
}

impl VideoState {
    /// What a click does.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Idle => "Bấm để tải và phát video",
            Self::Here => "Bấm để phát video",
            Self::Coming(_) => "Bấm để dừng tải",
            Self::Failed => "Bấm để tải lại video",
        }
    }

    /// Words on the picture.
    pub fn words(self) -> Option<String> {
        match self {
            Self::Idle => None,
            Self::Here => Some("Đã có trên máy".to_owned()),
            Self::Coming(Some(percent)) => Some(format!("Đang tải {percent}%")),
            Self::Coming(None) => Some("Đang tải…".to_owned()),
            Self::Failed => Some("Không tải được video".to_owned()),
        }
    }

    /// The line that stands for a video without a picture.
    pub fn line(self, kind: &str) -> String {
        match self {
            Self::Idle => format!("{kind} · Bấm để xem"),
            Self::Here => format!("{kind} · Đã có trên máy · Bấm để phát"),
            Self::Coming(_) => format!("{} · Bấm để dừng", self.words().unwrap_or_default()),
            Self::Failed => "Không tải được video · Bấm để thử lại".to_owned(),
        }
    }
}

/// What follows from a click on a video.
#[derive(Debug, Clone)]
pub enum Click {
    /// It is here: play it.
    Play,
    /// Download it and tell [`Videos::ended`]. It is played after that.
    Fetch(Arc<Transfer>),
    /// It was on its way and is not wanted any more.
    Stopped,
    /// The second half of a double click.
    Repeated,
}

#[derive(Debug)]
enum Stage {
    Coming(Arc<Transfer>),
    Failed,
}

/// The videos of the account on screen, by their address.
#[derive(Debug, Default)]
pub struct Videos {
    stages: HashMap<String, Stage>,
    /// Whether the machine has a copy, looked up once.
    here: RefCell<HashMap<String, bool>>,
    /// The video clicked last, and when.
    clicked: Option<(String, i64)>,
}

impl Videos {
    /// `is_here` looks for the copy on this machine.
    pub fn state(&self, url: &str, is_here: impl FnOnce() -> bool) -> VideoState {
        match self.stages.get(url) {
            Some(Stage::Coming(transfer)) => return VideoState::Coming(transfer.percent()),
            Some(Stage::Failed) => return VideoState::Failed,
            None => {}
        }
        if url.is_empty() {
            return VideoState::Idle;
        }
        let known = self.here.borrow().get(url).copied();
        let is_here = known.unwrap_or_else(|| {
            let found = is_here();
            self.here.borrow_mut().insert(url.to_owned(), found);
            found
        });
        if is_here {
            VideoState::Here
        } else {
            VideoState::Idle
        }
    }

    /// The user clicked a video at `now` in milliseconds. `is_here`: its copy is on this machine.
    pub fn click(&mut self, url: &str, is_here: bool, now: i64) -> Click {
        let last = self.clicked.replace((url.to_owned(), now));
        if last.is_some_and(|(last, at)| last == url && (0..DOUBLE_CLICK_MS).contains(&(now - at))) {
            return Click::Repeated;
        }
        self.here.get_mut().insert(url.to_owned(), is_here);
        if let Some(Stage::Coming(transfer)) = self.stages.remove(url) {
            transfer.stop();
            return Click::Stopped;
        }
        if is_here {
            return Click::Play;
        }
        let transfer = Arc::<Transfer>::default();
        self.stages.insert(url.to_owned(), Stage::Coming(transfer.clone()));
        Click::Fetch(transfer)
    }

    /// Stop every download, so that none is played over a lock screen.
    pub fn stop_all(&mut self) {
        self.stages.retain(|_, stage| match stage {
            Stage::Coming(transfer) => {
                transfer.stop();
                false
            }
            Stage::Failed => true,
        });
    }

    /// The download that `stopped` belongs to ended, with the file here or not. Returns whether it is
    /// still wanted.
    pub fn ended(&mut self, url: &str, stopped: &Arc<AtomicBool>, is_here: bool) -> bool {
        if is_here {
            self.here.get_mut().insert(url.to_owned(), true);
        }
        let current = self.stages.get(url).is_some_and(|stage| match stage {
            Stage::Coming(transfer) => Arc::ptr_eq(transfer.stopped(), stopped),
            Stage::Failed => false,
        });
        if current {
            self.stages.remove(url);
            if !is_here {
                self.stages.insert(url.to_owned(), Stage::Failed);
            }
        }
        current
    }
}

/// Nobody waits for them once the account leaves the screen.
impl Drop for Videos {
    fn drop(&mut self) {
        self.stop_all();
    }
}
