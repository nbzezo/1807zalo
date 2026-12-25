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

/// Input modality after one frame: a pointer press switches to mouse, keyboard navigation
/// (Tab, arrows, Enter, Space) switches to keyboard, anything else keeps the previous mode.
/// When both happen in the same frame the pointer wins.
pub fn next_input_modality(prev_keyboard: bool, keyboard_nav: bool, pointer_pressed: bool) -> bool {
    if pointer_pressed {
        false
    } else if keyboard_nav {
        true
    } else {
        prev_keyboard
    }
}
