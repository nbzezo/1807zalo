//! The call recordings kept on this machine, and which line of a conversation each belongs to.
//!
//! The recorder notes every kept file in an index beside it, with the conversation and the time of
//! the call. Files from before that index only carry a start time and a name, so they are matched
//! by both and by their length, and left out when more than one of them fits.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::TimeZone;
use serde::{Deserialize, Serialize};

use crate::call_card::{CallCardView, CallOutcome};
use crate::call_recording::sanitize_label;

/// Name of the index in the folder of the recordings: one JSON object per line.
pub const INDEX_FILE: &str = ".recordings.jsonl";
/// The files are written at a constant 64 kbit/s, which is this many bytes a millisecond.
const BYTES_PER_MS: u64 = 8;
const STAMP: &str = "%Y-%m-%d_%H-%M-%S";
const STAMP_LEN: usize = 19;
/// Times of messages are cut to full seconds.
const SECOND_MS: i64 = 1000;
/// How much later than its recording a call may be written down, when the server does it.
const LATE_MS: i64 = 60 * SECOND_MS;
/// The same for a line that does not tell how long the call was.
const SOON_MS: i64 = 15 * SECOND_MS;
/// An outgoing call rings at most this long before the other side is heard, which older files do
/// not tell.
const RINGS_MS: i64 = 90 * SECOND_MS;
/// How far the length of an older file may be from the length of the call.
const LENGTH_MS: i64 = 10 * SECOND_MS;

/// One line of the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexLine {
    pub file: String,
    pub thread_id: String,
    pub started_ms: i64,
    pub ended_ms: i64,
    pub duration_ms: u64,
}

/// Whose recording a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    Thread(String),
    /// Only the name in the file name is known.
    Label(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub path: PathBuf,
    pub duration_ms: u64,
    /// The file is still there.
    pub exists: bool,
    owner: Owner,
    started_ms: i64,
    ended_ms: i64,
}

/// A line about a call, as far as its recording is concerned.
#[derive(Debug, Clone, Copy)]
pub struct CallLine<'a> {
    pub thread_id: &'a str,
    pub thread_name: &'a str,
    /// When the call was written down, which is when it ended.
    pub ts_ms: i64,
    pub card: &'a CallCardView,
}

impl CallLine<'_> {
    /// Length of the call in milliseconds, where the line tells it.
    fn length(&self) -> Option<i64> {
        self.card.secs.and_then(|secs| i64::try_from(secs).ok()).map(|secs| secs.saturating_mul(SECOND_MS))
    }
}

/// Note a finished recording in the index of `dir`.
///
/// # Errors
/// Returns an error when the index cannot be written.
pub fn note(dir: &Path, line: &IndexLine) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // The newline in front keeps this line whole after one that was cut off.
    let text = format!("\n{}\n", serde_json::to_string(line)?);
    options.open(dir.join(INDEX_FILE))?.write_all(text.as_bytes())
}

/// Every recording in `dir`, but for those still being written.
#[must_use]
pub fn read(dir: &Path, unfinished: &[PathBuf]) -> Vec<Recording> {
    let mut files: HashMap<String, u64> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !unfinished.contains(&entry.path()))
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.metadata().ok()?)))
        .filter(|(name, about)| about.is_file() && about.len() > 0 && name.ends_with(".mp3"))
        .map(|(name, about)| (name, about.len()))
        .collect();
    let index = std::fs::read(dir.join(INDEX_FILE)).unwrap_or_default();
    let index = String::from_utf8_lossy(&index);
    let noted = index.lines().filter_map(|line| serde_json::from_str::<IndexLine>(line).ok());
    let mut found: Vec<Recording> = noted
        .filter(|line| Path::new(&line.file).file_name().is_some_and(|name| name == line.file.as_str()))
        .map(|line| Recording {
            exists: files.remove(&line.file).is_some(),
            path: dir.join(&line.file),
            duration_ms: line.duration_ms,
            owner: Owner::Thread(line.thread_id),
            started_ms: line.started_ms,
            ended_ms: line.ended_ms,
        })
        .collect();
    found.extend(files.into_iter().filter_map(|(name, size)| older(dir, &name, size)));
    found.sort_by(|a, b| (a.started_ms, &a.path).cmp(&(b.started_ms, &b.path)));
    found
}

/// A recording that is not in the index, from its name and size.
fn older(dir: &Path, name: &str, size: u64) -> Option<Recording> {
    let stamp = chrono::NaiveDateTime::parse_from_str(name.get(..STAMP_LEN)?, STAMP).ok()?;
    let label = name.get(STAMP_LEN..)?.strip_prefix('_')?.strip_suffix(".mp3")?;
    let started_ms = chrono::Local.from_local_datetime(&stamp).earliest()?.timestamp_millis();
    let duration_ms = size / BYTES_PER_MS;
    Some(Recording {
        path: dir.join(name),
        duration_ms,
        exists: true,
        owner: Owner::Label(label.to_owned()),
        started_ms,
        ended_ms: started_ms.saturating_add(i64::try_from(duration_ms).ok()?),
    })
}

/// The recording of the call `line` is about, among those of its account.
#[must_use]
pub fn find<'a>(recordings: &'a [Recording], line: &CallLine<'_>) -> Option<&'a Recording> {
    if line.card.outcome == CallOutcome::Missed {
        return None;
    }
    let noted = recordings.iter().filter(|recording| recording.is_noted_for(line));
    if let Some(found) = noted.min_by_key(|recording| recording.ended_ms.abs_diff(line.ts_ms)) {
        return Some(found);
    }
    let mut older = recordings.iter().filter(|recording| recording.seems_of(line));
    older.next().filter(|_| older.next().is_none())
}

impl Recording {
    fn is_noted_for(&self, line: &CallLine<'_>) -> bool {
        // A line that tells no length has to come soon, or it may be about a later call.
        let follows = match line.length() {
            Some(length) => {
                line.ts_ms <= self.ended_ms + LATE_MS && line.ts_ms - length <= self.ended_ms + 2 * SECOND_MS
            }
            None => line.ts_ms <= self.ended_ms + SOON_MS,
        };
        matches!(&self.owner, Owner::Thread(id) if id == line.thread_id)
            && line.ts_ms >= self.started_ms - SECOND_MS
            && follows
    }

    fn seems_of(&self, line: &CallLine<'_>) -> bool {
        let Owner::Label(label) = &self.owner else { return false };
        let Some(length) = line.length().filter(|_| line.card.outcome == CallOutcome::Ended) else { return false };
        let own = self.ended_ms - self.started_ms;
        (own - length).abs() <= LENGTH_MS
            && (self.ended_ms - LENGTH_MS..=self.ended_ms + RINGS_MS).contains(&line.ts_ms)
            && (*label == sanitize_label(line.thread_name) || *label == sanitize_label(line.thread_id))
    }
}

/// A time in a recording as "m:ss", or "h:mm:ss" from an hour on.
#[must_use]
pub fn clock(ms: u64) -> String {
    let secs = ms / 1000;
    let (hours, minutes, secs) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes}:{secs:02}")
    }
}
