//! Frame timing for `ui_slow.log`, so a reported hitch can be traced to its stage.
//!
//! Three kinds of line are written, all made only of the stage and counter names in this
//! file and numbers, never message content, names or conversation ids:
//! - a detail line for one frame of at least [`SLOW_FRAME`] (at most one per
//!   [`REPORT_INTERVAL`]);
//! - a summary line every [`SUMMARY_INTERVAL`], only when some frame missed a 60 Hz refresh
//!   ([`JANK_FRAME`]): frame counts, p95 and max per stage, and the largest counters;
//! - one startup line with the GL renderer, vsync, scale, window size and build commit.
//!
//! Stages nest: `merge` runs inside `events`, and `filter`, `rows` and `chat_list` inside
//! `workspace` ([`SUB_STAGES`]). A child's time is already part of its parent's, so lines
//! name a child as `parent/child` and nothing adds them up.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A frame longer than this is visible as a hitch (three frames at 60 Hz).
pub const SLOW_FRAME: Duration = Duration::from_millis(50);
/// At most one detail line per interval, so a slow machine does not add disk writes to every frame.
pub const REPORT_INTERVAL: Duration = Duration::from_secs(1);
/// A frame whose CPU time is over this misses a 60 Hz refresh.
pub const JANK_FRAME: Duration = Duration::from_micros(16_667);
/// Span of one summary line.
pub const SUMMARY_INTERVAL: Duration = Duration::from_secs(10);
/// A gap between frames longer than this means the app sat idle, so it is not counted as
/// waiting for the display.
pub const IDLE_GAP: Duration = Duration::from_millis(250);
/// Samples kept per stage and summary window; later frames of a long window are not sampled.
pub const MAX_SAMPLES: usize = 4096;
const MAX_LOG_BYTES: u64 = 512 * 1024;

/// Stages timed inside another stage, as `(child, parent)`.
pub const SUB_STAGES: [(&str, &str); 4] = [
    ("merge", "events"),
    ("filter", "workspace"),
    ("rows", "workspace"),
    ("chat_list", "workspace"),
];

/// Order of names in a line: whole-frame figures, then each stage followed by its children.
/// `cpu` is eframe's CPU time of the previous frame (`swap_buffers` excluded), `update` the
/// app's own time, `after_update` what eframe did after `update` (tessellation, painting
/// calls; not GPU time) and `wait` the rest of the gap to the next frame while scrolling or
/// animating.
const ORDER: [&str; 10] = [
    "cpu",
    "update",
    "after_update",
    "wait",
    "events",
    "merge",
    "workspace",
    "filter",
    "rows",
    "chat_list",
];

/// Per-frame counters, kept as the largest value seen in the frame:
/// `messages` in RAM for the open conversation, `filtered` search/starred results, `rows`
/// drawn, `passes` run by egui (more than 1 after `request_discard`), `events` handled,
/// `event_age_us` of the oldest event when its pass began, `draw_latency_us` from
/// receiving a message update to the next drawn chat list, `events_deferred` (1 when the
/// frame's event budget ran out with events still queued) and `events_coalesced` (live batches
/// folded into the batch before them).
pub const COUNTERS: [&str; 9] = [
    "messages",
    "filtered",
    "rows",
    "passes",
    "events",
    "event_age_us",
    "draw_latency_us",
    "events_deferred",
    "events_coalesced",
];

/// The parent stage that already contains `name`, if `name` is a sub-stage.
pub fn parent_stage(name: &str) -> Option<&'static str> {
    SUB_STAGES
        .iter()
        .find(|(child, _)| *child == name)
        .map(|(_, parent)| *parent)
}

fn label(name: &str) -> String {
    match parent_stage(name) {
        Some(parent) => format!("{parent}/{name}"),
        None => name.to_string(),
    }
}

