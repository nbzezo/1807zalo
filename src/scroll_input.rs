//! Tells touchpad scrolling from a mouse wheel, so the content can follow the fingers.
//!
//! winit reports both as wheel lines on Windows, and egui then eases every step: 90% of it in
//! 0.1 s. That makes a touchpad trail behind the fingers and drift after they stop, and a wheel
//! notch start late. A wheel moves by whole notches while a precision touchpad sends fractions
//! of one. Touchpad steps are passed on whole and wheel notches are eased here in half the time;
//! both are wrapped in a touch gesture, which egui applies at once.

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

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
const DEFAULT_LINES: f32 = 3.0;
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

/// Wheel movement not yet passed on to egui, in scaled lines.
#[derive(Debug, Clone, Copy)]
struct Easing {
    rest: Vec2,
    source: MouseWheelSource,
    modifiers: Modifiers,
}

#[derive(Debug, Default)]
pub struct ScrollInput {
    last_fraction_at: Option<f64>,
    /// A `TouchPhase::Start` was sent to egui with no `End` yet.
    gesture_open: bool,
    wheel: Option<Easing>,
    last_frame_at: Option<f64>,
    /// Reading of [`system_wheel_lines`] and when it was taken.
    lines: Option<(f64, Option<u32>)>,
}

impl ScrollInput {
    /// Scales the scroll events of one frame and spreads wheel notches over the next frames.
    /// Returns `true` while a notch is under way: call it again in the next frame.
    ///
    /// Ctrl+scroll zooms (a touchpad pinch arrives that way too) and keeps egui's easing.
    /// Point deltas need no gesture: they have their own phases or are applied at once.
    /// `Start` is repeated on every step because egui ends a gesture by itself after a pause.
    pub fn process(&mut self, events: &mut Vec<Event>, time: f64, speeds: ScrollSpeeds) -> bool {
        let idle_since = self.last_frame_at.replace(time);
        let scrolled = events.iter().any(|e| matches!(e, Event::MouseWheel { .. }));
        if !scrolled && self.wheel.is_none() {
            return false;
        }
        if scrolled && self.lines.is_none_or(|(at, _)| time - at > LINES_MAX_AGE_SECS) {
            self.lines = Some((time, system_wheel_lines()));
        }
        let notch = speeds.wheel * notch_scale(self.lines.and_then(|(_, lines)| lines));
        let frame_secs = match (self.wheel, idle_since) {
            (Some(_), Some(last)) => ((time - last) as f32).max(0.0),
            _ => FIRST_FRAME_SECS,
        };
        let mut out = Vec::with_capacity(events.len() + 2);
        for mut event in events.drain(..) {
            if let Event::MouseWheel { unit, delta, phase, source, modifiers } = &mut event {
                let zooming = modifiers.ctrl || modifiers.command;
                let trackpad = !zooming && self.is_trackpad(*unit, *delta, *source, time);
                if !zooming && !trackpad && *unit == MouseWheelUnit::Line && *phase == TouchPhase::Move {
                    let rest = self.wheel.map_or(Vec2::ZERO, |w| w.rest);
                    self.wheel = Some(Easing { rest: rest + *delta * notch, source: *source, modifiers: *modifiers });
                    continue;
                }
                if trackpad {
                    self.wheel = None;
                }
                *delta *= if trackpad { speeds.trackpad } else { speeds.wheel };

                let needs_gesture =
                    trackpad && *unit == MouseWheelUnit::Line && *phase == TouchPhase::Move;
                if needs_gesture || self.gesture_open {
                    let boundary = |phase| Event::MouseWheel {
                        unit: *unit,
                        delta: Vec2::ZERO,
                        phase,
                        source: *source,
                        modifiers: *modifiers,
                    };
                    out.push(boundary(if needs_gesture { TouchPhase::Start } else { TouchPhase::End }));
                    self.gesture_open = needs_gesture;
                }
            }
            out.push(event);
        }
        if let Some(wheel) = self.wheel.take() {
            let share = 1.0 - 0.1_f32.powf(frame_secs / WHEEL_EASE_SECS);
            let left = wheel.rest * (1.0 - share);
            let done = left.x.abs().max(left.y.abs()) < WHEEL_REST;
            let step = |phase, delta| Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta,
                phase,
                source: wheel.source,
                modifiers: wheel.modifiers,
            };
            out.push(step(TouchPhase::Start, Vec2::ZERO));
            out.push(step(TouchPhase::Move, if done { wheel.rest } else { wheel.rest - left }));
            self.gesture_open = true;
            self.wheel = (!done).then_some(Easing { rest: left, ..wheel });
        }
        *events = out;
        self.wheel.is_some()
    }

    fn is_trackpad(
        &mut self,
        unit: MouseWheelUnit,
        delta: Vec2,
        source: MouseWheelSource,
        time: f64,
    ) -> bool {
        match source {
            MouseWheelSource::Wheel => return false,
            MouseWheelSource::Trackpad | MouseWheelSource::Momentum => return true,
            _ => {}
        }
        match unit {
            MouseWheelUnit::Point => true,
            MouseWheelUnit::Page => false,
            MouseWheelUnit::Line => {
                let fraction = |v: f32| (v - v.round()).abs() > NOTCH_EPSILON;
                if fraction(delta.x) || fraction(delta.y) {
                    self.last_fraction_at = Some(time);
                    return true;
                }
                self.last_fraction_at
                    .is_some_and(|at| time - at < TRACKPAD_HOLD_SECS)
            }
        }
    }
}
