//! Automatic call recording.
//!
//! The media loop hands every 20 ms microphone frame and every decoded peer frame to a tap. A
//! writer thread mixes them into a stereo stream (left = this side, right = everyone else) and
//! encodes it to an MP3 file as the call goes, so a long call never sits in memory and a crash
//! still leaves a playable file. Recording is purely local: nothing is sent on the wire.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, VecDeque};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Mutex;
use std::thread::JoinHandle;

use crate::media::{FRAME_SAMPLES, SAMPLE_RATE};

/// Folder under the per-account media directory that holds call recordings.
pub const RECORDINGS_FOLDER: &str = "calls";
/// Peer audio buffered before it is mixed, absorbing network jitter.
pub const PEER_PRIME_SAMPLES: usize = FRAME_SAMPLES * 3;
/// Upper bound of buffered peer audio; older samples are dropped beyond it.
pub const PEER_MAX_SAMPLES: usize = FRAME_SAMPLES * 25;
/// Microphone frames another media leg must deliver alone before it takes over the clock.
pub const MIC_TAKEOVER_FRAMES: u32 = 25;
/// Recordings shorter than this are discarded.
pub const MIN_KEEP_FRAMES: u64 = 50;
const TAP_QUEUE_FRAMES: usize = 512;
const MP3_BITRATE_KBPS: u32 = 64;
const LABEL_MAX_CHARS: usize = 40;
const FALLBACK_LABEL: &str = "cuoc-goi";

static AUTO_RECORD: AtomicBool = AtomicBool::new(false);
static TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
static UNFINISHED: Mutex<Vec<Unfinished>> = Mutex::new(Vec::new());
static ACTIVE_TAP: Mutex<Option<(u64, RecordingTap)>> = Mutex::new(None);

/// Turn automatic recording of calls on or off. Turning it off pauses a running recording.
pub fn set_auto_record(enabled: bool) {
    AUTO_RECORD.store(enabled, Ordering::Relaxed);
}

/// Whether calls are recorded automatically.
pub fn auto_record_enabled() -> bool {
    AUTO_RECORD.load(Ordering::Relaxed)
}

/// Whether the current call is being written to a recording right now.
pub fn is_recording() -> bool {
    TAP_ACTIVE.load(Ordering::Relaxed) && auto_record_enabled()
}

/// Folder that holds the call recordings of `uin`, or `None` for an unsafe account id.
pub fn recordings_dir_for(uin: &str) -> Option<PathBuf> {
    crate::account_manager::is_safe_uin(uin)
        .then(|| crate::storage_manager::media_account_dir(uin).join(RECORDINGS_FOLDER))
}

/// Offer one microphone frame of media leg `slot` to the running recording, if any.
pub fn tap_mic(slot: u16, frame: &[f32]) {
    with_active_tap(|tap| tap.mic(slot, frame));
}

/// Offer decoded peer audio of media leg `slot` to the running recording, if any.
pub fn tap_peer(slot: u16, pcm: &[f32]) {
    with_active_tap(|tap| tap.peer(slot, pcm));
}

fn with_active_tap(f: impl FnOnce(&RecordingTap)) {
    if !is_recording() {
        return;
    }
    if let Ok(guard) = ACTIVE_TAP.lock() {
        if let Some((_, tap)) = guard.as_ref() {
            f(tap);
        }
    }
}

/// Turn a contact or group name into a safe file-name fragment.
pub fn sanitize_label(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_sep = false;
    for ch in raw.trim().chars() {
        if out.chars().count() >= LABEL_MAX_CHARS {
            break;
        }
        if ch.is_alphanumeric() {
            if pending_sep && !out.is_empty() {
                out.push('_');
            }
            pending_sep = false;
            out.push(ch);
        } else {
            pending_sep = true;
        }
    }
    if out.is_empty() {
        FALLBACK_LABEL.to_string()
    } else {
        out
    }
}

/// File name of a recording that started at `stamp` (already formatted, e.g. `2026-12-23_14-05-09`).
pub fn recording_file_name(stamp: &str, label: &str) -> String {
    format!("{stamp}_{}.mp3", sanitize_label(label))
}

#[derive(Default)]
struct PeerQueue {
    samples: VecDeque<f32>,
    primed: bool,
}

