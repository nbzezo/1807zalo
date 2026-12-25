//! Tells touchpad scrolling from a mouse wheel, so the content can follow the fingers.
//!
//! A wheel moves by whole notches while a precision touchpad sends fractions of one. Touchpad
//! steps are passed on whole; wheel notches are eased here over a few frames. Each frontend turns
//! its own events into calls to [`ScrollMotion`].

pub const DEFAULT_WHEEL_SPEED: f32 = 1.8;
pub const DEFAULT_TRACKPAD_SPEED: f32 = 1.3;
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 4.0;

/// A whole-notch step this soon after a fractional one still belongs to the touchpad.
const TRACKPAD_HOLD_SECS: f64 = 0.15;
/// Windows counts 120 units per notch; one unit is about 0.008.
const NOTCH_EPSILON: f32 = 0.004;
/// A wheel notch covers 90% of its way in this time.
const WHEEL_EASE_SECS: f32 = 0.05;
/// Frame time assumed for the first frame of a notch, when the app was idle before it.
const FIRST_FRAME_SECS: f32 = 1.0 / 60.0;
/// The last part of a notch smaller than this, in notches, is applied at once.
const WHEEL_REST: f32 = 0.02;
/// Lines per notch that Windows starts with; the wheel speed setting is tuned for it.
pub const DEFAULT_LINES: f32 = 3.0;
/// Lines per notch above this, or "one screen at a time", count as this many.
const MAX_LINES: f32 = 20.0;
/// How long a reading of the system's lines per notch is trusted.
const LINES_MAX_AGE_SECS: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollSpeeds {
    pub wheel: f32,
    pub trackpad: f32,
}

/// Scroll speed from the settings file, made safe to use.
pub fn normalized_speed(speed: f32, default: f32) -> f32 {
    if !speed.is_finite() || speed <= 0.0 {
        default
    } else {
        speed.clamp(MIN_SPEED, MAX_SPEED)
    }
}

/// Length of a wheel notch relative to the default, from the system's lines per notch.
///
/// `None` (not Windows, or not readable) and 0 keep the default.
pub fn notch_scale(lines: Option<u32>) -> f32 {
    match lines {
        None | Some(0) => 1.0,
        Some(lines) => (lines as f32).min(MAX_LINES) / DEFAULT_LINES,
    }
}

/// The user's "lines to scroll" mouse setting, where the system has one.
#[cfg(windows)]
pub fn system_wheel_lines() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWHEELSCROLLLINES};
    let mut lines: u32 = 0;
    let ok = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&mut lines as *mut u32).cast(), 0) };
    (ok != 0).then_some(lines)
}

/// The user's "lines to scroll" mouse setting, where the system has one.
#[cfg(not(windows))]
pub fn system_wheel_lines() -> Option<u32> {
    None
}

/// Characters a notch scrolls sideways, from the same settings.
#[cfg(windows)]
pub fn system_wheel_chars() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWHEELSCROLLCHARS};
    let mut chars: u32 = 0;
    let ok = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLCHARS, 0, (&mut chars as *mut u32).cast(), 0) };
    (ok != 0).then_some(chars)
}

/// Characters a notch scrolls sideways, from the same settings.
#[cfg(not(windows))]
pub fn system_wheel_chars() -> Option<u32> {
    None
}

/// What the system says a scroll event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollSource {
    Wheel,
    /// Fingers on a touchpad, or the momentum after them.
    Trackpad,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollUnit {
    Point,
    Line,
    Page,
}

/// Scrolling of one window over time.
#[derive(Debug, Default)]
pub struct ScrollMotion {
    last_fraction_at: Option<f64>,
    /// Wheel movement not yet passed on, in scaled lines.
    rest: Option<[f32; 2]>,
    last_frame_at: Option<f64>,
    /// Reading of [`system_wheel_lines`] and when it was taken.
    lines: Option<(f64, Option<u32>)>,
}

impl ScrollMotion {
    /// Start a frame. Returns the time since the last one while a notch is under way, or `None`
    /// when there is nothing to scroll.
    pub fn begin_frame(&mut self, time: f64, scrolled: bool) -> Option<f32> {
        let idle_since = self.last_frame_at.replace(time);
        if !scrolled && self.rest.is_none() {
            return None;
        }
        if scrolled && self.lines.is_none_or(|(at, _)| time - at > LINES_MAX_AGE_SECS) {
            self.lines = Some((time, system_wheel_lines()));
        }
        Some(match (self.rest, idle_since) {
            (Some(_), Some(last)) => ((time - last) as f32).max(0.0),
            _ => FIRST_FRAME_SECS,
        })
    }

    /// Queue `delta` notches of the wheel at the user's `speed`.
    pub fn add_notch(&mut self, delta: [f32; 2], speed: f32) {
        let notch = speed * notch_scale(self.lines.and_then(|(_, lines)| lines));
        let [x, y] = self.rest.unwrap_or_default();
        self.rest = Some([x + delta[0] * notch, y + delta[1] * notch]);
    }

    /// Drop what is left of a notch, because the touchpad took over.
    pub fn stop_wheel(&mut self) {
        self.rest = None;
    }

    /// Whether a notch is under way and needs another frame.
    pub fn is_easing(&self) -> bool {
        self.rest.is_some()
    }

    /// Part of the queued notches to scroll in a frame of `frame_secs`.
    pub fn ease(&mut self, frame_secs: f32) -> Option<[f32; 2]> {
        let rest = self.rest.take()?;
        let share = 1.0 - 0.1_f32.powf(frame_secs / WHEEL_EASE_SECS);
        let left = rest.map(|v| v * (1.0 - share));
        if left[0].abs().max(left[1].abs()) < WHEEL_REST {
            return Some(rest);
        }
        self.rest = Some(left);
        Some([rest[0] - left[0], rest[1] - left[1]])
    }

    pub fn is_trackpad(&mut self, unit: ScrollUnit, delta: [f32; 2], source: ScrollSource, time: f64) -> bool {
        match source {
            ScrollSource::Wheel => return false,
            ScrollSource::Trackpad => return true,
            ScrollSource::Unknown => {}
        }
        match unit {
            ScrollUnit::Point => true,
            ScrollUnit::Page => false,
            ScrollUnit::Line => {
                if delta.iter().any(|v| (v - v.round()).abs() > NOTCH_EPSILON) {
                    self.last_fraction_at = Some(time);
                    return true;
                }
                self.last_fraction_at.is_some_and(|at| time - at < TRACKPAD_HOLD_SECS)
            }
        }
    }
}
