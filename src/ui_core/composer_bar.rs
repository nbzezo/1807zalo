//! The message box: which tools fit, its measures and its words.

use std::path::Path;

use super::media::photo_effective_url;
use super::message_kind::{is_sticker_message, is_zalo_photo_message};
use super::message_text::clean_display_url;
use crate::app_core::attachments::{is_image_path, is_video_path};
use crate::app_core::textures::thumb_cache_key;
use crate::chat::{quote_preview_text, ChatMessage, LinkMetadata};
use crate::message_model::MessageKind;
use crate::text_norm::truncate_chars;

/// A button of the composer tool row (above the message input, inside the same box).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerTool {
    /// "Thêm vào trò chuyện": a poll, a contact card, a shared reminder or a bank account.
    Add,
    /// "Nhãn dán & Emoji": opens the sticker picker.
    Sticker,
    /// "Gửi hình ảnh": picks images to send.
    Image,
    /// "Đính kèm": attaches files or a folder.
    Attach,
    /// "Chụp màn hình": starts a screen capture.
    Screenshot,
    /// "Ghi âm": records a voice message.
    Voice,
    /// "Hẹn giờ": schedules a message.
    Schedule,
}

/// Left-to-right order of the composer tools: what to add and attach, how to express it, when to send.
/// The schedule button is drawn at the right end.
pub const COMPOSER_TOOLS_DISPLAY_ORDER: [ComposerTool; 7] = [
    ComposerTool::Add,
    ComposerTool::Image,
    ComposerTool::Attach,
    ComposerTool::Screenshot,
    ComposerTool::Sticker,
    ComposerTool::Voice,
    ComposerTool::Schedule,
];

/// Order in which toolbar buttons keep their place when the row is short (first = kept longest).
pub const COMPOSER_TOOLS_PRIORITY: [ComposerTool; 7] = [
    ComposerTool::Sticker,
    ComposerTool::Add,
    ComposerTool::Image,
    ComposerTool::Attach,
    ComposerTool::Voice,
    ComposerTool::Screenshot,
    ComposerTool::Schedule,
];

/// Size of one composer toolbar button (and of the "…" overflow button).
pub const COMPOSER_TOOL_BUTTON_W: f32 = 30.0;
/// Horizontal gap between composer toolbar items.
pub const COMPOSER_TOOL_GAP: f32 = 2.0;
/// Width of the separator drawn between the attach tools and the sticker button.
pub const COMPOSER_TOOL_DIVIDER_W: f32 = 9.0;
/// Width of the Send button when it shows only its icon.
pub const COMPOSER_SEND_ICON_W: f32 = 40.0;

/// Buttons that fit on the composer toolbar row and the ones moved into the "…" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarLayout {
    /// Buttons drawn on the row, in display order.
    pub visible: Vec<ComposerTool>,
    /// Buttons listed in the "…" menu, in display order. Empty when everything fits.
    pub overflowed: Vec<ComposerTool>,
    /// Whether the separator between the attach tools and the sticker button is drawn.
    pub show_divider: bool,
}

impl ToolbarLayout {
    /// Total width of the row, including the separator and the "…" button.
    pub fn width(&self) -> f32 {
        toolbar_row_width(self.visible.len(), self.show_divider, !self.overflowed.is_empty())
    }
}

fn toolbar_row_width(buttons: usize, divider: bool, overflow: bool) -> f32 {
    let items = buttons + usize::from(divider) + usize::from(overflow);
    let mut w = (buttons + usize::from(overflow)) as f32 * COMPOSER_TOOL_BUTTON_W;
    if divider {
        w += COMPOSER_TOOL_DIVIDER_W;
    }
    w + items.saturating_sub(1) as f32 * COMPOSER_TOOL_GAP
}

/// Fit the composer toolbar into one row `row_w` pixels wide.
///
/// Buttons are dropped from the end of [`COMPOSER_TOOLS_PRIORITY`] into a "…" menu until the
/// row fits. The sticker button always stays, even when nothing else fits.
pub fn toolbar_layout(row_w: f32) -> ToolbarLayout {
    let row_w = if row_w.is_finite() { row_w } else { 0.0 };
    let total = COMPOSER_TOOLS_PRIORITY.len();
    let build = |keep: usize| {
        let kept = &COMPOSER_TOOLS_PRIORITY[..keep];
        let visible: Vec<ComposerTool> =
            COMPOSER_TOOLS_DISPLAY_ORDER.iter().copied().filter(|t| kept.contains(t)).collect();
        let overflowed: Vec<ComposerTool> =
            COMPOSER_TOOLS_DISPLAY_ORDER.iter().copied().filter(|t| !kept.contains(t)).collect();
        let show_divider = visible.contains(&ComposerTool::Add);
        ToolbarLayout { visible, overflowed, show_divider }
    };
    (1..=total).rev().map(build).find(|layout| layout.width() <= row_w).unwrap_or_else(|| build(1))
}