/// Mixes the microphone and every peer leg into interleaved stereo frames.
///
/// The microphone of one media leg is the clock: each of its frames produces one output frame.
/// Peer audio waits in a short jitter buffer; when it runs dry the right channel is silent, so a
/// lost packet becomes a gap instead of shifting the rest of the conversation.
#[derive(Default)]
pub struct CallMixer {
    peers: BTreeMap<u16, PeerQueue>,
    mic_owner: Option<u16>,
    foreign_frames: u32,
    peer_samples_mixed: u64,
}

impl CallMixer {
    /// Create an empty mixer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue decoded audio of the peer on media leg `slot`.
    pub fn push_peer(&mut self, slot: u16, pcm: &[f32]) {
        let queue = self.peers.entry(slot).or_default();
        queue.samples.extend(pcm.iter().copied());
        if queue.samples.len() > PEER_MAX_SAMPLES {
            let excess = queue.samples.len() - PEER_PRIME_SAMPLES;
            queue.samples.drain(..excess);
        }
    }

    /// Mix one microphone frame of leg `slot`. Returns interleaved stereo, or `None` when the
    /// frame comes from a leg that does not drive the clock (group calls capture once per leg).
    pub fn mix_mic_frame(&mut self, slot: u16, mic: &[f32]) -> Option<Vec<f32>> {
        match self.mic_owner {
            Some(owner) if owner == slot => self.foreign_frames = 0,
            Some(_) => {
                self.foreign_frames += 1;
                if self.foreign_frames <= MIC_TAKEOVER_FRAMES {
                    return None;
                }
                self.mic_owner = Some(slot);
                self.foreign_frames = 0;
            }
            None => self.mic_owner = Some(slot),
        }
        let mut right = vec![0.0_f32; mic.len()];
        for queue in self.peers.values_mut() {
            if !queue.primed {
                queue.primed = queue.samples.len() >= PEER_PRIME_SAMPLES;
            }
            if !queue.primed {
                continue;
            }
            let take = queue.samples.len().min(right.len());
            for (dst, src) in right.iter_mut().zip(queue.samples.drain(..take)) {
                *dst += src;
            }
            self.peer_samples_mixed += take as u64;
            if take < right.len() {
                queue.primed = false;
            }
        }
        let mut stereo = Vec::with_capacity(mic.len() * 2);
        for (l, r) in mic.iter().zip(right.iter()) {
            stereo.push(l.clamp(-1.0, 1.0));
            stereo.push(r.clamp(-1.0, 1.0));
        }
        Some(stereo)
    }

    /// Total peer samples that reached the output so far.
    pub fn peer_samples_mixed(&self) -> u64 {
        self.peer_samples_mixed
    }
}

enum TapFrame {
    Mic(u16, Vec<f32>),
    Peer(u16, Vec<f32>),
}

/// Cheap, non-blocking handle the media threads use to feed a recording.
#[derive(Clone)]
pub struct RecordingTap {
    tx: SyncSender<TapFrame>,
}

impl RecordingTap {
    /// Offer one microphone frame; dropped when the writer is behind.
    pub fn mic(&self, slot: u16, frame: &[f32]) {
        let _ = self.tx.try_send(TapFrame::Mic(slot, frame.to_vec()));
    }

    /// Offer decoded peer audio; dropped when the writer is behind.
    pub fn peer(&self, slot: u16, pcm: &[f32]) {
        let _ = self.tx.try_send(TapFrame::Peer(slot, pcm.to_vec()));
    }
}

/// Outcome of one finished recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingSummary {
    /// The saved file, or `None` when the recording was discarded or could not be written.
    pub path: Option<PathBuf>,
    /// Recorded duration in milliseconds.
    pub duration_ms: u64,
}

/// A recording whose file is still being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfinished {
    pub path: PathBuf,
    /// The conversation of the call.
    pub thread_id: String,
    pub started_ms: i64,
}

/// The recordings in `dir` whose files are still being written.
pub fn unfinished_in(dir: &Path) -> Vec<Unfinished> {
    let all = UNFINISHED.lock().map(|all| all.clone()).unwrap_or_default();
    all.into_iter().filter(|one| one.path.parent() == Some(dir)).collect()
}

/// Notes a finished recording for its conversation. Dropping it tells that the file is complete.
struct CallNote(Unfinished);

