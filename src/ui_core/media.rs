//! Sizes, words and addresses of the photos, videos and files in a message. A size is a pair of
//! width and height in points.

use super::lucide;
use super::message_kind::{photo_primary_url, strip_recall_prefix, AttachmentKind};
use super::tokens::{fixed, Rgb};
use crate::app_core::textures::thumb_cache_key;
use crate::app_core::worker::target_decode_max_dim;
use crate::chat::{attachment_file_extension, is_safe_external_image_url, is_zalo_photo_cdn_url, ChatMessage};

/// Widest a single photo is drawn.
const PHOTO_MAX_WIDTH: f32 = 420.0;
/// Tallest a single photo is drawn.
const PHOTO_MAX_HEIGHT: f32 = 340.0;
/// Narrowest frame around a photo sent on its own, so it stays easy to click.
pub const PHOTO_MIN_FRAME_WIDTH: f32 = 140.0;
/// Narrowest bubble around a photo with a caption, so the caption stays readable.
pub const PHOTO_MIN_BUBBLE_WIDTH: f32 = 280.0;
/// Below this height the time label would hide too much of the photo, so it goes underneath.
const PHOTO_TIME_INSIDE_MIN_HEIGHT: f32 = 120.0;
/// Between the tiles of an album.
pub const ALBUM_GAP: f32 = 3.0;
/// What is said about a photo while it loads.
pub const PHOTO_LOADING: &str = "Đang tải hình ảnh...";

/// Full-size address the image viewer opens for a photo message (falls back to the thumbnail).
pub fn photo_open_target(msg: &ChatMessage, thumb_url: &str) -> String {
    if let Some(url) = &msg.backup_media_ref {
        return url.clone();
    }
    msg.link_url
        .as_deref()
        .filter(|u| !u.is_empty() && is_safe_external_image_url(u))
        .or(Some(thumb_url).filter(|u| is_safe_external_image_url(u)))
        .unwrap_or(thumb_url)
        .to_string()
}

/// Address of the photo to show: the thumbnail, or another copy once the one before did not load.
/// `exhausted` tells whether the picture with a cache key is given up.
pub fn photo_effective_url(msg: &ChatMessage, exhausted: impl Fn(&str) -> bool) -> Option<&str> {
    let original = msg.photo_original_url.as_deref().filter(|url| is_safe_external_image_url(url));
    let primary = photo_primary_url(msg).or(original)?;
    let mut current = primary;
    for candidate in [msg.link_url.as_deref(), original].into_iter().flatten() {
        if !exhausted(&thumb_cache_key(current)) {
            break;
        }
        if candidate != primary && (is_zalo_photo_cdn_url(candidate) || is_safe_external_image_url(candidate)) {
            current = candidate;
        }
    }
    Some(current)
}

/// Whether `text` is a file name or an address that a photo carries, not words about it.
fn names_a_photo(text: &str) -> bool {
    text.starts_with("http://")
        || text.starts_with("https://")
        || text.ends_with(".zdn.vn")
        || text.ends_with(".zadn.vn")
        || text.ends_with(".dlfl.vn")
        || text.contains("zpcloud")
        || text.contains("zpg-r")
        || text.contains("photo-stal")
}

/// Name of a photo in the viewer and when it is saved.
pub fn photo_title(msg: &ChatMessage) -> &str {
    msg.link_title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty() && !names_a_photo(title) && !title.contains("photo-zmp"))
        .unwrap_or("Hình ảnh")
}

/// What the sender wrote about a photo.
pub fn photo_caption(msg: &ChatMessage) -> Option<&str> {
    const FILE_ENDS: [&str; 8] = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".jfif", ".tiff"];
    let written = |text: &&str| {
        let lower = text.to_ascii_lowercase();
        !text.is_empty()
            && *text != "[Hình ảnh]"
            && !FILE_ENDS.iter().any(|end| lower.ends_with(end))
            && !names_a_photo(text)
            && Some(*text) != msg.link_src.as_deref()
    };
    let text = strip_recall_prefix(&msg.text);
    let text = text.strip_prefix("[Hình ảnh]").map_or(text, str::trim);
    msg.link_desc.as_deref().map(str::trim).filter(written).or(Some(text).filter(written))
}

/// The text of `msg` as its sender wrote it, in which its tags have their places: without the marks
/// that are added when it is stored.
pub fn written_text(msg: &ChatMessage) -> &str {
    let text = strip_recall_prefix(&msg.text);
    text.strip_prefix("[Hình ảnh]").map_or(text, str::trim_start)
}

