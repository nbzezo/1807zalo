//! Touchpad scrolling follows the fingers at once; a mouse wheel is eased over a few frames.

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase, Vec2, vec2};
use zalo_rust::gui::scroll_input::ScrollInput;
use zalo_rust::ui_core::scroll_motion::{
    DEFAULT_TRACKPAD_SPEED, DEFAULT_WHEEL_SPEED, ScrollSpeeds, normalized_speed, notch_scale,
};

const SPEEDS: ScrollSpeeds = ScrollSpeeds { wheel: 1.8, trackpad: 1.3 };
const LINE: f32 = 40.0;
const DT: f64 = 1.0 / 60.0;

struct Rig {
    ctx: egui::Context,
    input: ScrollInput,
}

impl Rig {
    fn new() -> Self {
        let rig = Self { ctx: egui::Context::default(), input: ScrollInput::default() };
        assert_eq!(rig.ctx.options(|o| o.input_options.line_scroll_speed), LINE);
        rig
    }

    /// Runs one frame and returns `(scroll, zoom)`.
    fn frame(&mut self, time: f64, mut events: Vec<Event>) -> (Vec2, f32) {
        self.input.process(&mut events, time, SPEEDS);
        let raw = RawInput { time: Some(time), events, ..Default::default() };
        let mut seen = None;
        let output = self.ctx.run_ui(raw, |ui| {
            if seen.is_none() {
                seen = Some(ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta())));
            }
        });
        output.drop_without_applying_deltas();
        seen.expect("a frame ran")
    }

    /// Total scroll of the `frames` idle frames after `time`.
    fn drift(&mut self, time: f64, frames: usize) -> f32 {
        (1..=frames).map(|i| self.frame(time + i as f64 * DT, vec![]).0.y).sum()
    }
}

fn wheel(delta: Vec2) -> Event {
    wheel_with(delta, MouseWheelUnit::Line, MouseWheelSource::Unknown, Modifiers::NONE)
}

fn wheel_with(
    delta: Vec2,
    unit: MouseWheelUnit,
    source: MouseWheelSource,
    modifiers: Modifiers,
) -> Event {
    Event::MouseWheel { unit, delta, phase: TouchPhase::Move, source, modifiers }
}

fn units(n: i32) -> Event {
    wheel(vec2(0.0, n as f32 / 120.0))
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.1, "{a} is not {b}");
}

#[test]
fn touchpad_step_is_applied_in_the_same_frame_without_drift() {
    let mut rig = Rig::new();
    for (i, n) in [7, 45, 90, -33].into_iter().enumerate() {
        let time = i as f64 * DT;
        near(rig.frame(time, vec![units(n)]).0.y, n as f32 / 120.0 * LINE * SPEEDS.trackpad);
    }
    near(rig.drift(4.0 * DT, 30), 0.0);
}

#[test]
fn several_touchpad_steps_in_one_frame_add_up() {
    let mut rig = Rig::new();
    let (scroll, _) = rig.frame(0.0, vec![units(10), units(20), units(31)]);
    near(scroll.y, 61.0 / 120.0 * LINE * SPEEDS.trackpad);
}

#[test]
fn horizontal_touchpad_step_is_applied_at_once() {
    let mut rig = Rig::new();
    let (scroll, _) = rig.frame(0.0, vec![wheel(vec2(0.25, 0.0))]);
    near(scroll.x, 0.25 * LINE * SPEEDS.trackpad);
}

#[test]
fn touchpad_works_again_after_a_pause() {
    let mut rig = Rig::new();
    rig.frame(0.0, vec![units(50)]);
    near(rig.frame(5.0, vec![units(50)]).0.y, 50.0 / 120.0 * LINE * SPEEDS.trackpad);
}

#[test]
fn whole_notch_inside_a_touchpad_gesture_stays_touchpad() {
    let mut rig = Rig::new();
    rig.frame(0.0, vec![units(100)]);
    near(rig.frame(DT, vec![units(120)]).0.y, LINE * SPEEDS.trackpad);
}

#[test]
fn mouse_notch_keeps_its_easing_and_full_distance() {
    let mut rig = Rig::new();
    let total = LINE * SPEEDS.wheel;
    let first = rig.frame(0.0, vec![units(120)]).0.y;
    assert!(first > 0.0 && first < total * 0.7, "not eased: {first}");
    near(first + rig.drift(0.0, 60), total);
}

#[test]
fn mouse_notch_starts_at_once_and_is_over_within_a_tenth_of_a_second() {
    let mut rig = Rig::new();
    let total = LINE * SPEEDS.wheel;
    let mut done = rig.frame(20.0, vec![units(-120)]).0.y;
    assert!(-done > total * 0.5, "moved {done} of {total} in the first frame");
    for i in 1..=6 {
        let step = rig.frame(20.0 + i as f64 * DT, vec![]).0.y;
        assert!(step <= 0.0, "turned back by {step}");
        done += step;
    }
    near(done, -total);
}

