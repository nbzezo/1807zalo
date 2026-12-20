//! How a "Tin đã lưu" entry is shown, including one whose original message was deleted.

use crate::store::SavedItem;

/// Shown instead of the text when the saved message's conversation was deleted.
pub const ORIGINAL_DELETED_TEXT: &str = "Tin gốc đã bị xoá";

/// Display of one saved item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedView {
    /// Text to show (the message, cut to 140 characters, or [`ORIGINAL_DELETED_TEXT`]).
    pub body: String,
    /// Show the body as secondary text.
    pub body_muted: bool,
    /// Whether "jump to message" makes sense.
    pub can_jump: bool,
}

/// Build the display of `item`.
#[must_use]
pub fn view(item: &SavedItem) -> SavedView {
    if item.original_deleted {
        return SavedView { body: ORIGINAL_DELETED_TEXT.to_string(), body_muted: true, can_jump: false };
    }
    let body = if item.text.chars().count() > 140 {
        format!("{}…", item.text.chars().take(140).collect::<String>())
    } else {
        item.text.clone()
    };
    SavedView { body, body_muted: false, can_jump: true }
}