impl CallNote {
    fn begin(path: &Path, thread_id: &str) -> Self {
        let started_ms = chrono::Utc::now().timestamp_millis();
        // The list of conversations names groups without a prefix.
        let thread_id = crate::chat::canonical_group_id(thread_id);
        let one = Unfinished { path: path.to_path_buf(), thread_id, started_ms };
        if let Ok(mut all) = UNFINISHED.lock() {
            all.push(one.clone());
        }
        Self(one)
    }

    fn keep(&self, duration_ms: u64) {
        let Unfinished { path, thread_id, started_ms } = &self.0;
        let (Some(dir), Some(file)) = (path.parent(), path.file_name().and_then(|name| name.to_str())) else {
            return;
        };
        let line = crate::call_library::IndexLine {
            file: file.to_string(),
            thread_id: thread_id.clone(),
            started_ms: *started_ms,
            ended_ms: chrono::Utc::now().timestamp_millis(),
            duration_ms,
        };
        if let Err(e) = crate::call_library::note(dir, &line) {
            crate::logger::log_error("call_recording::note", &e.to_string());
        }
    }
}

impl Drop for CallNote {
    fn drop(&mut self) {
        if let Ok(mut all) = UNFINISHED.lock() {
            all.retain(|one| one.path != self.0.path);
        }
    }
}

/// One recording in progress: owns the writer thread and the file it streams to.
pub struct CallRecorder {
    path: PathBuf,
    tap: RecordingTap,
    writer: JoinHandle<RecordingSummary>,
}

impl CallRecorder {
    /// Create `<dir>/<file_name>` (owner-only) and start the writer thread.
    ///
    /// # Errors
    /// Returns an error when the folder or the file cannot be created.
    pub fn start(dir: &Path, file_name: &str) -> Result<Self> {
        Self::start_for(dir, file_name, None)
    }

    /// The same for a call in the conversation `thread_id`, which the index then tells.
    fn start_for(dir: &Path, file_name: &str, thread_id: Option<&str>) -> Result<Self> {
        std::fs::create_dir_all(dir).context("Không tạo được thư mục ghi âm cuộc gọi")?;
        restrict_to_owner(dir, 0o700);
        let path = dir.join(file_name);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(&path).context("Không tạo được tệp ghi âm cuộc gọi")?;
        let (tx, rx) = sync_channel(TAP_QUEUE_FRAMES);
        let writer_path = path.clone();
        let note = thread_id.map(|id| CallNote::begin(&path, id));
        let writer = std::thread::Builder::new()
            .name("call-recording".into())
            .spawn(move || {
                let summary = run_writer(rx, file, writer_path);
                if let Some(note) = note.filter(|_| summary.path.is_some()) {
                    note.keep(summary.duration_ms);
                }
                summary
            })
            .context("Không khởi động được luồng ghi âm cuộc gọi")?;
        Ok(Self { path, tap: RecordingTap { tx }, writer })
    }

    /// A handle for feeding audio into this recording.
    pub fn tap(&self) -> RecordingTap {
        self.tap.clone()
    }

    /// The file this recording streams to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop and wait for the file to be finalized. Every other tap clone must be dropped first.
    pub fn finish(self) -> RecordingSummary {
        let Self { path: _, tap, writer } = self;
        drop(tap);
        writer.join().unwrap_or(RecordingSummary { path: None, duration_ms: 0 })
    }
}