#[test]
fn wheel_steps_ask_for_the_next_frame_until_the_notch_is_over() {
    let mut input = ScrollInput::default();
    let mut frames = 0;
    let mut events = vec![units(120)];
    let mut moved = 0.0;
    while input.process(&mut events, frames as f64 * DT, SPEEDS) {
        frames += 1;
        assert!(frames < 20, "never ends");
        moved += events.drain(..).map(step_y).sum::<f32>();
    }
    moved += events.drain(..).map(step_y).sum::<f32>();
    assert!(frames >= 3, "eased over {frames} frames");
    assert!((moved - SPEEDS.wheel).abs() < 1e-4, "moved {moved}");
    assert!(!input.process(&mut events, 9.0, SPEEDS) && events.is_empty());
}

fn step_y(event: Event) -> f32 {
    match event {
        Event::MouseWheel { delta, .. } => delta.y,
        _ => 0.0,
    }
}

#[test]
fn turning_the_wheel_back_undoes_what_is_left_of_the_last_notch() {
    let mut rig = Rig::new();
    let mut done = rig.frame(0.0, vec![units(120)]).0.y;
    done += rig.frame(DT, vec![units(-120)]).0.y;
    near(done + rig.drift(DT, 60), 0.0);
}

#[test]
fn system_lines_per_notch_change_the_length_of_a_notch() {
    assert_eq!(notch_scale(None), 1.0);
    assert_eq!(notch_scale(Some(3)), 1.0, "the Windows default changes nothing");
    assert_eq!(notch_scale(Some(6)), 2.0);
    assert_eq!(notch_scale(Some(0)), 1.0);
    assert_eq!(notch_scale(Some(u32::MAX)), notch_scale(Some(20)), "one screen at a time");
}

/// The wheel keeps turning without a pause, so egui never ends the touch gesture by itself.
/// Only the last notch, at 0.16 s, is past the touchpad hold time.
#[test]
fn mouse_gets_its_easing_back_after_the_touchpad() {
    let mut rig = Rig::new();
    rig.frame(0.0, vec![units(50)]);
    let mut last = 0.0;
    for i in 1..=4 {
        last = rig.frame(i as f64 * 0.04, vec![units(120)]).0.y;
    }
    let total = LINE * SPEEDS.wheel;
    assert!(last > 0.0 && last < total * 0.99, "not eased: {last}");
    near(last + rig.drift(0.16, 60), total);
}

#[test]
fn ctrl_scroll_still_zooms_at_the_wheel_speed() {
    let mut rig = Rig::new();
    let mut events =
        vec![wheel_with(vec2(0.0, 0.25), MouseWheelUnit::Line, MouseWheelSource::Unknown, Modifiers::CTRL)];
    ScrollInput::default().process(&mut events, 0.0, SPEEDS);
    assert_eq!(events.len(), 1);
    assert!(matches!(events[0], Event::MouseWheel { delta, .. } if (delta.y - 0.45).abs() < 1e-5));

    let command = Modifiers { ctrl: true, command: true, ..Default::default() };
    let step = wheel_with(vec2(0.0, 0.25), MouseWheelUnit::Line, MouseWheelSource::Unknown, command);
    let (scroll, zoom) = rig.frame(0.0, vec![step]);
    assert_eq!(scroll, Vec2::ZERO);
    assert!(zoom > 1.0);
}

#[test]
fn known_source_wins_over_the_step_size() {
    let scaled = |unit, source| {
        let mut events = vec![wheel_with(vec2(0.0, 0.5), unit, source, Modifiers::NONE)];
        ScrollInput::default().process(&mut events, 0.0, SPEEDS);
        match events.last() {
            Some(Event::MouseWheel { delta, .. }) => delta.y,
            other => panic!("unexpected {other:?}"),
        }
    };
    let mut rig = Rig::new();
    let step = wheel_with(vec2(0.0, 0.5), MouseWheelUnit::Line, MouseWheelSource::Wheel, Modifiers::NONE);
    let first = rig.frame(0.0, vec![step]).0.y;
    let total = 0.5 * LINE * SPEEDS.wheel;
    assert!(first < total * 0.7, "not eased: {first}");
    near(first + rig.drift(0.0, 60), total);
    near(scaled(MouseWheelUnit::Point, MouseWheelSource::Trackpad), 0.65);
    near(scaled(MouseWheelUnit::Point, MouseWheelSource::Momentum), 0.65);
}

#[test]
fn other_events_keep_their_order() {
    let mut events = vec![Event::Copy, units(10), Event::Cut];
    ScrollInput::default().process(&mut events, 0.0, SPEEDS);
    assert_eq!(events.first(), Some(&Event::Copy));
    assert_eq!(events.last(), Some(&Event::Cut));
}

#[test]
fn unusable_speeds_fall_back_to_the_default() {
    assert_eq!((DEFAULT_WHEEL_SPEED, DEFAULT_TRACKPAD_SPEED), (1.8, 1.3));
    for bad in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
        assert_eq!(normalized_speed(bad, 1.3), 1.3);
    }
    assert_eq!(normalized_speed(0.1, 1.3), 0.5);
    assert_eq!(normalized_speed(9.0, 1.3), 4.0);
    assert_eq!(normalized_speed(2.2, 1.8), 2.2);
}
