//! What a shared place, and a message known only by its mark, show in a bubble.

use super::lucide;
use super::message_kind::strip_recall_prefix;
use super::message_text::without_recall_mark;
use crate::chat::ChatMessage;
use crate::location::{format_coords, map_preview_cache_key, LocationData};
use crate::message_model::MessageKind;

/// Zoom level and size in pixels of the map in a bubble.
pub const INLINE_MAP_ZOOM: u8 = 15;
pub const INLINE_MAP_SIZE: [u32; 2] = [300, 170];

/// Key the map of a place is kept under.
pub fn inline_map_key(place: &LocationData) -> String {
    let [width, height] = INLINE_MAP_SIZE;
    map_preview_cache_key(place.lat, place.lon, INLINE_MAP_ZOOM, width, height)
}

/// Width of the card of a place in a bubble that leaves `widest` for it.
pub fn location_width(widest: f32) -> f32 {
    widest.min(280.0).max(220.0_f32.min(widest))
}

/// Size of the map in a card.
pub fn inline_map_size(width: f32) -> [f32; 2] {
    let width = width.clamp(220.0, 300.0);
    [width, (width * 0.56).clamp(136.0, 172.0)]
}

/// Name of the place, and its address when that says more.
pub fn location_words(place: &LocationData) -> (&str, Option<&str>) {
    let title = place.label.as_deref().map(str::trim).filter(|text| !text.is_empty()).unwrap_or("Vị trí được chia sẻ");
    let address = place.address.as_deref().map(str::trim);
    (title, address.filter(|text| !text.is_empty() && *text != title))
}

/// What the sender wrote besides sharing the place.
pub fn text_beside_location<'a>(msg: &'a ChatMessage, place: &LocationData) -> Option<&'a str> {
    let text = without_recall_mark(&msg.text);
    let coords = format_coords(place.lat, place.lon);
    let own = [String::new(), "[Vị trí]".to_owned(), place.summary_text(), format!("Tọa độ ({coords})")];
    (!own.iter().any(|known| known == text.trim())).then_some(text)
}

/// Card of a message whose content is only known by the mark its text starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkCard {
    pub glyph: &'static str,
    pub title: &'static str,
    pub detail: String,
}

impl MarkCard {
    pub fn of(msg: &ChatMessage) -> Option<Self> {
        let text = strip_recall_prefix(msg.text.trim());
        let after = |mark: &str| text.strip_prefix(mark).map(|rest| rest.trim().to_owned());
        if let Some(detail) = after("[Vị trí]").or_else(|| (msg.kind == MessageKind::Location).then(|| text.to_owned()))
        {
            return Some(Self { glyph: lucide::MAP_PIN, title: "Vị trí đã chia sẻ", detail });
        }
        if let Some(detail) = after("[Album]") {
            return Some(Self { glyph: lucide::IMAGE, title: "Album ảnh", detail });
        }
        let detail = after("[Khảo sát]").or_else(|| after("[Bình chọn]"))?;
        Some(Self { glyph: lucide::VOTE, title: "Bình chọn nhóm", detail })
    }
}
