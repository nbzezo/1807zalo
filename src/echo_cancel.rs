//! Acoustic echo cancellation for calls (WebRTC AEC3 through the pure-Rust `sonora` crate).
//!
//! The speaker callback stores exactly what it plays in an [`EchoReference`]; the media loop
//! passes each microphone frame through an [`EchoCanceller`], which learns the path from speaker
//! to microphone and removes it before the frame is metered, recorded or sent. AEC3 estimates
//! the device delay itself, so no per-platform latency figure is needed.

use sonora::{AudioProcessing, Config, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::media::{CaptureResampler, SAMPLE_RATE};

/// Samples per AEC block (10 ms).
pub const BLOCK_SAMPLES: usize = SAMPLE_RATE as usize / 100;
/// Playback history kept while no microphone frame arrives; older samples are dropped.
pub const REFERENCE_MAX_SAMPLES: usize = BLOCK_SAMPLES * 30;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Turn echo cancellation on or off; takes effect on the next microphone frame.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Whether echo cancellation is on.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Audio that really left the speaker, back at mono [`SAMPLE_RATE`].
pub struct EchoReference {
    resampler: CaptureResampler,
    scratch: Vec<f32>,
    samples: VecDeque<f32>,
}

impl EchoReference {
    /// Reference for a speaker stream of `out_rate` Hz and `out_channels` channels.
    pub fn new(out_rate: u32, out_channels: usize) -> Self {
        Self {
            resampler: CaptureResampler::new(out_rate, SAMPLE_RATE, out_channels),
            scratch: Vec::new(),
            samples: VecDeque::with_capacity(REFERENCE_MAX_SAMPLES * 2),
        }
    }

    /// Append one interleaved buffer handed to the speaker, silence included.
    pub fn push_played(&mut self, interleaved: &[f32]) {
        self.scratch.clear();
        self.resampler.process(interleaved, &mut self.scratch);
        self.samples.extend(self.scratch.iter().copied());
        let excess = self.samples.len().saturating_sub(REFERENCE_MAX_SAMPLES);
        self.samples.drain(..excess);
    }

    /// Take every complete 10 ms block played since the last call.
    pub fn take_blocks(&mut self) -> Vec<f32> {
        let whole = self.samples.len() / BLOCK_SAMPLES * BLOCK_SAMPLES;
        self.samples.drain(..whole).collect()
    }

    /// Forget everything played so far.
    pub fn clear(&mut self) {
        self.samples.clear();
    }
}

/// Removes the speaker's echo from microphone frames.
pub struct EchoCanceller {
    apm: AudioProcessing,
    out: [f32; BLOCK_SAMPLES],
}

impl Default for EchoCanceller {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoCanceller {
    /// Create a canceller for mono [`SAMPLE_RATE`] audio. It adapts within the first seconds.
    pub fn new() -> Self {
        let stream = StreamConfig::new(SAMPLE_RATE, 1);
        let apm = AudioProcessing::builder()
            .config(Config {
                echo_canceller: Some(sonora::config::EchoCanceller::default()),
                ..Config::default()
            })
            .capture_config(stream)
            .render_config(stream)
            .build();
        Self { apm, out: [0.0; BLOCK_SAMPLES] }
    }

    /// Clean `mic` in place, given the audio `played` since the previous call. Both are processed
    /// in 10 ms blocks; a trailing partial block and a block the engine rejects stay unchanged.
    pub fn process(&mut self, played: &[f32], mic: &mut [f32]) {
        for block in played.as_chunks::<BLOCK_SAMPLES>().0 {
            let _ = self.apm.process_render_f32(&[block.as_slice()], &mut [&mut self.out]);
        }
        for block in mic.as_chunks_mut::<BLOCK_SAMPLES>().0 {
            if self.apm.process_capture_f32(&[block.as_slice()], &mut [&mut self.out]).is_ok() {
                *block = self.out;
            }
        }
    }
}
