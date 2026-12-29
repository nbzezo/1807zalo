//! Keyboard shortcuts of the whole window, in one place. Screens add theirs here, so
//! that no two of them claim the same keys.

use gpui::{actions, App, KeyBinding};
use gpui_component::input::Enter;

use crate::ui_core::navigation::{page_for_digit, Page};

actions!(
    app,
    [
        Quit,
        Lock,
        ToggleShortcutSheet,
        ToggleQuickSwitch,
        PreviousThread,
        NextThread,
        PreviousUnread,
        NextUnread,
        CopySelection,
        SearchChat,
        PasteFiles,
        TakeScreenshot,
        ShowPrivacy,
        ToggleTaskCapture,
        DuplicateTask,
        NewOnPage,
        FindOnPage,
        SaveOnPage,
        QuickNote
    ]
);

/// Show a page of the main screen, by its place on the keyboard.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = app, no_json)]
pub struct OpenPage(pub Page);

/// Put this Markdown mark around the selected text of a note, or take it off.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = note, no_json)]
pub struct MarkText(pub &'static str);

/// Move the block of a note with the text cursor this many places.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = note, no_json)]
pub struct MoveBlock(pub isize);

/// Choose whole blocks of a note, up (-1) or down (1). Passed on while the text cursor stays in one.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = note, no_json)]
pub struct ExtendBlocks(pub isize);

actions!(
    note,
    [
        /// Copy the block of a note with the text cursor, with all below it.
        DuplicateBlock
    ]
);

/// Keys as GPUI spells them, with Cmd for Ctrl on macOS where people expect it.
pub const QUIT_KEYS: &str = "ctrl-q";
pub const LOCK_KEYS: &str = if cfg!(target_os = "macos") { "cmd-l" } else { "ctrl-l" };
pub const SHORTCUT_SHEET_KEYS: &str = if cfg!(target_os = "macos") { "cmd-/" } else { "ctrl-/" };

pub const QUICK_SWITCH_KEYS: &str = if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" };
pub const COPY_KEYS: &str = if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" };
pub const SEARCH_CHAT_KEYS: &str = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
/// Keys of the box that adds a task from anywhere.
pub const TASK_CAPTURE_KEYS: &str = if cfg!(target_os = "macos") { "cmd-j" } else { "ctrl-j" };
/// Key that copies the open task.
pub const DUPLICATE_TASK_KEYS: &str = if cfg!(target_os = "macos") { "cmd-d" } else { "ctrl-d" };
/// Keys of a screenshot; the first one is told to the user.
const SCREENSHOT_KEYS: [&str; 3] = if cfg!(target_os = "macos") {
    ["alt-a", "cmd-shift-a", "cmd-shift-x"]
} else {
    ["alt-a", "ctrl-shift-a", "ctrl-shift-x"]
};
const PASTE_KEYS: [&str; 2] = [if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" }, "shift-insert"];
/// Keys of the privacy page of the settings.
pub const PRIVACY_KEYS: &str = if cfg!(target_os = "macos") { "cmd-shift-p" } else { "ctrl-shift-p" };
/// Keys that the page on screen answers: something new on it, a search in all of it, and storing
/// what is open.
pub const NEW_KEYS: &str = if cfg!(target_os = "macos") { "cmd-n" } else { "ctrl-n" };
pub const FIND_KEYS: &str = if cfg!(target_os = "macos") { "cmd-p" } else { "ctrl-p" };
pub const SAVE_KEYS: &str = "ctrl-s";
/// Keys of a new note over any page.
pub const QUICK_NOTE_KEYS: &str = if cfg!(target_os = "macos") { "cmd-shift-n" } else { "ctrl-shift-n" };
pub const PREVIOUS_THREAD_KEYS: &str = "alt-up";
pub const NEXT_THREAD_KEYS: &str = "alt-down";
pub const PREVIOUS_UNREAD_KEYS: &str = "alt-shift-up";
pub const NEXT_UNREAD_KEYS: &str = "alt-shift-down";

/// Keys for the marks of note text.
const MARK_KEYS: [(&str, &str); 4] = if cfg!(target_os = "macos") {
    [("cmd-b", "**"), ("cmd-i", "*"), ("cmd-e", "`"), ("cmd-shift-x", "~~")]
} else {
    [("ctrl-b", "**"), ("ctrl-i", "*"), ("ctrl-e", "`"), ("ctrl-shift-x", "~~")]
};

/// Keys of the pages, from the first to the last.
pub const PAGE_KEYS: [&str; 6] = if cfg!(target_os = "macos") {
    ["cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6"]
} else {
    ["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6"]
};

pub(super) fn bind(cx: &mut App) {
    // The menu shows the first key of an action.
    #[cfg(target_os = "macos")]
    cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
    cx.bind_keys([
        KeyBinding::new(QUIT_KEYS, Quit, None),
        KeyBinding::new(LOCK_KEYS, Lock, None),
        KeyBinding::new("ctrl-l", Lock, None),
        KeyBinding::new(SHORTCUT_SHEET_KEYS, ToggleShortcutSheet, None),
        KeyBinding::new(QUICK_SWITCH_KEYS, ToggleQuickSwitch, None),
        KeyBinding::new(PREVIOUS_THREAD_KEYS, PreviousThread, None),
        KeyBinding::new(NEXT_THREAD_KEYS, NextThread, None),
        KeyBinding::new(PREVIOUS_UNREAD_KEYS, PreviousUnread, None),
        KeyBinding::new(NEXT_UNREAD_KEYS, NextUnread, None),
        KeyBinding::new(COPY_KEYS, CopySelection, None),
        KeyBinding::new(SEARCH_CHAT_KEYS, SearchChat, None),
        KeyBinding::new("ctrl-f", SearchChat, None),
        KeyBinding::new(PRIVACY_KEYS, ShowPrivacy, None),
        KeyBinding::new("ctrl-shift-p", ShowPrivacy, None),
        KeyBinding::new(TASK_CAPTURE_KEYS, ToggleTaskCapture, None),
        KeyBinding::new(DUPLICATE_TASK_KEYS, DuplicateTask, None),
        KeyBinding::new(NEW_KEYS, NewOnPage, None),
        KeyBinding::new(FIND_KEYS, FindOnPage, None),
        KeyBinding::new(SAVE_KEYS, SaveOnPage, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-s", SaveOnPage, None),
        KeyBinding::new(QUICK_NOTE_KEYS, QuickNote, None),
    ]);
    cx.bind_keys(SCREENSHOT_KEYS.map(|keys| KeyBinding::new(keys, TakeScreenshot, None)));
    cx.bind_keys(PASTE_KEYS.map(|keys| KeyBinding::new(keys, PasteFiles, Some("!Input"))));
    let new_line = Enter { secondary: false, shift: true };
    cx.bind_keys([KeyBinding::new("alt-enter", new_line, Some("Composer > Input"))]);
    let in_note = Some("NoteBlocks > Input");
    cx.bind_keys([KeyBinding::new(DUPLICATE_TASK_KEYS, DuplicateBlock, Some("NoteBlocks"))]);
    cx.bind_keys(MARK_KEYS.map(|(keys, mark)| KeyBinding::new(keys, MarkText(mark), in_note)));
    cx.bind_keys(
        [("alt-shift-up", -1), ("alt-shift-down", 1)].map(|(k, by)| KeyBinding::new(k, MoveBlock(by), in_note)),
    );
    cx.bind_keys([("shift-up", -1), ("shift-down", 1)].map(|(k, by)| KeyBinding::new(k, ExtendBlocks(by), in_note)));
    let pages = PAGE_KEYS.into_iter().zip(1..).filter_map(|(keys, digit)| Some((keys, page_for_digit(digit, true)?)));
    cx.bind_keys(pages.map(|(keys, page)| KeyBinding::new(keys, OpenPage(page), None)));
}
