//! Floating detail window (task and note editors): where it opens, where it comes back after
//! "Phóng to", and how wide its contents may grow.

use eframe::egui::{Pos2, Rect, Vec2};
use zalo_rust::gui::responsive::{floating_pane_rect, MIN_FLOATING_PANE};
use zalo_rust::ui_core::detail_pane::readable_margin;

const PAD: f32 = 16.0;

/// Page area of a 1920×1032 window with a 66px navigation rail.
fn page() -> Rect {
    Rect::from_min_max(Pos2::new(66.0, 0.0), Pos2::new(1920.0, 1032.0))
}

fn inside(outer: Rect, inner: Rect) -> bool {
    outer.contains_rect(inner)
}

#[test]
fn first_open_is_centered_in_the_page_not_the_screen() {
    let rect = floating_pane_rect(page(), PAD, None, Vec2::new(600.0, 800.0), 792.0);
    assert_eq!(rect.size(), Vec2::new(600.0, 800.0));
    assert_eq!(rect.center(), page().shrink(PAD).center());
}

#[test]
fn restore_keeps_the_last_place_and_size() {
    let saved = Rect::from_min_size(Pos2::new(300.0, 120.0), Vec2::new(640.0, 700.0));
    assert_eq!(floating_pane_rect(page(), PAD, Some(saved), Vec2::new(600.0, 800.0), 792.0), saved);
}

#[test]
fn a_window_grown_across_the_screen_comes_back_narrow_and_off_the_rail() {
    // What the shipped build showed after "Thu về cỡ cũ": full width, over the rail.
    let saved = Rect::from_min_size(Pos2::new(0.0, 134.0), Vec2::new(1908.0, 596.0));
    let rect = floating_pane_rect(page(), PAD, Some(saved), Vec2::new(600.0, 800.0), 792.0);
    assert_eq!(rect.width(), 792.0);
    assert_eq!(rect.height(), 596.0);
    assert!(rect.min.x >= page().min.x + PAD, "window must not cover the navigation rail: {rect:?}");
    assert!(inside(page().shrink(PAD), rect));
}

#[test]
fn a_window_dragged_off_the_page_is_moved_back_inside() {
    let saved = Rect::from_min_size(Pos2::new(1700.0, 900.0), Vec2::new(600.0, 500.0));
    let rect = floating_pane_rect(page(), PAD, Some(saved), Vec2::new(600.0, 800.0), 792.0);
    assert_eq!(rect.size(), saved.size());
    assert!(inside(page().shrink(PAD), rect), "{rect:?}");
}

#[test]
fn small_pages_keep_the_window_inside_even_below_its_minimum() {
    let small = Rect::from_min_max(Pos2::new(66.0, 0.0), Pos2::new(420.0, 300.0));
    let rect = floating_pane_rect(small, PAD, None, Vec2::new(760.0, 800.0), 1132.0);
    assert!(inside(small.shrink(PAD), rect), "{rect:?}");
    let normal = floating_pane_rect(page(), PAD, Some(Rect::from_min_size(Pos2::new(200.0, 200.0), Vec2::splat(10.0))), Vec2::new(600.0, 800.0), 792.0);
    assert_eq!(normal.size(), MIN_FLOATING_PANE);
}

#[test]
fn unusable_saved_rects_fall_back_to_the_default() {
    let fallback = floating_pane_rect(page(), PAD, None, Vec2::new(600.0, 800.0), 792.0);
    for saved in [Rect::NOTHING, Rect::from_min_size(Pos2::new(f32::NAN, 0.0), Vec2::splat(500.0)), Rect::from_min_size(Pos2::ZERO, Vec2::ZERO)] {
        assert_eq!(floating_pane_rect(page(), PAD, Some(saved), Vec2::new(600.0, 800.0), 792.0), fallback);
    }
}

#[test]
fn maximized_contents_stay_in_a_readable_column() {
    // Maximized note window: page shrunk by the pad is 1822px wide; contents stay 760px.
    let margin = readable_margin(1822.0, PAD, 760.0);
    assert_eq!(1822.0 - 2.0 * margin, 760.0);
    // A normal window narrower than the column keeps the usual padding.
    assert_eq!(readable_margin(600.0, PAD, 760.0), PAD);
    assert_eq!(readable_margin(f32::NAN, PAD, 760.0), PAD);
}
