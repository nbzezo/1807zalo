//! Touchpad scrolling follows the fingers at once; a mouse wheel is eased over a few frames.

use zalo_rust::ui_core::scroll_motion::{
    normalized_speed, notch_scale, ScrollMotion, ScrollSource, ScrollUnit, DEFAULT_TRACKPAD_SPEED, DEFAULT_WHEEL_SPEED,
};

const DT: f64 = 1.0 / 60.0;
const SPEED: f32 = 1.8;

/// Turn the wheel by `delta` notches at `time`; returns what the first frame scrolls.
fn turn(motion: &mut ScrollMotion, delta: f32, time: f64) -> f32 {
    let secs = motion.begin_frame(time, true).expect("scrolled");
    motion.add_notch([0.0, delta], SPEED);
    motion.ease(secs).expect("a notch waits")[1]
}

/// Everything that is still scrolled after `time`, and in how many frames.
fn rest(motion: &mut ScrollMotion, time: f64) -> (f32, usize) {
    let (mut total, mut frames) = (0.0, 0);
    while let Some(secs) = motion.begin_frame(time + (frames + 1) as f64 * DT, false) {
        total += motion.ease(secs).expect("a notch waits")[1];
        frames += 1;
    }
    (total, frames)
}

fn touches(motion: &mut ScrollMotion, units: i32, time: f64) -> bool {
    motion.is_trackpad(ScrollUnit::Line, [0.0, units as f32 / 120.0], ScrollSource::Unknown, time)
}

#[test]
fn parts_of_a_notch_come_from_a_touchpad() {
    let mut motion = ScrollMotion::default();
    assert!([7, 45, 90, -33].into_iter().all(|units| touches(&mut motion, units, 0.0)));
    assert!(touches(&mut motion, 120, 0.05), "a whole notch inside the gesture");
    assert!(!touches(&mut motion, 120, 1.0), "the mouse after a pause");
}

#[test]
fn known_source_wins_over_the_step_size() {
    let mut motion = ScrollMotion::default();
    assert!(!motion.is_trackpad(ScrollUnit::Line, [0.0, 0.5], ScrollSource::Wheel, 0.0));
    assert!(motion.is_trackpad(ScrollUnit::Line, [0.0, 1.0], ScrollSource::Trackpad, 0.0));
    assert!(motion.is_trackpad(ScrollUnit::Point, [0.0, 1.0], ScrollSource::Unknown, 0.0));
    assert!(!motion.is_trackpad(ScrollUnit::Page, [0.0, 1.0], ScrollSource::Unknown, 0.0));
}

#[test]
fn a_notch_starts_at_once_and_keeps_its_full_distance() {
    let mut motion = ScrollMotion::default();
    let whole = SPEED * notch_scale(None);
    let first = turn(&mut motion, 1.0, 0.0);
    assert!(first > 0.0 && first < whole * 0.7, "not eased: {first}");
    let (more, frames) = rest(&mut motion, 0.0);
    assert!((first + more - whole).abs() < 0.01, "{first} and {more}");
    assert!((2..=12).contains(&frames), "{frames} frames");
    assert!(!motion.is_easing(), "no frame is asked for afterwards");
}

#[test]
fn turning_the_wheel_back_undoes_what_is_left_of_the_last_notch() {
    let mut motion = ScrollMotion::default();
    let first = turn(&mut motion, 1.0, 0.0);
    let back = turn(&mut motion, -1.0, DT);
    let (more, _) = rest(&mut motion, DT);
    assert!((first + back + more).abs() < 0.01);
}

#[test]
fn the_touchpad_drops_the_rest_of_a_notch() {
    let mut motion = ScrollMotion::default();
    turn(&mut motion, 1.0, 0.0);
    motion.stop_wheel();
    assert!(!motion.is_easing() && motion.begin_frame(DT, false).is_none());
}

#[test]
fn system_lines_per_notch_change_the_length_of_a_notch() {
    assert_eq!(notch_scale(Some(3)), notch_scale(None));
    assert!(notch_scale(Some(6)) > notch_scale(Some(3)) && notch_scale(Some(1)) < notch_scale(Some(3)));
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
