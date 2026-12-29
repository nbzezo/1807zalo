//! Sharing a file or video with another conversation: the file itself is sent again.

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

/// Name to send the file of `msg` under; `None` when the message is not a file or video.
#[must_use]
pub fn file_name(msg: &ChatMessage) -> Option<String> {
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

/// Send the file at `path`, taken from `msg`, to a conversation.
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
    let caption = msg.link_desc.as_deref().filter(|_| is_video(msg)).unwrap_or_default();
    chat::send_attachment(s, to_id, is_group, path, caption).await
}