/// The composer tools and the Send button beside the message input.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposerBarLayout {
    /// Tools left of Send.
    pub tools: ToolbarLayout,
    /// Whether Send shows its text next to the icon.
    pub send_label: bool,
}

/// Fit the tools and the Send button into one row `row_w` pixels wide.
///
/// `labelled_send_w` is the width of Send with its text, `None` while there is nothing to send.
/// The text only shows when it costs no tool its place, so typing never moves a button into the
/// "…" menu.
pub fn composer_bar_layout(row_w: f32, labelled_send_w: Option<f32>) -> ComposerBarLayout {
    let tools = toolbar_layout(row_w - COMPOSER_SEND_ICON_W - COMPOSER_TOOL_GAP);
    let send_label = labelled_send_w.is_some_and(|w| tools.width() + COMPOSER_TOOL_GAP + w <= row_w);
    ComposerBarLayout { tools, send_label }
}

/// Exact horizontal width budgets for the message composer so its box never overflows `central_rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComposerLayoutMetrics {
    pub outer_w: f32,
    pub frame_pad_x: f32,
    pub comp_inner_w: f32,
    pub row_pad_x: f32,
    pub row_inner_w: f32,
    pub input_w: f32,
    pub text_desired_w: f32,
}

/// Computes bounded horizontal widths for the composer frame, the box inside it, and the input field.
pub fn compute_composer_layout(central_w: f32) -> ComposerLayoutMetrics {
    let outer_w = if central_w.is_finite() && central_w > 0.0 { central_w } else { 320.0 };
    let frame_pad_x = if outer_w < 260.0 { 8.0 } else { 14.0 };
    let comp_inner_w = (outer_w - frame_pad_x * 2.0).max(0.0);
    let row_pad_x = 8.0;
    let row_inner_w = (comp_inner_w - row_pad_x * 2.0).max(0.0);
    let input_w = row_inner_w;
    let text_desired_w = (input_w - 8.0).max(0.0);
    ComposerLayoutMetrics { outer_w, frame_pad_x, comp_inner_w, row_pad_x, row_inner_w, input_w, text_desired_w }
}

/// What the send button says for the waiting files.
pub fn send_label<'a>(files: impl ExactSizeIterator<Item = &'a Path>) -> String {
    let count = files.len();
    if count == 0 {
        return "Gửi".to_owned();
    }
    let mut files = files;
    format!("Gửi {count} {}", if files.all(is_image_path) { "ảnh" } else { "tệp" })
}

/// Text of the empty box.
pub fn input_hint(peer: &str, is_group: bool, with_files: bool) -> String {
    if with_files {
        "Thêm chú thích…".to_owned()
    } else if is_group {
        format!("Nhắn tin tới {} (gõ @ để nhắc tên)…", truncate_chars(peer, 22))
    } else {
        format!("Nhắn tin tới {}…", truncate_chars(peer, 28))
    }
}

/// Text of the empty box while a message is being answered.
pub fn reply_hint(is_group: bool) -> &'static str {
    if is_group {
        "Nhập câu trả lời (gõ @ để nhắc tên)…"
    } else {
        "Nhập câu trả lời…"
    }
}

/// Which keys send. `ctrl`: only together with Ctrl, or Cmd on macOS.
pub fn keys_hint(ctrl: bool) -> &'static str {
    match (ctrl, cfg!(target_os = "macos")) {
        (true, true) => "Cmd+Enter để gửi · Enter xuống dòng",
        (true, false) => "Ctrl+Enter để gửi · Enter xuống dòng",
        (false, _) => "Enter để gửi · Shift+Enter xuống dòng",
    }
}

/// Stands for the box in a group where only its owners write.
pub fn restricted_notice(language: &str) -> &'static str {
    if language == "English" {
        "Only group owners and deputies can send messages to this group"
    } else {
        "Chỉ trưởng/phó nhóm được gửi tin nhắn vào nhóm"
    }
}

