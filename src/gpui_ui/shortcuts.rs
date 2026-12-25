//! Keyboard shortcuts of the whole window, in one place. A screen adds its own here when it moves
//! from egui, so that no two of them claim the same keys.

use gpui::{actions, App, KeyBinding};

actions!(app, [Quit, ToggleShortcutSheet]);

/// Keys as GPUI spells them, with Cmd for Ctrl on macOS where egui does so.
pub const QUIT_KEYS: &str = "ctrl-q";
pub const SHORTCUT_SHEET_KEYS: &str = if cfg!(target_os = "macos") { "cmd-/" } else { "ctrl-/" };

pub(super) fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(QUIT_KEYS, Quit, None),
        KeyBinding::new(SHORTCUT_SHEET_KEYS, ToggleShortcutSheet, None),
    ]);
}
