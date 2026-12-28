//! The tone a caller hears until the call is answered: 425 Hz, one second on and four off, as
//! phones in Vietnam play it.

use std::sync::mpsc;
use std::thread;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const PITCH: f32 = 425.0;
const LOUDNESS: f32 = 0.14;
/// Seconds the tone sounds, and seconds until it starts again.
const SOUNDS: f32 = 1.0;
const CYCLE: f32 = 5.0;
/// Seconds the tone takes to rise and to fall, so that it does not click.
const FADE: f32 = 0.02;

/// The tone `frame` samples after it started, on a device that plays `rate` samples a second.
pub fn sample(frame: u64, rate: u32) -> f32 {
    let rate = rate.max(1);
    let cycle = (CYCLE * rate as f32) as u64;
    let at = (frame % cycle.max(1)) as f32 / rate as f32;
    if at >= SOUNDS {
        return 0.0;
    }
    let edge = (at.min(SOUNDS - at) / FADE).min(1.0);
    (std::f32::consts::TAU * PITCH * at).sin() * LOUDNESS * edge
}

/// The tone sounds as long as this lives.
pub struct Ringback {
    _playing: mpsc::Sender<()>,
}

impl Ringback {
    /// Opening the device takes a moment, and its stream has to stay on one thread.
    pub fn start() -> Self {
        let (playing, ended) = mpsc::channel();
        thread::spawn(move || match open() {
            Ok(stream) => {
                let _ = ended.recv();
                drop(stream);
            }
            Err(e) => crate::logger::log_error("ringback", &format!("cannot play the ringback tone: {e:#}")),
        });
        Self { _playing: playing }
    }
}

fn open() -> anyhow::Result<cpal::Stream> {
    let host = crate::media::audio_host();
    let device = host.default_output_device().ok_or_else(|| anyhow::anyhow!("no output device"))?;
    let config = device.default_output_config()?;
    let (rate, channels) = (config.sample_rate().0, usize::from(config.channels()).max(1));
    let mut frame = 0;
    let fill = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
        for speakers in data.chunks_mut(channels) {
            speakers.fill(sample(frame, rate));
            frame += 1;
        }
    };
    let failed = |e| crate::logger::log_error("ringback", &format!("the ringback tone stopped: {e}"));
    let stream = device.build_output_stream(&config.into(), fill, failed, None)?;
    stream.play()?;
    Ok(stream)
}