/// The text of `msg` that its photo caption is part of, in which its tags have their places.
pub fn caption_source<'a>(msg: &'a ChatMessage, caption: &'a str) -> &'a str {
    let whole = written_text(msg);
    if whole.contains(caption) {
        whole
    } else {
        caption
    }
}

/// On-screen size of a single photo whose source is `src` pixels: at most 420 pt wide (never
/// past `max_width`) and 340 pt tall, never upscaled and always in the source's own shape.
/// [`photo_frame_size`] gives small or very narrow photos a box that is easy to click.
pub fn photo_display_size(src: [f32; 2], max_width: f32) -> [f32; 2] {
    let max_w = max_width.clamp(1.0, PHOTO_MAX_WIDTH.max(1.0));
    let [w, h] = src.map(|side| side.max(1.0));
    let scale = (max_w / w).min(PHOTO_MAX_HEIGHT / h).min(1.0);
    [(w * scale).ceil().min(max_w), (h * scale).ceil().min(PHOTO_MAX_HEIGHT)]
}

/// Box a photo drawn at `image` size is centred in. It is larger than the photo only when the
/// photo is narrower than `min_width` or too short to click; the photo is never stretched.
pub fn photo_frame_size([w, h]: [f32; 2], min_width: f32, max_width: f32) -> [f32; 2] {
    let min_h = if w >= PHOTO_MIN_FRAME_WIDTH { 48.0 } else { 90.0 };
    [w.max(min_width.min(max_width)), h.max(min_h)]
}

pub fn photo_time_fits_inside([w, h]: [f32; 2]) -> bool {
    h >= PHOTO_TIME_INSIDE_MIN_HEIGHT && w >= 84.0
}

/// Size of the box of a photo that is still loading and whose size is not known.
pub fn photo_placeholder_size(min_width: f32, max_width: f32) -> [f32; 2] {
    let width = max_width.min(280.0).max(110.0_f32.min(max_width));
    [width.max(min_width).min(max_width), 150.0]
}

/// Width of the box that tells a photo has expired.
pub fn photo_expired_width(max_width: f32) -> f32 {
    max_width.min(260.0).max(110.0_f32.min(max_width))
}

/// Larger version of a photo to download when the `have` pixels on screen are fewer than the
/// `need` pixels it covers. `None` when `have` is enough, or nothing larger is known. `need` is
/// capped at the size previews are decoded to, which no download could exceed.
pub fn sharper_photo_url<'a>(
    msg: &'a ChatMessage,
    shown_url: &str,
    have: [usize; 2],
    need: [f32; 2],
    exhausted: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    let decode_cap = target_decode_max_dim("thumb_") as f32;
    let shrink = (decode_cap / need[0].max(need[1]).max(1.0)).min(1.0);
    let enough = (0..2).all(|side| have[side] as f32 >= need[side] * shrink * 0.95);
    let nothing_larger =
        msg.media_size.is_some_and(|[w, h]| w > 0 && h > 0 && w as usize <= have[0] && h as usize <= have[1]);
    if enough || nothing_larger || msg.backup_media_ref.is_some() {
        return None;
    }
    let shown_key = thumb_cache_key(shown_url);
    [msg.link_url.as_deref(), msg.photo_original_url.as_deref()]
        .into_iter()
        .flatten()
        .filter(|url| is_safe_external_image_url(url))
        .find(|url| {
            let key = thumb_cache_key(url);
            key != shown_key && !exhausted(&key)
        })
}

/// Whether two sizes have the same shape, up to rounding.
fn same_shape(a: [f32; 2], b: [f32; 2]) -> bool {
    ((a[0] / a[1]) / (b[0] / b[1]) - 1.0).abs() <= 0.03
}

/// Whether a picture of `other` pixels is the photo of `have` pixels in more detail. An expired
/// link answers with a picture that is no larger or has another shape.
pub fn is_sharper(other: [usize; 2], have: [usize; 2]) -> bool {
    other[0] > have[0] && other[1] > have[1] && same_shape(other.map(|v| v as f32), have.map(|v| v as f32))
}

/// Source size to lay out a single photo or video with. The sender's declared size wins, so the
/// loading placeholder and the loaded thumbnail take the same space. Once the thumbnail (`texture`
/// pixels) is loaded, the declared size is kept only if its aspect ratio matches the thumbnail's,
/// so a wrong or rotated declaration never stretches the image. `None` when neither is known.
pub fn media_source_size(msg: &ChatMessage, texture: Option<[usize; 2]>) -> Option<[f32; 2]> {
    let declared = msg.media_size.map(|size| size.map(|v| v as f32));
    let texture = texture.map(|size| size.map(|v| v as f32));
    let known = |size: &[f32; 2]| size[0] > 0.0 && size[1] > 0.0;
    match (declared.filter(known), texture.filter(known)) {
        (Some(d), Some(t)) if !same_shape(d, t) => Some(t),
        (Some(d), _) => Some(d),
        (None, t) => t,
    }
}

