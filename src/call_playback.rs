//! Plays a call recording inside the app: from any place, and faster without a higher voice.
//!
//! A thread decodes the file as it is heard, so a long call never sits in memory.

use std::any::Any;
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Samples of one piece of sound, which overlaps the one before it.
const PIECE: usize = 320;
/// How far a piece may move to continue the wave of the one before it.
const REACH: usize = 160;
/// Encoded bytes read at once.
const READ: usize = 4096;
/// Frames decoded before the wanted one, which it is built upon.
const WARM_UP: u64 = 2;
/// How often the thread looks for work, and the part of a second it keeps ready.
const TURN: Duration = Duration::from_millis(15);
const AHEAD: usize = 5;
const NOWHERE: u64 = u64::MAX;

/// A recording that is read piece by piece, both sides of the call mixed into one.
pub struct Track {
    file: std::fs::File,
    decoder: rusty_mp3::Mp3Decoder,
    rate: u32,
    frame_bytes: u64,
    frame_samples: u64,
    /// Decoded sound around the place that is heard; the first sample has the number `base`.
    sound: Vec<f32>,
    base: u64,
    /// Place in `sound` the next piece starts at.
    at: f64,
    /// What would follow the last piece at the usual speed.
    follows: Vec<f32>,
    /// Decoded samples still to be thrown away after a jump.
    skip: usize,
    ended: bool,
}

impl Track {
    /// # Errors
    /// Returns an error when the file cannot be read or is not a recording.
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = std::fs::File::open(path).context("Không mở được file ghi âm")?;
        let mut head = [0; 4];
        file.read_exact(&mut head).context("File ghi âm bị hỏng")?;
        let header = rusty_mp3::header::FrameHeader::parse(head).map_err(|_| anyhow!("File ghi âm bị hỏng"))?;
        let mut track = Self {
            file,
            decoder: rusty_mp3::Mp3Decoder::new(),
            rate: header.sample_rate.max(1),
            frame_bytes: header.frame_size().max(1) as u64,
            frame_samples: if header.sample_rate >= 32_000 { 1152 } else { 576 },
            sound: Vec::new(),
            base: 0,
            at: 0.0,
            follows: Vec::new(),
            skip: 0,
            ended: false,
        };
        track.seek(0)?;
        Ok(track)
    }

    /// Samples a second.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Go on `ms` milliseconds from the start.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read.
    pub fn seek(&mut self, ms: u64) -> Result<()> {
        let sample = ms.saturating_mul(u64::from(self.rate)) / 1000;
        let frame = sample / self.frame_samples;
        let first = frame.saturating_sub(WARM_UP);
        self.file.seek(SeekFrom::Start(first * self.frame_bytes)).context("Không đọc được file ghi âm")?;
        self.decoder = rusty_mp3::Mp3Decoder::new();
        self.sound.clear();
        self.follows.clear();
        self.skip = ((frame - first) * self.frame_samples) as usize;
        self.base = frame * self.frame_samples;
        self.at = (sample - self.base) as f64;
        self.ended = false;
        Ok(())
    }

    /// Where the next piece starts, in milliseconds.
    #[must_use]
    pub fn at_ms(&self) -> u64 {
        (self.base + self.at as u64) * 1000 / u64::from(self.rate)
    }

    /// The next piece at `speed` times the usual one, or `None` at the end.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read.
    pub fn next(&mut self, speed: f32) -> Result<Option<Vec<f32>>> {
        let here = self.at as usize;
        self.decode_to(here + REACH + 2 * PIECE)?;
        if here >= self.sound.len() {
            return Ok(None);
        }
        if self.follows.is_empty() {
            self.follows = self.piece(here);
        }
        let from = self.best_start(here);
        let next = self.piece(from);
        let blend = |(place, (old, new)): (usize, (&f32, &f32))| {
            let part = place as f32 / PIECE as f32;
            old * (1.0 - part) + new * part
        };
        let heard = self.follows.iter().zip(&next).enumerate().map(blend).collect();
        self.follows = self.piece(from + PIECE);
        self.at += PIECE as f64 * f64::from(speed);
        let past = (self.at as usize).saturating_sub(REACH).min(self.sound.len());
        if past > self.rate as usize {
            self.sound.drain(..past);
            self.base += past as u64;
            self.at -= past as f64;
        }
        Ok(Some(heard))
    }

    /// `PIECE` samples from `start`, silent after the end.
    fn piece(&self, start: usize) -> Vec<f32> {
        let mut piece: Vec<f32> = self.sound.iter().skip(start).take(PIECE).copied().collect();
        piece.resize(PIECE, 0.0);
        piece
    }

    /// The start near `here` whose wave is most like the one that should follow.
    fn best_start(&self, here: usize) -> usize {
        let likeness = |start: usize| {
            let Some(piece) = self.sound.get(start..start + PIECE) else { return f32::MIN };
            let (mut same, mut power) = (0.0, 1e-6);
            for (sample, wanted) in piece.iter().zip(&self.follows) {
                same += sample * wanted;
                power += sample * sample;
            }
            same / power.sqrt()
        };
        let mut best = (here, likeness(here));
        for start in here.saturating_sub(REACH)..=here + REACH {
            let found = likeness(start);
            if found > best.1 {
                best = (start, found);
            }
        }
        best.0
    }

    /// Decode until there are `wanted` samples or the file ends.
    fn decode_to(&mut self, wanted: usize) -> Result<()> {
        let mut bytes = [0; READ];
        while self.sound.len() < wanted && !self.ended {
            let count = self.file.read(&mut bytes).context("Không đọc được file ghi âm")?;
            self.ended = count == 0;
            self.decoder.push(bytes.get(..count).unwrap_or_default());
            while let Ok(frame) = self.decoder.next_frame() {
                let sides = usize::from(frame.channels.max(1));
                let mixed = frame.samples.chunks(sides).map(|sides| sides.iter().sum::<f32>().clamp(-1.0, 1.0));
                let skipped = self.skip.min(frame.samples.len() / sides);
                self.skip -= skipped;
                self.sound.extend(mixed.skip(skipped));
            }
        }
        Ok(())
    }
}

