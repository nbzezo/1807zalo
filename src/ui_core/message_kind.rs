//! What a message shows: photo, file, sticker or plain text.

use crate::app_core::ami_stickers::AMI_FAT_CAT_CATE_ID;
use crate::chat::ChatMessage;
use crate::group_events::{notice_kind, NoticeKind};
use crate::ui_core::lucide;

/// The icon before a line that tells what happened in the conversation.
pub fn notice_icon(msg: &ChatMessage) -> &'static str {
    match notice_kind(&msg.id) {
        NoticeKind::Joined => lucide::USER_PLUS,
        NoticeKind::Left => lucide::USER_MINUS,
        NoticeKind::Renamed => lucide::PENCIL,
        NoticeKind::Friend => lucide::HANDSHAKE,
        NoticeKind::Other => lucide::INFO,
    }
}

pub fn strip_recall_prefix(s: &str) -> &str {
    let trimmed = s.trim();
    trimmed.strip_prefix("[Đã thu hồi]").map(str::trim).unwrap_or(trimmed)
}

pub fn is_sticker_message(msg: &ChatMessage) -> Option<(u64, u64)> {
    if let Some(sid) = msg.sticker_id {
        if sid > 0 {
            return Some((sid, msg.sticker_cate_id.unwrap_or(0)));
        }
    }
    let check_ami = |s: &str| -> Option<(u64, u64)> {
        let pos = s.find("ami_fat_cat_")?;
        let num_str = s.get(pos + 12..pos + 14)?;
        let idx = num_str.parse::<u64>().ok()?;
        if (1..=15).contains(&idx) {
            Some((999000 + idx, AMI_FAT_CAT_CATE_ID))
        } else {
            None
        }
    };
    if let Some(hit) = check_ami(&msg.text)
        .or_else(|| msg.link_desc.as_deref().and_then(check_ami))
        .or_else(|| msg.link_title.as_deref().and_then(check_ami))
        .or_else(|| msg.link_url.as_deref().and_then(check_ami))
        .or_else(|| msg.link_thumb.as_deref().and_then(check_ami))
    {
        return Some(hit);
    }
    if strip_recall_prefix(&msg.text) == "[Nhãn dán]" {
        return Some((18009, 10130));
    }
    None
}

/// Classified attachment kind for the file/video/voice/doc bubble (#74 follow-up).
/// Pure filename + `link_src`/text-prefix heuristics; unknown extensions stay `GenericFile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Image,
    Video,
    Voice,
    Audio,
    Pdf,
    Word,
    Excel,
    PowerPoint,
    Archive,
    Text,
    GenericFile,
}

pub fn classify_attachment(msg: &ChatMessage) -> Option<AttachmentKind> {
    if !is_zalo_file_or_video_message(msg) {
        return None;
    }
    let trimmed = strip_recall_prefix(&msg.text);
    let is_video = msg.kind == crate::message_model::MessageKind::Video
        || msg.link_src.as_deref() == Some("Video Zalo")
        || trimmed.starts_with("[Video]")
        || msg.link_url.as_deref().is_some_and(|u| {
            let l = u.to_ascii_lowercase();
            l.contains("video") || l.contains(".dlmd.me")
        });
    if is_video {
        return Some(AttachmentKind::Video);
    }
    if msg.kind == crate::message_model::MessageKind::Voice || trimmed.starts_with("[Tin nhắn thoại]") {
        return Some(AttachmentKind::Voice);
    }
    let name = crate::chat::resolve_attachment_file_name(
        msg.link_title.as_deref(),
        trimmed,
        msg.link_url.as_deref().unwrap_or_default(),
    );
    let ext = crate::chat::attachment_file_extension(&name);
    if ext.is_empty() {
        return Some(AttachmentKind::GenericFile);
    }
    if crate::chat::is_video_file_extension(&ext) {
        return Some(AttachmentKind::Video);
    }
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "jfif" | "tif" | "tiff" | "tga" | "qoi" | "pnm"
        | "avif" | "heic" | "heif" | "jxl" => AttachmentKind::Image,
        "amr" | "awb" | "opus" => AttachmentKind::Voice,
        "mp3" | "m4a" | "wav" | "ogg" | "flac" | "aac" => AttachmentKind::Audio,
        "pdf" => AttachmentKind::Pdf,
        "doc" | "docx" | "odt" | "rtf" => AttachmentKind::Word,
        "xls" | "xlsx" | "csv" | "ods" => AttachmentKind::Excel,
        "ppt" | "pptx" | "odp" | "key" => AttachmentKind::PowerPoint,
        "zip" | "rar" | "7z" | "tar" | "gz" => AttachmentKind::Archive,
        "txt" | "md" | "log" => AttachmentKind::Text,
        _ => AttachmentKind::GenericFile,
    })
}

