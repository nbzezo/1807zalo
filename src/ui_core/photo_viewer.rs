//! Rules of the photo viewer: which photos it steps through, and how far one is zoomed and moved.

use super::media::photo_open_target;
use super::message_kind::{is_zalo_photo_message, photo_primary_url};
use super::scroll_motion::DEFAULT_WHEEL_SPEED;
use crate::app_core::textures::thumb_cache_key;
use crate::chat::{is_safe_external_image_url, is_zalo_photo_cdn_url, ChatMessage, VANISH_EXPIRED_TEXT};

/// Height of the bar with the name and the buttons.
pub const TOOLBAR_HEIGHT: f32 = 46.0;
/// Strip of small photos at the bottom, and one photo in it.
pub const STRIP_HEIGHT: f32 = 72.0;
pub const STRIP_CELL: f32 = 52.0;
pub const STRIP_GAP: f32 = 6.0;
/// Small photos on each side of the one shown.
const STRIP_SIDE: usize = 5;

pub const LEAST_ZOOM: f32 = 0.25;
pub const MOST_ZOOM: f32 = 8.0;
/// How much larger one notch of the wheel makes the photo, and how far a notch scrolls in points at
/// the usual speed.
const WHEEL_ZOOM: f32 = 2.0;
pub const WHEEL_NOTCH: f32 = 40.0 * DEFAULT_WHEEL_SPEED;

/// One photo the viewer can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryPhoto {
    /// Key of the small copy in the picture cache.
    pub tex_key: String,
    /// Its address; empty when it is not loaded from one.
    pub thumb_url: String,
    pub full_url: String,
    pub title: String,
    pub sender: String,
    pub time: String,
}

impl GalleryPhoto {
    /// Whether the picture has no address: it is only there under its key, as those of notes are.
    pub fn is_loaded_only(&self) -> bool {
        self.thumb_url.is_empty() && self.full_url.is_empty()
    }

    /// Photo of a message.
    pub fn of(msg: &ChatMessage) -> Option<Self> {
        let thumb = photo_primary_url(msg)?;
        Some(Self {
            tex_key: thumb_cache_key(thumb),
            thumb_url: thumb.to_owned(),
            full_url: photo_open_target(msg, thumb),
            title: msg.link_title.clone().unwrap_or_else(|| "Hình ảnh".to_owned()),
            sender: if msg.is_outgoing { "Bạn".to_owned() } else { msg.sender.clone() },
            time: msg.time.clone(),
        })
    }
}

/// Address of a picture and not of a page.
pub fn is_picture(url: &str) -> bool {
    let lower = url.to_lowercase();
    let on_web = lower.starts_with("http://") || lower.starts_with("https://");
    !url.is_empty() && (is_zalo_photo_cdn_url(url) || is_safe_external_image_url(url) || !on_web)
}

/// Title of a photo without the icon and the size that come with some titles.
pub fn clean_name(title: &str) -> &str {
    let title = title.trim().trim_start_matches(super::lucide::IMAGE).trim();
    let size = title.rfind(" (").filter(|at| ["×", "KB", "MB"].iter().any(|mark| title[*at..].contains(mark)));
    match size.map_or(title, |at| title[..at].trim()) {
        "" => "Hình ảnh đính kèm",
        name => name,
    }
}

/// Who sent a photo and when, and how large it is.
pub fn details(sender: &str, time: &str, pixels: Option<[usize; 2]>) -> String {
    let size = pixels.map(|[width, height]| format!(" · {width}×{height} px")).unwrap_or_default();
    if time.is_empty() {
        return format!("{sender}{size}");
    }
    format!("Gửi bởi {sender} lúc {time}{size}")
}

/// Photos of a conversation, oldest first.
pub fn photos_of(messages: &[ChatMessage]) -> Vec<GalleryPhoto> {
    let shown = messages.iter().filter(|msg| msg.text.trim() != VANISH_EXPIRED_TEXT && is_zalo_photo_message(msg));
    shown.filter_map(GalleryPhoto::of).collect()
}

/// Places of the small photos shown while the photo at `at` of `count` is open.
pub fn strip(at: usize, count: usize) -> std::ops::Range<usize> {
    if count < 2 {
        return 0..0;
    }
    let shown = STRIP_SIDE * 2 + 1;
    let start = at.saturating_sub(STRIP_SIDE).min(count.saturating_sub(shown));
    start..(start + shown).min(count)
}

/// Size a photo has at 100%, on a stage of the given size.
pub fn fitted_size(pixels: Option<[usize; 2]>, stage: (f32, f32)) -> (f32, f32) {
    let most = ((stage.0 - 48.0).max(160.0), (stage.1 - 36.0).max(120.0));
    let Some([width, height]) = pixels.map(|edges| edges.map(|edge| edge.max(1) as f32)) else {
        return (most.0.min(340.0), most.1.min(220.0));
    };
    let scale = (most.0 / width).min(most.1 / height).min(1.5);
    (width * scale, height * scale)
}

/// How a photo lies on the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placing {
    pub zoom: f32,
    /// How far its center is from the middle of the stage.
    pub pan: (f32, f32),
}

impl Default for Placing {
    fn default() -> Self {
        Self { zoom: 1.0, pan: (0.0, 0.0) }
    }
}

impl Placing {
    /// The wheel moved by `points`, with the pointer at `at` from the middle of the stage. What is
    /// under the pointer stays there.
    pub fn wheel(&mut self, points: f32, at: Option<(f32, f32)>) {
        let before = self.zoom;
        self.zoom = (before * WHEEL_ZOOM.powf(points / WHEEL_NOTCH)).clamp(LEAST_ZOOM, MOST_ZOOM);
        if let Some(at) = at {
            let grown = self.zoom / before - 1.0;
            self.pan.0 -= (at.0 - self.pan.0) * grown;
            self.pan.1 -= (at.1 - self.pan.1) * grown;
        }
    }

    pub fn larger(&mut self) {
        self.zoom = (self.zoom + 0.25).min(MOST_ZOOM);
    }

    pub fn smaller(&mut self) {
        self.zoom = (self.zoom - 0.25).max(LEAST_ZOOM);
        if self.zoom <= 1.0 {
            self.pan = (0.0, 0.0);
        }
    }

    /// A double click: twice as large, or back.
    pub fn toggle(&mut self) {
        let grows = (self.zoom - 1.0).abs() < 0.05;
        *self = if grows { Self { zoom: 2.0, ..*self } } else { Self::default() };
    }

    /// Size of the photo, whose size at 100% is `base`.
    pub fn size(&self, base: (f32, f32)) -> (f32, f32) {
        ((base.0 * self.zoom).max(48.0), (base.1 * self.zoom).max(48.0))
    }

    /// How far the photo can be moved each way.
    pub fn reach(&self, base: (f32, f32), stage: (f32, f32)) -> (f32, f32) {
        let size = self.size(base);
        (((size.0 - stage.0 + 40.0) * 0.5).max(0.0), ((size.1 - stage.1 + 40.0) * 0.5).max(0.0))
    }

    /// Keep the photo within reach.
    pub fn hold(&mut self, reach: (f32, f32)) {
        self.pan = (self.pan.0.max(-reach.0).min(reach.0), self.pan.1.max(-reach.1).min(reach.1));
    }
}
