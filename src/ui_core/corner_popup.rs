//! Measures and wording of the corner popup for a new message. Every part has a fixed place that
//! follows from the height of its text, so the window is as high as what it shows.

use super::popup_state::IncomingPopupState;

pub const WINDOW_TITLE: &str = "1807zalo — Tin nhắn mới";
/// Gap between the popup and the edges of the free part of the screen.
pub const SCREEN_GAP: f32 = 14.0;

pub const CARD_W: f32 = 376.0;
pub const CARD_RADIUS: f32 = 12.0;
pub const PAD_X: f32 = 14.0;
pub const PAD_TOP: f32 = 12.0;
const PAD_BOTTOM: f32 = 14.0;
/// Width of what spans the whole card inside its padding.
pub const INNER_W: f32 = CARD_W - 2.0 * PAD_X;
pub const AVATAR: f32 = 42.0;
pub const TEXT_X: f32 = PAD_X + AVATAR + 12.0;
pub const TEXT_W: f32 = CARD_W - TEXT_X - PAD_X;
pub const TITLE_H: f32 = 20.0;
pub const TEXT_TOP: f32 = PAD_TOP + TITLE_H + 2.0;
/// Rows of the preview, and the height the whole text scrolls in.
pub const PREVIEW_ROWS: usize = 2;
const MAX_TEXT_H: f32 = 204.0;
pub const TOGGLE_H: f32 = 24.0;
pub const STRIP_H: f32 = 28.0;
pub const FOOTER_H: f32 = 32.0;
pub const BUTTON_W: f32 = 76.0;
/// Side of the close button, and where it starts.
pub const CLOSE_SIDE: f32 = 24.0;
pub const CLOSE_X: f32 = CARD_W - PAD_X - 19.0;
pub const CLOSE_Y: f32 = PAD_TOP - 2.0;
/// The line that shows how long the popup stays.
pub const COUNTDOWN_H: f32 = 2.0;
pub const COUNTDOWN_FROM_BOTTOM: f32 = 6.0;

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
    pub toggle: Option<f32>,
    pub waiting: Option<f32>,
    pub footer: Option<f32>,
    pub height: f32,
}

impl CardPlaces {
    /// `text_h`: height of the text laid out in [`TEXT_W`].
    #[must_use]
    pub fn new(text_h: f32, expandable: bool, waiting: bool, interactive: bool) -> Self {
        let text_h = text_h.min(MAX_TEXT_H).ceil();
        let mut y = TEXT_TOP + text_h;
        let mut part = |there: bool, gap: f32, height: f32, least: f32| {
            let top = there.then_some(y + gap);
            y = top.map_or(y, |top| top + height).max(least);
            top
        };
        let toggle = part(expandable, 0.0, TOGGLE_H, PAD_TOP + AVATAR);
        let waiting = part(waiting, 8.0, STRIP_H, 0.0);
        let footer = part(interactive, 10.0, FOOTER_H, 0.0);
        Self { text_h, toggle, waiting, footer, height: y + PAD_BOTTOM }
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
pub fn reply_hint(popup: &IncomingPopupState) -> String {
    if popup.private {
        "Trả lời nhanh…".to_string()
    } else if popup.is_group {
        "Trả lời nhóm…".to_string()
    } else {
        format!("Trả lời {}…", crate::text_norm::nfc(&popup.title))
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