/// The message being answered, at the top of the box.
pub struct ReplyBanner {
    pub who: String,
    pub preview: String,
    /// Texture key and address of its picture.
    pub picture: Option<(String, String)>,
    pub is_media: bool,
    pub is_sticker: bool,
    pub is_file: bool,
}

impl ReplyBanner {
    /// `exhausted` tells whether the picture with a key could not be loaded.
    pub fn of(message: &ChatMessage, peer: &str, exhausted: impl Fn(&str) -> bool) -> Self {
        let who = if message.is_outgoing {
            "chính bạn"
        } else if !message.sender.is_empty() && message.sender != "0" {
            &message.sender
        } else {
            peer
        };
        let preview = quote_preview_text(message);
        let preview = if preview.trim().is_empty() { &message.text } else { &preview };
        let is_file = message.kind == MessageKind::File;
        // The sign of a file stands beside its name.
        let preview = preview.strip_prefix("[Tập tin] ").filter(|_| is_file).unwrap_or(preview);
        let picture = match photo_effective_url(message, exhausted) {
            Some(url) => Some((thumb_cache_key(url), url.to_owned())),
            None => is_sticker_message(message)
                .and_then(|(id, category)| Some((format!("stk_{category}_{id}"), message.sticker_image_url()?))),
        };
        let is_sticker = message.sticker_id.is_some() || message.kind == MessageKind::Sticker;
        Self {
            who: who.to_owned(),
            preview: truncate_chars(preview, 100).into_owned(),
            is_media: picture.is_some() || is_sticker || is_zalo_photo_message(message),
            picture,
            is_sticker,
            is_file,
        }
    }
}

/// What saving an edit looks like to the others.
pub const EDIT_NOTICE: &str = "bên kia sẽ thấy thu hồi + tin mới";
/// Say beside the box what Esc does.
pub const ESC_REPLY: &str = "Esc để hủy trả lời";
pub const ESC_EDIT: &str = "Esc để hủy sửa";

/// How long a voice message is so far.
pub fn recording_label(secs: u64, held: bool) -> String {
    let state = if held { "Đã thu" } else { "Đang thu" };
    format!("{state} {:02}:{:02}", secs / 60, secs % 60)
}

/// Loudness of the microphone, from 0 to 1000, as eight bars.
pub fn level_meter(level: u32) -> String {
    let bars = (level / 125).min(8);
    (0..8).map(|bar| if bar < bars { '▮' } else { '▯' }).collect()
}

/// Letters on the tile of a waiting file without a picture.
pub fn tile_label(path: &Path) -> String {
    if is_video_path(path) {
        return "VIDEO".to_owned();
    }
    let extension = path.extension().map(|ext| ext.to_string_lossy().to_uppercase()).unwrap_or_default();
    truncate_chars(&extension, 5).into_owned()
}

/// What the tile of a waiting file says about it.
pub fn tile_hint(path: &Path, dims: Option<(u32, u32)>) -> String {
    let name = path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    match dims {
        Some((width, height)) => format!("{name} · {width}×{height} px — bấm để bỏ"),
        None if is_video_path(path) => format!("{name} (Gửi dạng Video) — bấm để bỏ"),
        None => format!("{name} — bấm để bỏ"),
    }
}

pub fn hd_hint(on: bool) -> &'static str {
    if on {
        "Gửi ảnh gốc HD: ĐANG BẬT (ảnh không bị nén, giữ nguyên chất lượng)"
    } else {
        "Gửi ảnh gốc HD: Đang TẮT (bấm để gửi ảnh không nén)"
    }
}

/// Stands for what a link shows until that is loaded.
pub fn loading_link(url: String) -> LinkMetadata {
    let domain = url.split("://").nth(1).and_then(|rest| rest.split('/').next()).unwrap_or("Liên kết");
    LinkMetadata {
        src: domain.to_owned(),
        title: "Đang tải thông tin liên kết…".to_owned(),
        desc: String::new(),
        thumb: String::new(),
        url,
    }
}

/// Second line of the card of a link.
pub fn link_subtitle(link: &LinkMetadata) -> String {
    if link.desc.is_empty() {
        clean_display_url(&link.url, 48)
    } else {
        truncate_chars(&link.desc, 68).into_owned()
    }
}

/// Role of a group member in the list of names, as the server or the member list writes it.
pub fn mention_role(role: &str) -> &str {
    match role {
        "creator" => "Trưởng nhóm",
        "admin" => "Phó nhóm",
        other => other,
    }
}