/// What the player and its owner tell each other.
struct Shared {
    at_ms: AtomicU64,
    /// Where to jump to, or `NOWHERE`.
    jump_ms: AtomicU64,
    /// In thousandths.
    speed: AtomicU32,
    stopped: AtomicBool,
    ended: AtomicBool,
    failed: Mutex<Option<String>>,
    /// Sound that is ready to be heard.
    ready: Mutex<VecDeque<f32>>,
}

impl Shared {
    fn fail(&self, why: String) {
        crate::logger::log_error("call_playback", &why);
        if let Ok(mut failed) = self.failed.lock() {
            failed.get_or_insert(why);
        }
    }
}

/// Hands the sound of a recording to a loudspeaker.
pub struct Feed {
    shared: Arc<Shared>,
    rate: u32,
    /// The samples the loudspeaker is between, and how far it is from the first to the second.
    between: (f32, f32),
    part: f64,
}

impl Feed {
    /// Fill `out` for a device that plays `rate` samples a second on each of `channels`.
    pub fn fill(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        let step = f64::from(self.rate) / f64::from(rate.max(1));
        let Ok(mut ready) = self.shared.ready.lock() else { return out.fill(0.0) };
        for speakers in out.chunks_mut(channels.max(1)) {
            self.part += step;
            while self.part >= 1.0 {
                self.part -= 1.0;
                self.between = (self.between.1, ready.pop_front().unwrap_or(0.0));
            }
            let (first, second) = self.between;
            speakers.fill(first + (second - first) * self.part as f32);
        }
    }

    /// Tell that the device cannot go on.
    pub fn failing(&self) -> impl Fn(String) + Send + 'static {
        let shared = self.shared.clone();
        move |why| shared.fail(why)
    }
}

/// Opens a loudspeaker, which plays as long as what is returned lives.
pub type OpenOutput = fn(Feed) -> Result<Box<dyn Any>>;

