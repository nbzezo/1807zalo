//! Tells touchpad scrolling from a mouse wheel, so the content can follow the fingers.
//!
//! winit reports both as wheel lines on Windows, and egui then eases every step over about
//! 0.1 s. That suits a wheel notch but makes a touchpad trail behind the fingers and drift
//! after they stop. A wheel moves by whole notches while a precision touchpad sends fractions
//! of one. Touchpad steps are wrapped in a touch gesture, which egui applies at once.

use egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

pub const DEFAULT_WHEEL_SPEED: f32 = 1.8;
pub const DEFAULT_TRACKPAD_SPEED: f32 = 1.3;
pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 4.0;

/// A whole-notch step this soon after a fractional one still belongs to the touchpad.
const TRACKPAD_HOLD_SECS: f64 = 0.15;
/// Windows counts 120 units per notch; one unit is about 0.008.
const NOTCH_EPSILON: f32 = 0.004;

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

#[derive(Debug, Default)]
pub struct ScrollInput {
    last_fraction_at: Option<f64>,
    /// A `TouchPhase::Start` was sent to egui with no `End` yet.
    gesture_open: bool,
}

impl ScrollInput {
    /// Scales the scroll events of one frame and marks the touchpad ones as a touch gesture.
    pub fn process(&mut self, events: &mut Vec<Event>, time: f64, speeds: ScrollSpeeds) {
        if !events.iter().any(|e| matches!(e, Event::MouseWheel { .. })) {
            return;
        }
        let mut out = Vec::with_capacity(events.len() + 2);
        for mut event in events.drain(..) {
            if let Event::MouseWheel { unit, delta, phase, source, modifiers } = &mut event {
                // Ctrl+scroll zooms (a touchpad pinch arrives that way too): keep it as it was.
                let zooming = modifiers.ctrl || modifiers.command;
                let trackpad = !zooming && self.is_trackpad(*unit, *delta, *source, time);
                *delta *= if trackpad { speeds.trackpad } else { speeds.wheel };

                // Point deltas come with their own phases, or are already applied at once.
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
                    if needs_gesture {
                        // Repeated on every step: egui ends a gesture by itself after a pause.
                        out.push(boundary(TouchPhase::Start));
                    } else {
                        // Otherwise egui would skip the easing of the wheel notches that follow.
                        out.push(boundary(TouchPhase::End));
                    }
                    self.gesture_open = needs_gesture;
                }
            }
            out.push(event);
        }
        *events = out;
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