/// Width of an album grid: up to 360 pt, never wider than the bubble's text area.
fn album_grid_width(max_width: f32) -> f32 {
    max_width.min(360.0).floor()
}

/// Columns of an album grid: pairs and quads read best two-wide, everything else three-wide.
pub fn album_columns(count: usize) -> usize {
    match count {
        0..=2 | 4 => 2,
        _ => 3,
    }
}

/// Side of the square tiles of an album.
pub fn album_tile(count: usize, max_width: f32) -> f32 {
    let columns = album_columns(count) as f32;
    ((album_grid_width(max_width) - ALBUM_GAP * (columns - 1.0)) / columns).floor()
}

/// Exact width of an album grid: its tiles and the gaps between them.
pub fn album_rendered_width(count: usize, max_width: f32) -> f32 {
    let filled = count.min(album_columns(count)) as f32;
    (album_tile(count, max_width) * filled + ALBUM_GAP * (filled - 1.0).max(0.0)).min(album_grid_width(max_width))
}

/// Photos of an album in the order the sender chose.
pub fn album_order<T>(photos: &mut [T], message: impl Fn(&T) -> &ChatMessage) {
    photos.sort_by_key(|photo| message(photo).media_group.as_ref().map_or(0, |group| group.index));
}

/// Side of the round button that saves a photo or video, over its corner.
pub fn save_button_size([w, h]: [f32; 2]) -> f32 {
    (w.min(h) * 0.4).clamp(18.0, 30.0)
}

/// Size of a video's picture whose source is `tw` by `th` pixels.
pub fn compute_video_thumb_size(tw: usize, th: usize, max_text_width: f32) -> (f32, f32) {
    let tw_f = (tw.max(1)) as f32;
    let th_f = (th.max(1)) as f32;
    let (max_w, max_h, min_w, min_h) =
        if th_f > tw_f { (220.0_f32, 260.0_f32, 140.0_f32, 160.0_f32) } else { (280.0, 180.0, 160.0, 100.0) };
    let max_w = max_text_width.max(1.0).min(max_w);
    let scale = (max_w / tw_f).min(max_h / th_f);
    let w = (tw_f * scale).clamp(min_w.min(max_w), max_w).ceil();
    let h = (th_f * scale).clamp(min_h, max_h).ceil();
    (w, h)
}

/// Size of an image file's preview: a fixed 4:3 box, since files carry no image size.
pub fn image_file_preview_size(max_text_width: f32) -> (f32, f32) {
    compute_video_thumb_size(4, 3, max_text_width)
}

/// Icon and words for a kind of attachment.
pub fn attachment_kind_label(kind: AttachmentKind) -> (&'static str, &'static str) {
    match kind {
        AttachmentKind::Image => (lucide::IMAGE, "Hình ảnh"),
        AttachmentKind::Video => (lucide::FILM, "Video"),
        AttachmentKind::Voice => (lucide::MIC, "Tin nhắn thoại"),
        AttachmentKind::Audio => (lucide::MIC, "Âm thanh"),
        AttachmentKind::Pdf => (lucide::FILE_TEXT, "Tài liệu PDF"),
        AttachmentKind::Word => (lucide::FILE_TEXT, "Tài liệu Word"),
        AttachmentKind::Excel => (lucide::FILE_TEXT, "Bảng tính Excel"),
        AttachmentKind::PowerPoint => (lucide::FILE_TEXT, "Bài thuyết trình"),
        AttachmentKind::Archive => (lucide::FILE_TEXT, "Tập tin nén"),
        AttachmentKind::Text => (lucide::FILE_TEXT, "Tập tin văn bản"),
        AttachmentKind::GenericFile => (lucide::PAPERCLIP, "Tập tin"),
    }
}

/// Color of a file type; the others take the accent color.
pub fn attachment_color(kind: AttachmentKind) -> Option<Rgb> {
    match kind {
        AttachmentKind::Pdf => Some(fixed::ATTACH_PDF),
        AttachmentKind::Word => Some(fixed::ATTACH_WORD),
        AttachmentKind::Excel => Some(fixed::ATTACH_EXCEL),
        AttachmentKind::PowerPoint => Some(fixed::ATTACH_POWERPOINT),
        AttachmentKind::Archive => Some(fixed::ATTACH_ARCHIVE),
        _ => None,
    }
}

