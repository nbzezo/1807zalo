//! Measures and wording of the corner popup for a new message. Every part has a fixed place that
//! follows from the height of its text, so the window is as high as what it shows.

use super::popup_state::IncomingPopupState;

pub const WINDOW_TITLE: &str = "1807zalo — Tin nhắn mới";
/// Gap between the popup and the edges of the free part of the screen.
pub const SCREEN_GAP: f32 = 14.0;

pub const CARD_W: f32 = 376.0;
pub const CARD_RADIUS: f32 = 12.0;
const PAD: f32 = 14.0;
pub const PAD_X: f32 = PAD;
pub const PAD_TOP: f32 = PAD;
/// Width of what spans the whole card inside its padding.
pub const INNER_W: f32 = CARD_W - 2.0 * PAD_X;
pub const AVATAR: f32 = 44.0;
pub const TEXT_X: f32 = PAD_X + AVATAR + 12.0;
pub const TEXT_W: f32 = CARD_W - TEXT_X - PAD_X;
/// The row with the name, which is as high as the close button in it.
pub const TITLE_TOP: f32 = PAD_TOP - 4.0;
pub const TITLE_H: f32 = CLOSE_SIDE;
pub const TEXT_TOP: f32 = TITLE_TOP + TITLE_H + 2.0;
/// Height of a row of the message.
pub const TEXT_LINE: f32 = 20.0;
/// Rows of the preview, and the height the whole text scrolls in.
pub const PREVIEW_ROWS: usize = 3;
const MAX_TEXT_H: f32 = 10.0 * TEXT_LINE;
/// Between the message and the word after it that shows the rest.
pub const TOGGLE_GAP: f32 = 5.0;
/// Between the parts below each other.
const PART_GAP: f32 = 12.0;
pub const STRIP_H: f32 = 36.0;
pub const FOOTER_H: f32 = 36.0;
pub const BUTTON_W: f32 = 84.0;
/// Side of the close button, and where it starts. The ring around it shows how long the popup stays.
pub const CLOSE_SIDE: f32 = 28.0;
pub const CLOSE_X: f32 = CARD_W - PAD_X - CLOSE_SIDE + 4.0;

/// Size of the popup that only counts messages.
pub const SIMPLE_SIZE: (f32, f32) = (244.0, 44.0);
pub const SIMPLE_RADIUS: f32 = 10.0;
/// Room beside and above what it says.
pub const SIMPLE_PAD: (f32, f32) = (12.0, 8.0);

pub const CLOSE_HINT: &str = "Đóng thông báo (Esc)";
pub const REPLY_NAME: &str = "Trả lời nhanh";
pub const SEND_HINT: &str = "Gửi (Enter)";
pub const REPLY_SENT: &str = "Đã gửi trả lời nhanh";

/// How long a popup stays that nobody touches, in milliseconds.
#[must_use]
pub const fn lasts_ms(simple: bool) -> u64 {
    if simple {
        5000
    } else {
        6500
    }
}

/// What the user asked for in a popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    Dismiss,
    Open,
    Send,
    ToggleExpanded,
    ShowWaiting,
}

/// Distance of the optional parts from the top of the card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardPlaces {
    pub text_h: f32,
    pub waiting: Option<f32>,
    pub footer: Option<f32>,
    pub height: f32,
}

impl CardPlaces {
    /// `rows`: rows of the message laid out in [`TEXT_W`].
    #[must_use]
    pub fn new(rows: usize, waiting: bool, interactive: bool) -> Self {
        let text_h = (rows as f32 * TEXT_LINE).min(MAX_TEXT_H);
        let mut y = (TEXT_TOP + text_h).max(PAD_TOP + AVATAR);
        let mut part = |there: bool, height: f32| {
            let top = there.then_some(y + PART_GAP);
            y = top.map_or(y, |top| top + height);
            top
        };
        let waiting = part(waiting, STRIP_H);
        let footer = part(interactive, FOOTER_H);
        Self { text_h, waiting, footer, height: y + PAD }
    }
}

/// Top left corner of a popup `size` large in the lower right corner of `area` (left, top, right,
/// bottom), which stays on the screen when it is too small.
#[must_use]
pub fn corner(area: (f32, f32, f32, f32), size: (f32, f32)) -> (f32, f32) {
    let (left, top, right, bottom) = area;
    let x = (right - size.0 - SCREEN_GAP).max(left + SCREEN_GAP);
    let y = (bottom - size.1 - SCREEN_GAP).max(top + SCREEN_GAP);
    (x, y)
}

/// Label of the button that shows the whole text or the preview again.
#[must_use]
pub fn toggle_label(expanded: bool) -> &'static str {
    if expanded {
        "Thu gọn"
    } else {
        "Xem thêm"
    }
}

/// What the empty reply box says.
#[must_use]
pub fn reply_hint(popup: &IncomingPopupState) -> &'static str {
    if popup.is_group && !popup.private {
        "Trả lời nhóm…"
    } else {
        "Trả lời…"
    }
}

/// Label of the one button of the card.
#[must_use]
pub fn button_label(popup: &IncomingPopupState) -> &'static str {
    if popup.has_draft() {
        "Gửi"
    } else if popup.can_reply() {
        "Mở chat"
    } else {
        "Mở 1807zalo"
    }
}

/// Letter on the avatar of somebody without a photo.
#[must_use]
pub fn avatar_letter(popup: &IncomingPopupState) -> String {
    popup.title.chars().find(|c| c.is_alphanumeric()).unwrap_or('Z').to_uppercase().to_string()
}
