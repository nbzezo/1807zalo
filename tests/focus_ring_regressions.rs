//! Keyboard focus ring rules (UI/UX plan, wave 3, PR-6). Pure functions only.

use zalo_rust::ui_core::focus::{
    should_show_focus_ring, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH,
};

#[test]
fn ring_shows_only_for_keyboard_focus() {
    assert!(should_show_focus_ring(true, true));
    assert!(!should_show_focus_ring(true, false), "mouse click must not leave a ring");
    assert!(!should_show_focus_ring(false, true));
    assert!(!should_show_focus_ring(false, false));
}

#[test]
fn ring_geometry_matches_the_plan() {
    assert!((FOCUS_RING_WIDTH - 2.0).abs() < f32::EPSILON);
    assert!((FOCUS_RING_OFFSET - 2.0).abs() < f32::EPSILON);
}
