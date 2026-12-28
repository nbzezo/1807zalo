//! The camera of this device during a call: opens it, encodes its picture for the other end, and
//! hands out the preview.
//!
//! The camera itself is read by a helper process (`ctdozlite-native-video-capture`), so a driver
//! that hangs or crashes takes neither the call nor the window with it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ctdozlite_native_video_capture::{CameraDevice, CameraProcess, RawFrame, CAPTURE_FPS};
use ctdozlite_native_video_codec::VideoEncoder;

/// Largest picture sent; a smaller camera picture is not blown up.
const LARGEST: (u32, u32) = (640, 480);
const BITRATE_BPS: u32 = 750_000;
/// A whole picture at least this often, for somebody who joins or lost packets.
const WHOLE_PICTURE_EVERY: u32 = CAPTURE_FPS;
/// Shortest pause between two whole pictures that the other end asked for.
const ASKED_PAUSE: Duration = Duration::from_millis(300);
/// How long an open camera may give nothing. The system may ask the user for permission first.
const FIRST_FRAME: Duration = Duration::from_secs(if cfg!(target_os = "macos") { 120 } else { 15 });
const NEXT_FRAME: Duration = Duration::from_secs(5);
/// A camera that ran this long works, whatever stops it then.
const WORKED: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);

/// What the call wants of the camera.
pub struct Wishes {
    /// The call ended.
    pub stop: Arc<AtomicBool>,
    /// The camera is switched on.
    pub on: Arc<AtomicBool>,
    /// The other end needs a whole picture.
    pub whole_picture: Arc<AtomicBool>,
}

/// An open camera.
pub trait Frames {
    /// The newest picture, waiting at most `wait` for one.
    fn next(&mut self, wait: Duration) -> Result<Option<RawFrame>>;
}

/// The cameras of this device.
pub trait Cameras {
    /// Their names; looked for once more with `again`.
    fn names(&mut self, again: bool) -> Vec<String>;
    fn open(&mut self, name: &str) -> Result<Box<dyn Frames>>;
}

/// What comes out of the camera.
pub enum Output {
    /// One H.264 access unit in Annex-B format; `whole` when it can be decoded on its own.
    Unit {
        au: Vec<u8>,
        whole: bool,
    },
    Preview(image::RgbaImage),
    /// The camera of this name was opened.
    Opened(String),
    /// The camera of this name could not be opened, or stopped.
    Failed(String, String),
    /// No camera is left to try; `any` when there is one that does not work.
    NoCamera {
        any: bool,
    },
}

struct Running {
    name: String,
    frames: Box<dyn Frames>,
    encoder: Option<(VideoEncoder, (u32, u32))>,
    opened: Instant,
    last: Instant,
    seen: bool,
    sent: u32,
    asked: Option<Instant>,
}

/// Run the camera until the call ends. `chosen` is the name picked in the settings, or empty.
pub fn run(wishes: &Wishes, cameras: &mut dyn Cameras, chosen: &dyn Fn() -> String, out: &mut dyn FnMut(Output)) {
    let mut running: Option<Running> = None;
    let mut broken: Vec<String> = Vec::new();
    let mut picked = chosen();
    let mut told = false;
    let mut looked_again = false;
    while !wishes.stop.load(Ordering::Relaxed) {
        let now_picked = chosen();
        if now_picked != picked || !wishes.on.load(Ordering::Relaxed) {
            // Switching the camera off and on, or picking another, tries every one again.
            running = None;
            broken.clear();
            (told, looked_again) = (false, false);
            picked = now_picked;
            if !wishes.on.load(Ordering::Relaxed) {
                std::thread::sleep(POLL);
                continue;
            }
        }
        let Some(camera) = &mut running else {
            let names = cameras.names(false);
            let Some(name) = crate::media::resolve_capture_camera_device(&picked, &names, &broken) else {
                if !looked_again {
                    // One plugged in just now, or into another socket, is not in the list yet.
                    looked_again = true;
                    if !cameras.names(true).is_empty() {
                        broken.clear();
                    }
                    continue;
                }
                if !told {
                    told = true;
                    out(Output::NoCamera { any: !broken.is_empty() });
                }
                std::thread::sleep(POLL * 4);
                continue;
            };
            match cameras.open(&name) {
                Ok(frames) => {
                    out(Output::Opened(name.clone()));
                    let opened = Instant::now();
                    let last = opened;
                    let new = Running { name, frames, encoder: None, opened, last, seen: false, sent: 0, asked: None };
                    running = Some(new);
                }
                Err(error) => {
                    out(Output::Failed(name.clone(), error.to_string()));
                    broken.push(name);
                }
            }
            continue;
        };
        if let Err(error) = camera.step(wishes, out) {
            out(Output::Failed(camera.name.clone(), error.to_string()));
            // One that worked for a while may be back at once; one that did not would be opened for ever.
            if camera.seen && camera.opened.elapsed() > WORKED {
                (told, looked_again) = (false, false);
            } else {
                broken.push(camera.name.clone());
            }
            running = None;
        }
    }
}

