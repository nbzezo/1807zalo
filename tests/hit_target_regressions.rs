//! Minimum pointer target (UI/UX plan, wave 4, PR-12): small controls keep their painted size
//! but their clickable area grows to 24x24 around the same center.

use eframe::egui::{pos2, vec2, Rect};
use zalo_rust::gui::responsive::min_hit_rect;
use zalo_rust::ui_core::control_metrics::MIN_HIT_TARGET;

#[test]
fn minimum_target_is_the_wcag_aa_size() {
    assert!((MIN_HIT_TARGET - 24.0).abs() < f32::EPSILON);
}

#[test]
fn small_rects_grow_around_their_center() {
    let icon = Rect::from_center_size(pos2(100.0, 50.0), vec2(16.0, 16.0));
    let hit = min_hit_rect(icon);
    assert_eq!(hit.size(), vec2(24.0, 24.0));
    assert_eq!(hit.center(), icon.center());
    assert!(hit.contains_rect(icon));
}

#[test]
fn only_the_short_axis_grows() {
    let toggle = Rect::from_min_size(pos2(0.0, 0.0), vec2(36.0, 20.0));
    let hit = min_hit_rect(toggle);
    assert_eq!(hit.size(), vec2(36.0, 24.0));
    assert_eq!(hit.center(), toggle.center());
}

#[test]
fn large_enough_rects_are_untouched() {
    let row = Rect::from_min_size(pos2(4.0, 8.0), vec2(220.0, 30.0));
    assert_eq!(min_hit_rect(row), row);
    let exact = Rect::from_min_size(pos2(0.0, 0.0), vec2(24.0, 24.0));
    assert_eq!(min_hit_rect(exact), exact);
}
