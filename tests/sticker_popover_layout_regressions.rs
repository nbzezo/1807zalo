//! Sticker popover placement.

use eframe::egui::{Pos2, Rect, Vec2};
use zalo_rust::gui::test_api::compute_sticker_popover_layout;

#[test]
fn compact_layout_uses_4_cols_inside_standard_window() {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1020.0, 700.0));
    let composer = Rect::from_min_size(Pos2::new(362.0, 616.0), Vec2::new(658.0, 84.0));
    let layout = compute_sticker_popover_layout(screen, composer, false);
    assert_eq!(layout.cols, 4);
    assert!(layout.rect.bottom() <= composer.top());
    assert!(layout.rect.left() >= screen.left() + 8.0);
    assert!(layout.rect.right() <= screen.right() - 8.0);
    assert!(layout.rect.top() >= screen.top() + 44.0);
}

#[test]
fn expanded_layout_uses_6_cols_and_grows_within_screen() {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1020.0, 700.0));
    let composer = Rect::from_min_size(Pos2::new(362.0, 616.0), Vec2::new(658.0, 84.0));
    let compact = compute_sticker_popover_layout(screen, composer, false);
    let expanded = compute_sticker_popover_layout(screen, composer, true);
    assert_eq!(expanded.cols, 6);
    assert!(expanded.rect.width() > compact.rect.width());
    assert!(expanded.rect.height() >= compact.rect.height());
    assert!(expanded.rect.right() <= screen.right() - 8.0);
    assert!(expanded.rect.top() >= screen.top() + 44.0);
}

#[test]
fn narrow_pane_layout_never_clips_or_overflows() {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 360.0));
    let composer = Rect::from_min_size(Pos2::new(68.0, 286.0), Vec2::new(412.0, 74.0));
    let layout = compute_sticker_popover_layout(screen, composer, false);
    assert!(layout.rect.left() >= screen.left() + 8.0);
    assert!(layout.rect.right() <= screen.right() - 8.0);
    assert!(layout.rect.top() >= screen.top() + 44.0);
    assert!(layout.cols >= 3);
    assert!(layout.cell_size >= 52.0);
}
