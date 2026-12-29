//! Sharing a file, video or voice message with another conversation: the file itself is sent again.

use std::io::Read as _;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use crate::chat::{self, ChatMessage};
use crate::message_model::MessageKind;
use crate::session::Session;

/// Whether `msg` is a video, also when it was kept without its type.
#[must_use]
pub fn is_video(msg: &ChatMessage) -> bool {
    msg.kind == MessageKind::Video || msg.link_src.as_deref() == Some("Video Zalo")
}

/// Whether `msg` is a voice message, also when it was kept without its type.
#[must_use]
pub fn is_voice(msg: &ChatMessage) -> bool {
    msg.kind == MessageKind::Voice || msg.link_src.as_deref() == Some("Thoại Zalo")
}

/// Name to send the file of `msg` under; `None` when the message has no file.
#[must_use]
pub fn file_name(msg: &ChatMessage) -> Option<String> {
    if is_voice(msg) {
        return Some("thoai".to_owned());
    }
    let video = is_video(msg);
    if !video && msg.kind != MessageKind::File && msg.link_src.as_deref() != Some("Tập tin Zalo") {
        return None;
    }
    let text = msg.text.strip_prefix("[Đã thu hồi] ").unwrap_or(&msg.text);
    if !video {
        let link = msg.link_url.as_deref().unwrap_or_default();
        return Some(chat::resolve_attachment_file_name(msg.link_title.as_deref(), text, link));
    }
    let title = msg.link_title.as_deref().filter(|title| !title.trim().is_empty()).unwrap_or("Video");
    let mut name = chat::resolve_attachment_file_name(Some(title), title, "");
    if !chat::is_video_file_extension(&chat::attachment_file_extension(&name)) {
        name.push_str(".mp4");
    }
    Some(name)
}

/// Whether `path` holds the file called `name`, not an empty file or the web page that a server
/// sends in place of a file it no longer has.
#[must_use]
pub fn is_whole(path: &Path, name: &str) -> bool {
    let mut head = Vec::new();
    if std::fs::File::open(path).and_then(|file| file.take(256).read_to_end(&mut head)).is_err() || head.is_empty() {
        return false;
    }
    let head = String::from_utf8_lossy(&head).trim_start_matches('\u{feff}').trim_start().to_ascii_lowercase();
    let page = head.starts_with("<!doctype html") || head.starts_with("<html");
    !page || matches!(chat::attachment_file_extension(name).as_str(), "html" | "htm")
}

/// Extension and type of the recording that starts with `head`, whatever its address said.
#[must_use]
pub fn sound_type(head: &[u8]) -> Option<(&'static str, &'static str)> {
    match head {
        [b'#', b'!', b'A', b'M', b'R', ..] => Some(("amr", "audio/amr")),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some(("m4a", "audio/mp4")),
        // The layer bits are 0 in AAC only.
        [0xFF, second, ..] if second & 0xF6 == 0xF0 => Some(("aac", "audio/aac")),
        [b'I', b'D', b'3', ..] => Some(("mp3", "audio/mpeg")),
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => Some(("mp3", "audio/mpeg")),
        _ => None,
    }
}

/// Length of a voice message in seconds; one the app sent itself has it in its title only.
#[must_use]
pub fn voice_secs(msg: &ChatMessage) -> Option<u64> {
    let source = msg.history_source.as_ref().map(|v| v.pointer("/meta/attachsList/0").unwrap_or(v));
    source.and_then(chat::voice_duration_secs_from_value).or_else(|| {
        let (_, clock) = msg.link_title.as_deref()?.strip_suffix(')')?.rsplit_once('(')?;
        let (minutes, seconds) = clock.split_once(':')?;
        minutes.parse::<u64>().ok()?.checked_mul(60)?.checked_add(seconds.parse().ok()?).filter(|secs| *secs > 0)
    })
}

/// Send the file at `path`, taken from `msg`, to a conversation; a voice message stays one.
///
/// # Errors
/// Returns an error when the file cannot be read, uploaded or sent.
pub async fn send(
    s: &Session,
    to_id: &str,
    is_group: bool,
    msg: &ChatMessage,
    path: &Path,
) -> Result<(Value, ChatMessage)> {
    if is_voice(msg) {
        let mut head = Vec::new();
        std::fs::File::open(path)?.take(16).read_to_end(&mut head)?;
        let (extension, mime) =
            sound_type(&head).ok_or_else(|| anyhow::anyhow!("Không đọc được định dạng của tin nhắn thoại"))?;
        let named = path.with_extension(extension);
        std::fs::rename(path, &named)?;
        return chat::send_voice_message(s, to_id, is_group, &named, mime, voice_secs(msg).unwrap_or(1)).await;
    }
    let caption = msg.link_desc.as_deref().filter(|_| is_video(msg)).unwrap_or_default();
    chat::send_attachment(s, to_id, is_group, path, caption).await
}
