//! Feeds egui's scroll events through [`ScrollMotion`].
//!
//! winit reports a touchpad and a wheel alike as wheel lines on Windows, and egui then eases
//! every step: 90% of it in 0.1 s. That makes a touchpad trail behind the fingers and drift after
//! they stop, and a wheel notch start late. Touchpad steps are passed on whole and wheel notches
//! are eased in half the time; both are wrapped in a touch gesture, which egui applies at once.

use eframe::egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, Vec2};

use crate::ui_core::scroll_motion::{ScrollMotion, ScrollSource, ScrollSpeeds, ScrollUnit};

#[derive(Debug, Default)]
pub struct ScrollInput {
    motion: ScrollMotion,
    /// A `TouchPhase::Start` was sent to egui with no `End` yet.
    gesture_open: bool,
    /// Where the notch under way came from.
    wheel: Option<(MouseWheelSource, Modifiers)>,
}

impl ScrollInput {
    /// Scales the scroll events of one frame and spreads wheel notches over the next frames.
    /// Returns `true` while a notch is under way: call it again in the next frame.
    ///
    /// Ctrl+scroll zooms (a touchpad pinch arrives that way too) and keeps egui's easing.
    /// Point deltas need no gesture: they have their own phases or are applied at once.
    /// `Start` is repeated on every step because egui ends a gesture by itself after a pause.
    pub fn process(&mut self, events: &mut Vec<Event>, time: f64, speeds: ScrollSpeeds) -> bool {
        let scrolled = events.iter().any(|e| matches!(e, Event::MouseWheel { .. }));
        let Some(frame_secs) = self.motion.begin_frame(time, scrolled) else {
            return false;
        };
        let mut out = Vec::with_capacity(events.len() + 2);
        for mut event in events.drain(..) {
            if let Event::MouseWheel { unit, delta, phase, source, modifiers } = &mut event {
                let zooming = modifiers.ctrl || modifiers.command;
                let trackpad = !zooming
                    && self.motion.is_trackpad(scroll_unit(*unit), (*delta).into(), scroll_source(*source), time);
                if !zooming && !trackpad && *unit == MouseWheelUnit::Line && *phase == TouchPhase::Move {
                    self.motion.add_notch((*delta).into(), speeds.wheel);
                    self.wheel = Some((*source, *modifiers));
                    continue;
                }
                if trackpad {
                    self.motion.stop_wheel();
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
        if let (Some(delta), Some((source, modifiers))) = (self.motion.ease(frame_secs), self.wheel) {
            let step = |phase, delta| Event::MouseWheel { unit: MouseWheelUnit::Line, delta, phase, source, modifiers };
            out.push(step(TouchPhase::Start, Vec2::ZERO));
            out.push(step(TouchPhase::Move, delta.into()));
            self.gesture_open = true;
        }
        *events = out;
        self.motion.is_easing()
    }
}

fn scroll_unit(unit: MouseWheelUnit) -> ScrollUnit {
    match unit {
        MouseWheelUnit::Point => ScrollUnit::Point,
        MouseWheelUnit::Line => ScrollUnit::Line,
        MouseWheelUnit::Page => ScrollUnit::Page,
    }
}

fn scroll_source(source: MouseWheelSource) -> ScrollSource {
    match source {
        MouseWheelSource::Wheel => ScrollSource::Wheel,
        MouseWheelSource::Trackpad | MouseWheelSource::Momentum => ScrollSource::Trackpad,
        _ => ScrollSource::Unknown,
    }
}