fn restrict_to_owner(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

/// Mixes and encodes until every tap is dropped. The file starts at the first peer audio, so what
/// the microphone picks up while a call is still ringing is never stored.
fn run_writer(rx: Receiver<TapFrame>, mut file: std::fs::File, path: PathBuf) -> RecordingSummary {
    let mut mixer = CallMixer::new();
    let mut encoder = rusty_mp3::Mp3Encoder::new(rusty_mp3::Mp3EncoderConfig {
        bitrate_kbps: MP3_BITRATE_KBPS,
        vbr_quality: None,
    });
    let mut frames: u64 = 0;
    let mut healthy = true;
    let mut answered = false;
    while let Ok(msg) = rx.recv() {
        match msg {
            TapFrame::Peer(slot, pcm) => {
                answered = true;
                mixer.push_peer(slot, &pcm);
            }
            TapFrame::Mic(..) if !answered => {}
            TapFrame::Mic(slot, mic) => {
                let Some(stereo) = mixer.mix_mic_frame(slot, &mic) else {
                    continue;
                };
                frames += 1;
                if healthy {
                    healthy = encoder.push_pcm_f32(&stereo, 2, SAMPLE_RATE).is_ok()
                        && drain_packets(&mut encoder, &mut file);
                    if !healthy {
                        crate::logger::log_error("call_recording::write", "recording stopped: write failed");
                    }
                }
            }
        }
    }
    let duration_ms = frames * FRAME_SAMPLES as u64 * 1000 / u64::from(SAMPLE_RATE);
    if healthy && frames > 0 {
        encoder.finish();
        healthy = drain_packets(&mut encoder, &mut file) && rewrite_info_frame(&encoder, &mut file);
    }
    let _ = file.flush();
    drop(file);
    let keep = healthy && frames >= MIN_KEEP_FRAMES && mixer.peer_samples_mixed() > 0;
    if !keep {
        let _ = std::fs::remove_file(&path);
    }
    RecordingSummary { path: keep.then_some(path), duration_ms }
}

fn drain_packets(encoder: &mut rusty_mp3::Mp3Encoder, file: &mut std::fs::File) -> bool {
    loop {
        match encoder.next_packet() {
            Ok(pkt) => {
                if file.write_all(&pkt).is_err() {
                    return false;
                }
            }
            Err(rusty_mp3::Error::Again | rusty_mp3::Error::Eof) => return true,
            Err(_) => return false,
        }
    }
}

/// Replace the placeholder first frame with the completed Info tag so players show the length.
fn rewrite_info_frame(encoder: &rusty_mp3::Mp3Encoder, file: &mut std::fs::File) -> bool {
    let Some(tag) = encoder.lame_tag_frame() else {
        return true;
    };
    file.seek(SeekFrom::Start(0)).is_ok()
        && file.write_all(tag).is_ok()
        && file.seek(SeekFrom::End(0)).is_ok()
}

/// The recording of the call in progress. Dropping it ends the recording; the writer thread
/// finalizes the file on its own so call teardown never waits on disk.
pub struct ActiveCallRecording {
    session: u64,
    path: PathBuf,
    _recorder: CallRecorder,
}

impl ActiveCallRecording {
    /// Start recording a call of account `uin` in the conversation `thread_id` when automatic
    /// recording is on.
    pub fn begin_for_account(uin: &str, label: &str, thread_id: &str) -> Option<Self> {
        if !auto_record_enabled() {
            return None;
        }
        let dir = recordings_dir_for(uin)?;
        let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
        match Self::begin_call_in(&dir, &recording_file_name(&stamp, label), thread_id) {
            Ok(rec) => Some(rec),
            Err(e) => {
                crate::logger::log_error("call_recording::begin", &format!("{e:#}"));
                None
            }
        }
    }

    /// Start a recording into `dir` and route the media taps to it.
    ///
    /// # Errors
    /// Returns an error when the file cannot be created.
    pub fn begin_in(dir: &Path, file_name: &str) -> Result<Self> {
        Self::follow(CallRecorder::start(dir, file_name)?)
    }

    /// The same for a call in the conversation `thread_id`.
    ///
    /// # Errors
    /// Returns an error when the file cannot be created.
    pub fn begin_call_in(dir: &Path, file_name: &str, thread_id: &str) -> Result<Self> {
        Self::follow(CallRecorder::start_for(dir, file_name, Some(thread_id))?)
    }

    fn follow(recorder: CallRecorder) -> Result<Self> {
        let session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = ACTIVE_TAP.lock() {
            *guard = Some((session, recorder.tap()));
            TAP_ACTIVE.store(true, Ordering::Relaxed);
        }
        Ok(Self { session, path: recorder.path().to_path_buf(), _recorder: recorder })
    }

    /// The file this call is being recorded to.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for ActiveCallRecording {
    fn drop(&mut self) {
        if let Ok(mut guard) = ACTIVE_TAP.lock() {
            if guard.as_ref().is_some_and(|(id, _)| *id == self.session) {
                *guard = None;
                TAP_ACTIVE.store(false, Ordering::Relaxed);
            }
        }
    }
}