fn rank(name: &str) -> usize {
    ORDER.iter().position(|n| *n == name).unwrap_or(ORDER.len())
}

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// The `pct` percentile (0–100) of `values` by nearest rank; 0 when empty.
pub fn percentile(values: &[f32], pct: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let rank = ((pct.clamp(0.0, 100.0) / 100.0) * sorted.len() as f32).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// What eframe reports about the frame around one `update` call.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameInput {
    /// `frame.info().cpu_usage`: seconds of CPU time of the previous frame.
    pub cpu_usage: Option<f32>,
    /// `input.unstable_dt`: seconds since the previous frame started.
    pub unstable_dt: f32,
    /// Scrolling, dragging or animating, so frames follow each other and a gap is a wait.
    pub active: bool,
}

#[derive(Debug)]
struct Summary {
    started: Instant,
    frames: u32,
    slow: u32,
    samples: Vec<(&'static str, Vec<f32>)>,
    counters: Vec<(&'static str, u64)>,
}

impl Summary {
    fn new(started: Instant) -> Self {
        Self {
            started,
            frames: 0,
            slow: 0,
            samples: Vec::new(),
            counters: Vec::new(),
        }
    }

    fn sample(&mut self, name: &'static str, elapsed: Duration) {
        let index = match self.samples.iter().position(|(n, _)| *n == name) {
            Some(index) => index,
            None => {
                self.samples.push((name, Vec::new()));
                self.samples.len() - 1
            }
        };
        let values = &mut self.samples[index].1;
        if values.len() < MAX_SAMPLES {
            values.push(ms(elapsed));
        }
    }

    fn line(&mut self, now: Instant) -> String {
        let secs = now.saturating_duration_since(self.started).as_secs();
        let mut line = format!(
            "frame summary {secs} s: {} frames, {} over 16.7 ms",
            self.frames, self.slow
        );
        self.samples.sort_by_key(|(name, _)| rank(name));
        for (name, values) in &self.samples {
            let max = values.iter().copied().fold(0.0_f32, f32::max);
            line.push_str(&format!(
                ", {} p95 {:.1} max {:.1} ms",
                label(name),
                percentile(values, 95.0),
                max
            ));
        }
        push_counters(&mut line, "; max ", &self.counters);
        line
    }
}

fn bump_max(counters: &mut Vec<(&'static str, u64)>, name: &'static str, value: u64) {
    match counters.iter_mut().find(|(n, _)| *n == name) {
        Some((_, current)) => *current = (*current).max(value),
        None => counters.push((name, value)),
    }
}

fn push_counters(line: &mut String, lead: &str, counters: &[(&'static str, u64)]) {
    for (i, (name, value)) in counters.iter().enumerate() {
        line.push_str(if i == 0 { lead } else { ", " });
        line.push_str(&format!("{name} {value}"));
    }
}

/// Collects the stages and counters of each frame, writes the detail and summary lines.
#[derive(Debug, Default)]
pub struct FrameLog {
    stages: Vec<(&'static str, Duration)>,
    counters: Vec<(&'static str, u64)>,
    earlier_passes: Duration,
    passes: u32,
    prev_update: Option<Duration>,
    received: Option<Instant>,
    last_report: Option<Instant>,
    skipped: u32,
    summary: Option<Summary>,
    startup_logged: bool,
}

impl FrameLog {
    /// Record how long a named part of the current frame took. Repeated names add up, so a
    /// stage that runs in several passes or for several events counts once per frame.
    pub fn stage(&mut self, name: &'static str, elapsed: Duration) {
        match self.stages.iter_mut().find(|(n, _)| *n == name) {
            Some((_, total)) => *total += elapsed,
            None => self.stages.push((name, elapsed)),
        }
    }

    /// Record a counter of the current frame; the largest value of the frame is kept.
    pub fn counter(&mut self, name: &'static str, value: u64) {
        bump_max(&mut self.counters, name, value);
    }

    /// A message update was received at `at`; the next [`Self::mark_drawn`] measures latency.
    pub fn mark_received(&mut self, at: Instant) {
        self.received.get_or_insert(at);
    }

    /// The chat list was drawn at `now`; records `draw_latency_us` for a pending update.
    pub fn mark_drawn(&mut self, now: Instant) {
        if let Some(at) = self.received.take() {
            self.counter("draw_latency_us", micros(now.saturating_duration_since(at)));
        }
    }

    /// Close the frame. Returns the detail line when the frame took at least [`SLOW_FRAME`].
    pub fn finish(&mut self, now: Instant, total: Duration) -> Option<String> {
        let mut stages = std::mem::take(&mut self.stages);
        let counters = std::mem::take(&mut self.counters);
        if total < SLOW_FRAME {
            return None;
        }
        if self
            .last_report
            .is_some_and(|last| now.saturating_duration_since(last) < REPORT_INTERVAL)
        {
            self.skipped += 1;
            return None;
        }
        self.last_report = Some(now);
        let mut line = format!("slow frame: {} ms", total.as_millis());
        stages.sort_by_key(|(name, _)| rank(name));
        for (name, elapsed) in stages {
            line.push_str(&format!(", {} {} ms", label(name), elapsed.as_millis()));
        }
        push_counters(&mut line, "; ", &counters);
        let skipped = std::mem::take(&mut self.skipped);
        if skipped > 0 {
            line.push_str(&format!(" (+{skipped} more slow frames)"));
        }
        Some(line)
    }

    /// End one egui pass that took `pass_time`. While egui will run the frame again
    /// (`discarding`), stages and time carry over; the last pass closes the frame and
    /// returns the lines to log.
    pub fn end_pass(
        &mut self,
        now: Instant,
        pass_time: Duration,
        discarding: bool,
        input: FrameInput,
    ) -> Vec<String> {
        self.passes += 1;
        if discarding {
            self.earlier_passes += pass_time;
            return Vec::new();
        }
        let update = std::mem::take(&mut self.earlier_passes) + pass_time;
        let passes = std::mem::take(&mut self.passes);
        self.counter("passes", u64::from(passes));
        self.record(now, update, input);
        let mut lines = Vec::new();
        lines.extend(self.finish(now, update));
        lines.extend(self.take_summary(now));
        lines
    }

    fn record(&mut self, now: Instant, update: Duration, input: FrameInput) {
        let summary = self.summary.get_or_insert_with(|| Summary::new(now));
        summary.frames += 1;
        let cpu = input
            .cpu_usage
            .and_then(|secs| Duration::try_from_secs_f32(secs).ok());
        if cpu.unwrap_or(update) > JANK_FRAME {
            summary.slow += 1;
        }
        summary.sample("update", update);
        if let Some(cpu) = cpu {
            summary.sample("cpu", cpu);
            if let Some(prev) = self.prev_update {
                summary.sample("after_update", cpu.saturating_sub(prev));
            }
            let gap = Duration::try_from_secs_f32(input.unstable_dt).ok();
            if let Some(gap) = gap.filter(|gap| input.active && *gap <= IDLE_GAP) {
                summary.sample("wait", gap.saturating_sub(cpu));
            }
        }
        for (name, elapsed) in &self.stages {
            summary.sample(name, *elapsed);
        }
        for (name, value) in &self.counters {
            bump_max(&mut summary.counters, name, *value);
        }
        self.prev_update = Some(update);
    }

    fn take_summary(&mut self, now: Instant) -> Option<String> {
        let due = self
            .summary
            .as_ref()
            .is_some_and(|s| now.saturating_duration_since(s.started) >= SUMMARY_INTERVAL);
        if !due {
            return None;
        }
        let mut summary = self.summary.take()?;
        (summary.slow > 0).then(|| summary.line(now))
    }

    /// Time one pass from `started` and append any line it closes to `ui_slow.log`.
    pub fn finish_frame(&mut self, started: Instant, discarding: bool, input: FrameInput) {
        let now = Instant::now();
        let pass_time = now.saturating_duration_since(started);
        for line in self.end_pass(now, pass_time, discarding, input) {
            append(&line);
        }
    }

    /// Whether the startup line was written in this run.
    pub fn startup_logged(&self) -> bool {
        self.startup_logged
    }

    /// Append the startup line once per run.
    pub fn log_startup(&mut self, info: &StartupInfo<'_>) {
        if !self.startup_logged {
            self.startup_logged = true;
            append(&startup_line(info));
        }
    }
}

/// Short commit of the build (`CTDOZLITE_COMMIT`, set by `build.rs`), or `unknown`.
pub const BUILD_COMMIT: &str = match option_env!("CTDOZLITE_COMMIT") {
    Some(commit) => commit,
    None => "unknown",
};

/// Machine facts that change how fast frames are, logged once at startup.
#[derive(Debug, Clone, Copy)]
pub struct StartupInfo<'a> {
    /// `GL_RENDERER`: GPU and driver name.
    pub renderer: &'a str,
    /// `GL_VERSION`.
    pub gl_version: &'a str,
    pub vsync: bool,
    pub pixels_per_point: f32,
    /// Window size in points.
    pub window: [f32; 2],
    pub commit: &'a str,
}

/// Keep printable ASCII other than quotes, at most 96 characters.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| (c.is_ascii_graphic() && *c != '"') || *c == ' ')
        .take(96)
        .collect()
}

/// The startup line for `info`.
pub fn startup_line(info: &StartupInfo<'_>) -> String {
    format!(
        "startup: renderer \"{}\", gl \"{}\", vsync {}, pixels_per_point {:.2}, window {:.0}x{:.0} points, commit {}",
        plain(info.renderer),
        plain(info.gl_version),
        u8::from(info.vsync),
        info.pixels_per_point,
        info.window[0],
        info.window[1],
        plain(info.commit)
    )
}

/// `GL_RENDERER` and `GL_VERSION` of the current context.
///
/// The `unsafe` block holds only two `glGetString` queries on the context eframe made
/// current for the frame or the app's creation.
pub fn gl_strings(gl: &eframe::glow::Context) -> (String, String) {
    use eframe::glow::HasContext;
    unsafe {
        (
            gl.get_parameter_string(eframe::glow::RENDERER),
            gl.get_parameter_string(eframe::glow::VERSION),
        )
    }
}

static EVENT_EPOCH: OnceLock<Instant> = OnceLock::new();
/// Send time of the oldest event not yet drained, in µs since [`EVENT_EPOCH`] plus one; 0 = none.
static OLDEST_SENT: AtomicU64 = AtomicU64::new(0);

fn event_epoch() -> Instant {
    *EVENT_EPOCH.get_or_init(Instant::now)
}

/// Stamp an event sent to the UI thread. Only the first send since the last drain is kept,
/// which is the oldest event waiting.
pub fn mark_event_sent() {
    let stamp = micros(Instant::now().saturating_duration_since(event_epoch())).saturating_add(1);
    let _ = OLDEST_SENT.compare_exchange(0, stamp, Ordering::Relaxed, Ordering::Relaxed);
}

/// Put back the send time of the oldest event still queued after a drain that stopped early, so
/// the next pass reports its full age. An event sent meanwhile keeps the stamp only if older.
pub fn keep_oldest_event(sent: Instant) {
    let stamp = micros(sent.saturating_duration_since(event_epoch())).saturating_add(1);
    let mut current = OLDEST_SENT.load(Ordering::Relaxed);
    while current == 0 || stamp < current {
        match OLDEST_SENT.compare_exchange_weak(current, stamp, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(seen) => current = seen,
        }
    }
}

/// Age at `now` of the oldest event sent since the last call, and clear the stamp. Call it
/// right before draining the queue. An event sent while the queue drains may stamp the next
/// pass, so the age is an upper bound.
pub fn take_oldest_event_age(now: Instant) -> Option<Duration> {
    let stamp = OLDEST_SENT.swap(0, Ordering::Relaxed);
    let sent_us = stamp.checked_sub(1)?;
    let sent = event_epoch() + Duration::from_micros(sent_us);
    Some(now.saturating_duration_since(sent))
}

/// Start of a timed stage or frame.
pub fn start() -> Instant {
    Instant::now()
}

fn append(line: &str) {
    let path = std::path::Path::new("ui_slow.log");
    if path.metadata().is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let _ = std::fs::remove_file(path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "[{}] {line}", crate::login::unix_now());
    }
}
