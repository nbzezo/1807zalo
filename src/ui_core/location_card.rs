//! What a shared place, and a message known only by its mark, show in a bubble.

use super::lucide;
use super::message_kind::strip_recall_prefix;
use super::message_text::without_recall_mark;
use crate::chat::ChatMessage;
use crate::location::{format_coords, map_preview_cache_key, LocationData};
use crate::message_model::MessageKind;

/// Zoom level and size in pixels of the map in a bubble.
pub const INLINE_MAP_ZOOM: u8 = 15;
pub const INLINE_MAP_SIZE: [u32; 2] = [320, 180];

/// Key the map of a place is kept under.
pub fn inline_map_key(place: &LocationData) -> String {
    let [width, height] = INLINE_MAP_SIZE;
    map_preview_cache_key(place.lat, place.lon, INLINE_MAP_ZOOM, width, height)
}

/// Width of a bubble with a place where the conversation has room for it, and the least width.
const CARD: f32 = 320.0;
const LEAST_CARD: f32 = 244.0;

/// Width of the words about a place in a bubble that leaves `widest` for them and has `pad` on each side.
pub fn location_width(widest: f32, pad: f32) -> f32 {
    widest.min(CARD - 2.0 * pad)
}

/// Size of the map in a bubble that is `width` wide.
pub fn inline_map_size(width: f32) -> [f32; 2] {
    let width = width.max(LEAST_CARD);
    [width, (width * 0.5625).round()]
}

/// Where to cut an address: before its last three parts, which name the ward, the city and the
/// country, or after its first part when it is short.
fn cut_address(address: &str) -> (&str, Option<&str>) {
    let commas: Vec<usize> = address.match_indices(',').map(|(at, _)| at).collect();
    let cut = if commas.len() >= 3 { commas.get(commas.len() - 3) } else { commas.first() };
    let Some((first, rest)) = cut.and_then(|at| address.split_at_checked(*at)) else { return (address, None) };
    let (first, rest) = (first.trim(), rest.trim_start_matches(',').trim());
    if first.is_empty() || rest.is_empty() {
        return (address, None);
    }
    (first, Some(rest))
}

/// Name of the place, and the rest of its address.
pub fn location_words(place: &LocationData) -> (&str, Option<&str>) {
    let written = |text: &'_ Option<String>| text.as_deref().map(str::trim).is_some_and(|text| !text.is_empty());
    let label = place.label.as_deref().filter(|_| written(&place.label)).map(str::trim);
    let address = place.address.as_deref().filter(|_| written(&place.address)).map(str::trim);
    match (label, address) {
        (Some(label), Some(address)) if label != address => (label, Some(address)),
        (Some(text), _) | (None, Some(text)) => cut_address(text),
        (None, None) => ("Vị trí được chia sẻ", None),
    }
}

/// What the sender wrote besides sharing the place.
pub fn text_beside_location<'a>(msg: &'a ChatMessage, place: &LocationData) -> Option<&'a str> {
    let text = without_recall_mark(&msg.text);
    let coords = format_coords(place.lat, place.lon);
    let own = [String::new(), "[Vị trí]".to_owned(), place.summary_text(), format!("Tọa độ ({coords})")];
    let named = |name: &Option<String>| name.as_deref().is_some_and(|name| name.trim() == text.trim());
    let known = own.iter().any(|known| known == text.trim()) || named(&place.label) || named(&place.address);
    (!known).then_some(text)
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