/// The loudspeaker the system uses.
///
/// # Errors
/// Returns an error when there is none or it cannot be opened.
pub fn system_output(mut feed: Feed) -> Result<Box<dyn Any>> {
    const NO_DEVICE: &str = "Không mở được loa của máy";
    let device = crate::media::audio_host().default_output_device().context(NO_DEVICE)?;
    let config = device.default_output_config().context(NO_DEVICE)?;
    let (rate, channels) = (config.sample_rate().0, usize::from(config.channels()));
    let failing = feed.failing();
    let failed = move |error| failing(format!("Loa của máy đã ngắt: {error}"));
    let fill = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| feed.fill(out, channels, rate);
    let stream = device.build_output_stream(&config.into(), fill, failed, None).context(NO_DEVICE)?;
    stream.play().context(NO_DEVICE)?;
    Ok(Box::new(stream))
}

/// How far a recording that was started is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Playing,
    Ended,
    Failed(String),
}

/// A recording that is heard as long as this lives.
pub struct Playback {
    shared: Arc<Shared>,
}

impl Playback {
    /// Play the file at `path` from `from_ms` on.
    #[must_use]
    pub fn start(path: PathBuf, from_ms: u64, speed: f32, output: OpenOutput) -> Self {
        let shared = Arc::new(Shared {
            at_ms: AtomicU64::new(from_ms),
            jump_ms: AtomicU64::new(NOWHERE),
            speed: AtomicU32::new(thousandths(speed)),
            stopped: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            failed: Mutex::new(None),
            ready: Mutex::new(VecDeque::new()),
        });
        let player = shared.clone();
        let spawned = std::thread::Builder::new().name("call-playback".into()).spawn(move || {
            if let Err(error) = play(&path, from_ms, &player, output) {
                player.fail(format!("{error:#}"));
            }
        });
        if let Err(error) = spawned {
            shared.fail(format!("Không khởi động được trình phát: {error}"));
        }
        Self { shared }
    }

    #[must_use]
    pub fn at_ms(&self) -> u64 {
        match self.shared.jump_ms.load(Ordering::Acquire) {
            NOWHERE => self.shared.at_ms.load(Ordering::Acquire),
            jump => jump,
        }
    }

    pub fn jump(&self, ms: u64) {
        self.shared.jump_ms.store(ms.min(NOWHERE - 1), Ordering::Release);
    }

    pub fn set_speed(&self, speed: f32) {
        self.shared.speed.store(thousandths(speed), Ordering::Relaxed);
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        if let Some(why) = self.shared.failed.lock().ok().and_then(|failed| failed.clone()) {
            return Progress::Failed(why);
        }
        if self.shared.ended.load(Ordering::Acquire) {
            Progress::Ended
        } else {
            Progress::Playing
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
    }
}

fn thousandths(speed: f32) -> u32 {
    (speed * 1000.0) as u32
}

/// Keep a little sound ready until the end or until nobody listens any more.
fn play(path: &Path, from_ms: u64, shared: &Arc<Shared>, output: OpenOutput) -> Result<()> {
    let mut track = Track::open(path)?;
    track.seek(from_ms)?;
    let rate = track.rate();
    let _heard = output(Feed { shared: shared.clone(), rate, between: (0.0, 0.0), part: 0.0 })?;
    let waiting = || shared.ready.lock().map_or(0, |ready| ready.len());
    while !shared.stopped.load(Ordering::Relaxed) {
        let speed = shared.speed.load(Ordering::Relaxed) as f32 / 1000.0;
        let jump = shared.jump_ms.load(Ordering::Acquire);
        if jump != NOWHERE {
            track.seek(jump)?;
            if let Ok(mut ready) = shared.ready.lock() {
                ready.clear();
            }
            shared.at_ms.store(jump, Ordering::Release);
            let _ = shared.jump_ms.compare_exchange(jump, NOWHERE, Ordering::AcqRel, Ordering::Acquire);
        }
        let mut over = false;
        while !over && waiting() < rate as usize / AHEAD {
            match track.next(speed)? {
                Some(piece) => {
                    if let Ok(mut ready) = shared.ready.lock() {
                        ready.extend(piece);
                    }
                }
                None => over = true,
            }
        }
        let unheard = waiting() as f32 * speed * 1000.0 / rate as f32;
        shared.at_ms.store(track.at_ms().saturating_sub(unheard as u64), Ordering::Release);
        if over && waiting() == 0 {
            shared.ended.store(true, Ordering::Release);
            break;
        }
        std::thread::sleep(TURN);
    }
    Ok(())
}