impl Running {
    fn step(&mut self, wishes: &Wishes, out: &mut dyn FnMut(Output)) -> Result<()> {
        let Some(frame) = self.frames.next(POLL)? else {
            let patience = if self.seen { NEXT_FRAME } else { FIRST_FRAME };
            anyhow::ensure!(self.last.elapsed() < patience, "no picture for {} s", patience.as_secs());
            return Ok(());
        };
        if !wishes.on.load(Ordering::Relaxed) {
            return Ok(());
        }
        let now = Instant::now();
        (self.last, self.seen) = (now, true);
        let size = (frame.width, frame.height);
        if self.encoder.as_ref().is_none_or(|(_, of)| *of != size) {
            let (width, height) = sent_size(size);
            let encoder = VideoEncoder::with_config(width as usize, height as usize, CAPTURE_FPS as f32, BITRATE_BPS)?;
            (self.encoder, self.sent) = (Some((encoder, size)), 0);
        }
        let Some((encoder, _)) = &mut self.encoder else { return Ok(()) };
        let may_ask = self.asked.is_none_or(|at| now.duration_since(at) >= ASKED_PAUSE);
        let asked = may_ask && wishes.whole_picture.swap(false, Ordering::Relaxed);
        if asked {
            self.asked = Some(now);
        }
        let whole = asked || self.sent.is_multiple_of(WHOLE_PICTURE_EVERY);
        let au = encoder.encode_rgb(&frame.rgb, frame.width, frame.height, whole)?;
        if !au.is_empty() {
            // The encoder also makes a whole one by itself, when the picture changes at once.
            let whole = crate::media::au_has_idr(&au);
            self.sent = if whole { 1 } else { self.sent.wrapping_add(1) };
            out(Output::Unit { au, whole });
        }
        if let Some(preview) = preview(frame) {
            out(Output::Preview(preview));
        }
        Ok(())
    }
}

/// Size in which a camera picture is sent: its own, or smaller in the same shape. Both even.
pub fn sent_size((width, height): (u32, u32)) -> (u32, u32) {
    let (width, height) = (width.max(1), height.max(1));
    let scale = (f64::from(LARGEST.0) / f64::from(width)).min(f64::from(LARGEST.1) / f64::from(height)).min(1.0);
    let even = |side: u32| (((f64::from(side) * scale).round() as u32) & !1).max(16);
    (even(width), even(height))
}

fn preview(frame: RawFrame) -> Option<image::RgbaImage> {
    let size = sent_size((frame.width, frame.height));
    let picture = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(frame.width, frame.height, frame.rgb)?);
    let same = size == (picture.width(), picture.height());
    Some(if same { picture.into_rgba8() } else { picture.thumbnail(size.0, size.1).into_rgba8() })
}

/// The cameras that the operating system knows.
#[derive(Default)]
pub struct SystemCameras;

impl Frames for CameraProcess {
    fn next(&mut self, wait: Duration) -> Result<Option<RawFrame>> {
        self.poll_frame(wait)
    }
}

impl Cameras for SystemCameras {
    fn names(&mut self, again: bool) -> Vec<String> {
        crate::media::list_media_devices(again).1
    }

    fn open(&mut self, name: &str) -> Result<Box<dyn Frames>> {
        let id = crate::media::camera_id(name).ok_or_else(|| anyhow::anyhow!("not connected any more"))?;
        Ok(Box::new(CameraProcess::spawn(&id)?))
    }
}

/// `(name, id)` of the cameras a user may pick. Those of the same name are numbered.
pub fn named(devices: Vec<CameraDevice>) -> Vec<(String, String)> {
    let mut named: Vec<(String, String)> = Vec::new();
    for device in devices {
        let label = match device.label.trim() {
            "" => "Camera",
            label if crate::media::is_ignored_virtual_or_ir_device(label) => continue,
            label => label,
        };
        let free = |name: &str| !named.iter().any(|(taken, _)| taken == name);
        let numbered = (2..).map(|n| format!("{label} ({n})"));
        let name = std::iter::once(label.to_owned()).chain(numbered).find(|name| free(name));
        named.extend(name.map(|name| (name, device.id)));
    }
    named
}
