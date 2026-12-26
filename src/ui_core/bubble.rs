//! Shape of a chat bubble and the note with its time.

use super::message_kind::{is_zalo_file_or_video_message, is_zalo_photo_message};
use super::palette::ThemePalette;
use crate::chat::ChatMessage;
use crate::message_model::DeliveryState;
use crate::text_norm::truncate_chars;

/// macOS-style cluster corners: 18pt everywhere, with a tight 6pt corner on the sender's side at
/// the bubble foot, and at the head too when the bubble continues a cluster. Clockwise from the
/// top left.
pub fn cluster_corners(outgoing: bool, continues_cluster: bool) -> [u8; 4] {
    const R: u8 = 18;
    const TIGHT: u8 = 6;
    let head = if continues_cluster { TIGHT } else { R };
    if outgoing {
        [R, head, TIGHT, R]
    } else {
        [head, R, R, TIGHT]
    }
}

/// Widest bubble in a row of `row_w` points.
pub fn max_width(row_w: f32) -> f32 {
    let avail = (row_w - 8.0).max(140.0);
    (avail * 0.72).clamp(140.0, 520.0).min(avail)
}

/// What became of a message sent from here: a small mark after its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    Sending,
    /// The server has it. Whether it reached the other side is not known.
    Sent,
    Read,
    Failed,
    Unsure,
}

impl Receipt {
    /// Space between the time and the mark.
    pub const GAP: f32 = 4.0;
    /// Width of the lines of the mark.
    pub const STROKE: f32 = 1.5;
    pub const HEIGHT: f32 = 12.0;

    pub fn of(msg: &ChatMessage) -> Option<Self> {
        msg.is_outgoing.then_some(match msg.delivery {
            DeliveryState::Pending => Self::Sending,
            DeliveryState::Failed => Self::Failed,
            DeliveryState::DeliveryUnknown => Self::Unsure,
            DeliveryState::Read => Self::Read,
            DeliveryState::Unknown | DeliveryState::ServerAccepted | DeliveryState::Delivered => Self::Sent,
        })
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Sending => "Đang gửi",
            Self::Sent => "Đã gửi",
            Self::Read => "Đã xem",
            Self::Failed => "Lỗi gửi",
            Self::Unsure => "Chưa rõ đã gửi",
        }
    }

    pub fn width(self) -> f32 {
        match self {
            Self::Read => 18.0,
            Self::Sending | Self::Sent | Self::Failed | Self::Unsure => 13.0,
        }
    }

    /// Radius of the circle in the middle of the mark.
    pub fn ring(self) -> Option<f32> {
        matches!(self, Self::Sending | Self::Failed | Self::Unsure).then_some(5.0)
    }

    /// Lines of the mark, in points from its top left corner.
    pub fn lines(self) -> &'static [&'static [(f32, f32)]] {
        const TICK: &[(f32, f32)] = &[(1.5, 6.5), (4.5, 9.5), (11.0, 2.5)];
        match self {
            Self::Sending => &[&[(6.5, 3.3), (6.5, 6.3), (8.5, 7.3)]],
            Self::Sent => &[TICK],
            Self::Read => &[TICK, &[(7.4, 8.2), (8.7, 9.5), (15.8, 2.5)]],
            Self::Failed => &[&[(6.5, 3.2), (6.5, 6.6)], &[(6.5, 8.1), (6.5, 9.1)]],
            Self::Unsure => {
                &[&[(5.0, 4.6), (5.6, 3.5), (7.2, 3.4), (8.0, 4.5), (7.6, 5.6), (6.5, 6.8)], &[(6.5, 8.3), (6.5, 9.2)]]
            }
        }
    }

    /// Color inside a bubble.
    pub fn color<C: Copy>(self, pal: &ThemePalette<C>) -> C {
        match self {
            Self::Read => pal.bubble_out_read,
            Self::Failed | Self::Unsure => pal.danger_text,
            Self::Sending | Self::Sent => pal.bubble_out_meta,
        }
    }

    /// Color on the background of the conversation.
    pub fn color_outside<C: Copy>(self, pal: &ThemePalette<C>) -> C {
        match self {
            Self::Read => pal.primary_text,
            Self::Failed | Self::Unsure => pal.danger_text,
            Self::Sending | Self::Sent => pal.text_muted,
        }
    }

    /// Room the mark of `msg` takes beside its time.
    pub fn room(msg: &ChatMessage) -> f32 {
        Self::of(msg).map_or(0.0, |mark| Self::GAP + mark.width())
    }
}

/// Send time of a message, with its color.
pub fn time_note<C: Copy>(msg: &ChatMessage, pal: &ThemePalette<C>) -> (String, C) {
    let color = match Receipt::of(msg) {
        None => pal.bubble_in_meta,
        Some(Receipt::Failed | Receipt::Unsure) => pal.danger_text,
        Some(Receipt::Sending | Receipt::Sent | Receipt::Read) => pal.bubble_out_meta,
    };
    (with_edited_mark(msg, msg.time.clone()), color)
}

/// `text` about a message, saying so when the message was edited.
pub fn with_edited_mark(msg: &ChatMessage, text: String) -> String {
    if msg.edited {
        format!("{text} · (đã sửa)")
    } else {
        text
    }
}

/// Text size a bubble is measured with, a touch above [`super::type_scale::TextRole::Body`] so the
/// text never wraps earlier than measured.
pub const MEASURE_SIZE: f32 = 14.2;

/// Space kept between the message text and a time on the same row.
pub const TIME_GAP: f32 = 10.0;

/// How far below the last line of the text a time on the same row stands.
pub const TIME_DROP: f32 = 3.0;

/// What a screen reader says for a bubble.
pub fn spoken_label(msg: &ChatMessage, is_group: bool, thread_name: &str, status: Option<&str>) -> String {
    let sender = if is_group || thread_name.is_empty() { msg.sender.as_str() } else { thread_name };
    let text = truncate_chars(&msg.text, 300);
    super::a11y::accessible_bubble_label(sender, msg.is_outgoing, &msg.time, &text, status)
}

/// Whether a bubble shows its time. What was sent from here always does, to tell what became of
/// it. `continued`: the next message is from the same sender. `card`: it holds more than text.
pub fn shows_time(msg: &ChatMessage, continued: bool, card: bool) -> bool {
    !msg.time.is_empty() && (msg.is_outgoing || !continued || card || !msg.reactions.is_empty() || msg.is_starred)
}

/// Whether a message carries a picture, a file or a card, which stands farther from the next one.
pub fn has_card(msg: &ChatMessage) -> bool {
    msg.link_src.is_some()
        || msg.link_title.is_some()
        || msg.link_thumb.is_some()
        || msg.oa_card.is_some()
        || is_zalo_photo_message(msg)
        || is_zalo_file_or_video_message(msg)
}
