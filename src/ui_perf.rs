//! Log of slow UI frames (`ui_slow.log`), so a reported hitch can be traced to its stage.
//!
//! Only stage names and durations are written, never message content or account data.

use std::io::Write;
use std::time::{Duration, Instant};

/// A frame longer than this is visible as a hitch (three frames at 60 Hz).
pub const SLOW_FRAME: Duration = Duration::from_millis(50);
/// At most one line per interval, so a slow machine does not add disk writes to every frame.
pub const REPORT_INTERVAL: Duration = Duration::from_secs(1);
const MAX_LOG_BYTES: u64 = 512 * 1024;

/// Collects the stages of one frame and decides when to report it.
#[derive(Debug, Default)]
pub struct FrameLog {
    stages: Vec<(&'static str, Duration)>,
    last_report: Option<Instant>,
    skipped: u32,
}

impl FrameLog {
    /// Record how long a named part of the current frame took.
    pub fn stage(&mut self, name: &'static str, elapsed: Duration) {
        self.stages.push((name, elapsed));
    }

    /// Close the frame. Returns the line to log when the frame was slow.
    pub fn finish(&mut self, now: Instant, total: Duration) -> Option<String> {
        let stages = std::mem::take(&mut self.stages);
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
        for (name, elapsed) in stages {
            line.push_str(&format!(", {name} {} ms", elapsed.as_millis()));
        }
        let skipped = std::mem::take(&mut self.skipped);
        if skipped > 0 {
            line.push_str(&format!(" (+{skipped} more slow frames)"));
        }
        Some(line)
    }

    /// Time one frame from `started` and append a line to `ui_slow.log` when it was slow.
    pub fn finish_frame(&mut self, started: Instant) {
        let now = Instant::now();
        if let Some(line) = self.finish(now, now.saturating_duration_since(started)) {
            append(&line);
        }
    }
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