/// Kind of a file and its extension, unless the kind already names it.
pub fn attachment_meta(kind: AttachmentKind, file_name: &str) -> String {
    let (_, label) = attachment_kind_label(kind);
    let ext = attachment_file_extension(file_name).to_ascii_uppercase();
    if ext.is_empty() || label.to_ascii_uppercase().contains(&ext) {
        label.to_owned()
    } else if kind == AttachmentKind::PowerPoint {
        format!("{label} {ext}")
    } else {
        format!("{label} · {ext}")
    }
}

/// Extensions supported by the in-app universal previewer (`doc_preview::is_previewable_ext`).
pub fn previewable_ext(file_name: &str) -> bool {
    crate::doc_preview::is_previewable_ext(&attachment_file_extension(file_name))
}

/// Address that leads to a picture, not to the server's download page.
fn is_direct(url: &str) -> bool {
    !url.is_empty() && !url.to_ascii_lowercase().contains("/renewmedia")
}

/// Address of the picture of an image sent as a file.
pub fn image_file_url(msg: &ChatMessage) -> Option<&str> {
    [msg.link_thumb.as_deref(), msg.link_url.as_deref()].into_iter().flatten().find(|url| is_direct(url))
}

/// Address of the picture that came with a video.
pub fn video_thumb_url(msg: &ChatMessage) -> Option<&str> {
    let sent = msg.link_thumb.as_deref();
    let sent = sent.filter(|url| is_direct(url) && (url.starts_with("http://") || url.starts_with("https://")));
    sent.or_else(|| msg.link_url.as_deref().filter(|url| !url.is_empty() && is_zalo_photo_cdn_url(url)))
}

/// Cache key of a frame taken from the video at `url`.
pub fn video_thumb_key(url: &str) -> String {
    format!("vid_{}", crate::crypto::md5_hex(url))
}

/// Title of a video; a long code name says nothing.
pub fn video_title<'a>(msg: &'a ChatMessage, file_name: &'a str) -> &'a str {
    let title = msg.link_title.as_deref().filter(|title| !title.is_empty()).unwrap_or(file_name);
    if title.len() > 20 && !title.contains(' ') && !title.contains('.') {
        "Video"
    } else {
        title
    }
}

/// Width of the sound wave of a voice message.
pub fn voice_wave_width(max_width: f32) -> f32 {
    (max_width - 52.0).clamp(56.0, 148.0)
}

/// Heights of the bars of a sound wave, one every 5 points. They stand for no real sound, and are
/// always the same for a message.
pub fn voice_bars(msg_id: &str, width: f32) -> Vec<f32> {
    let count = ((width / 5.0) as usize).clamp(8, 24);
    let mut seed = msg_id.bytes().fold(0x9E37_79B9_7F4A_7C15_u64, |acc, b| acc.rotate_left(5) ^ u64::from(b));
    let bar = |_| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let loud = 0.25 + ((seed >> 48) as f32 / 65535.0) * 0.72;
        (14.0 * loud).max(3.5)
    };
    (0..count).map(bar).collect()
}

/// Length of a voice message as "mm:ss"; an unknown one is "--:--", never a made-up value.
pub fn voice_duration(msg: &ChatMessage) -> String {
    let source = msg.history_source.as_ref();
    let source = source.map(|v| v.pointer("/meta/attachsList/0").unwrap_or(v));
    match source.and_then(crate::chat::voice_duration_secs_from_value) {
        Some(s) => format!("{:02}:{:02}", s / 60, s % 60),
        None => "--:--".to_owned(),
    }
}

/// Disc in the middle of a video, which tells what a click on it does.
pub const VIDEO_DISC: f32 = 50.0;
/// How far the middle of the words on a video is below the middle of the disc.
pub const VIDEO_WORDS_DROP: f32 = 43.0;
/// Room the words take below the disc.
pub const VIDEO_WORDS_ROOM: f32 = 30.0;

/// Whether the picture of a video has room for words below the disc.
pub fn shows_video_words((width, height): (f32, f32)) -> bool {
    width >= 150.0 && height >= VIDEO_DISC + VIDEO_WORDS_ROOM + 16.0
}

/// Short kind badge for a file name: "DOC", "XLS", "PDF", "ẢNH" or the extension itself.
pub fn file_kind(name: &str, is_image: bool) -> String {
    if is_image {
        return "ẢNH".into();
    }
    let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "doc" | "docx" | "odt" | "rtf" => "DOC".into(),
        "xls" | "xlsx" | "ods" | "csv" => "XLS".into(),
        "ppt" | "pptx" | "odp" => "PPT".into(),
        "pdf" => "PDF".into(),
        "zip" | "rar" | "7z" => "ZIP".into(),
        "" => "TỆP".into(),
        other => other.chars().take(4).collect::<String>().to_uppercase(),
    }
}