pub fn is_zalo_file_or_video_message(msg: &ChatMessage) -> bool {
    let trimmed = strip_recall_prefix(&msg.text);
    msg.kind == crate::message_model::MessageKind::Video
        || msg.kind == crate::message_model::MessageKind::File
        || matches!(msg.link_src.as_deref(), Some("Tập tin Zalo") | Some("Video Zalo"))
        || trimmed.starts_with("[Tập tin]")
        || trimmed.starts_with("[Video]")
        || trimmed.starts_with("[Tin nhắn thoại]")
        || msg.link_url.as_deref().is_some_and(|u| {
            let l = u.to_ascii_lowercase();
            l.contains("/renewmedia") || l.contains("video-") || l.contains(".dlmd.me")
        })
}

pub fn attachment_download_target(msg: &ChatMessage) -> Option<&str> {
    [msg.backup_media_ref.as_deref(), msg.link_url.as_deref()].into_iter().flatten().find(|url| !url.is_empty())
}

pub fn photo_primary_url(msg: &ChatMessage) -> Option<&str> {
    if let Some(url) = msg
        .backup_media_ref
        .as_deref()
        .filter(|_| matches!(classify_attachment(msg), None | Some(AttachmentKind::Image)))
    {
        return Some(url);
    }
    if let Some(th) = msg.link_thumb.as_deref().filter(|u| !u.is_empty() && crate::chat::is_zalo_photo_cdn_url(u)) {
        return Some(th);
    }
    if let Some(lu) = msg.link_url.as_deref().filter(|u| !u.is_empty() && crate::chat::is_zalo_photo_cdn_url(u)) {
        return Some(lu);
    }
    let t = strip_recall_prefix(&msg.text);
    if crate::chat::is_zalo_photo_cdn_url(t) {
        return Some(t);
    }
    if let Some(pos) = t.find("https://").or_else(|| t.find("http://")) {
        let after = &t[pos..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        let candidate = after[..end].trim_end_matches([')', ']', ',', ';', '>']);
        if crate::chat::is_zalo_photo_cdn_url(candidate) {
            return Some(candidate);
        }
    }
    None
}

pub fn is_zalo_photo_message(msg: &ChatMessage) -> bool {
    if matches!(msg.kind, crate::message_model::MessageKind::Location | crate::message_model::MessageKind::Contact)
        || is_sticker_message(msg).is_some()
        || is_zalo_file_or_video_message(msg)
    {
        return false;
    }
    // msgType photo là authoritative (#118): server đã bảo đây là ảnh thì render
    // ảnh, kể cả khi link_url lạ/không thuộc allowlist CDN (host mới, renewmedia).
    let trimmed = strip_recall_prefix(&msg.text);
    if msg.link_src.as_deref() == Some("Hình ảnh Zalo") || trimmed == "[Hình ảnh]" || trimmed.starts_with("[Hình ảnh] ")
    {
        return true;
    }
    // Marked photo (link_src/[Hình ảnh]) giữ photo card + viewer kể cả khi
    // link_url extensionless/host lạ — mở bằng photo_primary_url an toàn (#2508).
    let marked_photo = msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || trimmed == "[Hình ảnh]"
        || trimmed.starts_with("[Hình ảnh] ");
    // If link_url points to a non-image webpage (e.g. YouTube, Google Docs, News), it is a rich link card, not a photo message.
    if !marked_photo {
        if let Some(lu) = msg.link_url.as_deref() {
            if !lu.is_empty() && !crate::chat::is_zalo_photo_cdn_url(lu) {
                return false;
            }
        }
    }
    msg.link_src.as_deref() == Some("Hình ảnh Zalo")
        || trimmed == "[Hình ảnh]"
        || trimmed.starts_with("[Hình ảnh] ")
        || msg.link_url.as_deref().is_some_and(crate::chat::is_zalo_photo_cdn_url)
        || msg.link_thumb.as_deref().is_some_and(crate::chat::is_zalo_photo_cdn_url)
        || crate::chat::is_zalo_photo_cdn_url(trimmed)
        || photo_primary_url(msg).is_some()
}
