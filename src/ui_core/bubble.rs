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

/// Send time of an incoming message, or time and delivery status of an outgoing one, with its
/// color. `latest`: no newer message was sent from here.
pub fn time_note<C: Copy>(msg: &ChatMessage, latest: bool, pal: &ThemePalette<C>) -> (String, C) {
    let time = &msg.time;
    let (text, color) = match msg.delivery {
        _ if !msg.is_outgoing => (time.clone(), pal.bubble_in_meta),
        DeliveryState::Pending => (format!("{time} · Đang gửi…"), pal.text_muted),
        DeliveryState::Failed => (format!("{time} · Lỗi gửi"), pal.danger_text),
        DeliveryState::DeliveryUnknown => (format!("{time} · Chưa rõ đã gửi"), pal.danger_text),
        DeliveryState::Read if latest => (format!("{time} · Đã xem"), pal.primary_text),
        _ if latest => (format!("{time} · Đã nhận"), pal.bubble_out_meta),
        _ => (time.clone(), pal.bubble_out_meta),
    };
    (with_edited_mark(msg, text), color)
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

/// Delivery status of an outgoing message in the words of a screen reader.
pub fn spoken_status(msg: &ChatMessage, latest: bool) -> Option<&'static str> {
    match msg.delivery {
        DeliveryState::Pending => Some("Đang gửi"),
        DeliveryState::Failed => Some("Lỗi gửi"),
        DeliveryState::DeliveryUnknown => Some("Chưa rõ đã gửi"),
        DeliveryState::Read if msg.is_outgoing && latest => Some("Đã xem"),
        _ if msg.is_outgoing && latest => Some("Đã nhận"),
        _ => None,
    }
}

/// What a screen reader says for a bubble.
pub fn spoken_label(msg: &ChatMessage, is_group: bool, thread_name: &str, status: Option<&str>) -> String {
    let sender = if is_group || thread_name.is_empty() { msg.sender.as_str() } else { thread_name };
    let text = truncate_chars(&msg.text, 300);
    super::a11y::accessible_bubble_label(sender, msg.is_outgoing, &msg.time, &text, status)
}

/// Whether a bubble shows its time. `continued`: the next message is from the same sender. `card`:
/// it holds more than text.
pub fn shows_time(msg: &ChatMessage, continued: bool, latest: bool, card: bool) -> bool {
    !msg.time.is_empty() && (!continued || latest || card || !msg.reactions.is_empty() || msg.is_starred)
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
