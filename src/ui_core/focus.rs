//! Keyboard focus-ring rules (UI/UX plan, wave 3, PR-6). Pure logic, no UI framework dependency, so
//! `tests/focus_and_navigation_regressions.rs` can check it directly; `theme.rs` paints the ring.

/// Stroke width of the keyboard focus ring.
pub const FOCUS_RING_WIDTH: f32 = 2.0;
/// Gap between a widget's edge and its focus ring.
pub const FOCUS_RING_OFFSET: f32 = 2.0;

/// A focused widget shows its ring only when the user is navigating with the keyboard, so a
/// mouse click that also grants focus never leaves a ring behind.
pub fn should_show_focus_ring(has_focus: bool, last_input_was_keyboard: bool) -> bool {
    has_focus && last_input_was_keyboard
}
