//! The right-click menu of a message and the bar of quick actions beside it: what they offer and
//! where they go.

use std::borrow::Cow;

use crate::chat::{can_edit_message, is_vanished_message, ChatMessage};
use crate::note_message;
use crate::outgoing::can_edit;
use crate::personal_tasks::TaskKind;
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::ui_core::media::photo_open_target;
use crate::ui_core::message_kind::{
    attachment_download_target, classify_attachment, is_zalo_file_or_video_message, is_zalo_photo_message,
    photo_primary_url, AttachmentKind,
};

/// Menu groups below the reactions, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuGroup {
    /// Reply, forward, copy, edit, translate.
    Quick,
    /// Actions that only fit this kind of message (map, photo, file).
    Content,
    /// Pin, save, personal reminder.
    Keep,
    /// Note, task, appointment, scheduled reminder message.
    Create,
    /// Multi-select, edit history, recall, delete.
    Manage,
}

const ROW_HEIGHT: f32 = 31.0;
const DIVIDER_HEIGHT: f32 = 7.0;
/// Frame margins plus the reactions.
const CHROME_HEIGHT: f32 = 43.0;

/// Number of rows each group draws for one message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuRows {
    pub quick: usize,
    pub content: usize,
    pub keep: usize,
    pub create: usize,
    pub manage: usize,
}

impl MenuRows {
    fn in_order(self) -> [(MenuGroup, usize); 5] {
        [
            (MenuGroup::Quick, self.quick),
            (MenuGroup::Content, self.content),
            (MenuGroup::Keep, self.keep),
            (MenuGroup::Create, self.create),
            (MenuGroup::Manage, self.manage),
        ]
    }

    pub fn count(entries: &[MenuEntry]) -> Self {
        let rows = |group| entries.iter().filter(|entry| entry.group == group).count();
        Self {
            quick: rows(MenuGroup::Quick),
            content: rows(MenuGroup::Content),
            keep: rows(MenuGroup::Keep),
            create: rows(MenuGroup::Create),
            manage: rows(MenuGroup::Manage),
        }
    }

    pub fn total(self) -> usize {
        self.in_order().iter().map(|&(_, rows)| rows).sum()
    }

    pub fn dividers(self) -> usize {
        self.in_order().iter().filter(|&&(_, rows)| rows > 0).count()
    }

    /// Outer menu height, used to keep the whole menu on screen.
    pub fn outer_height(self) -> f32 {
        CHROME_HEIGHT + self.dividers() as f32 * DIVIDER_HEIGHT + self.total() as f32 * ROW_HEIGHT
    }
}

/// Reactions offered first: emoji, name of its picture, and what a screen reader says.
pub const REACTION_LIST: [(&str, &str, &str); 6] = [
    ("👍", "like", "Thích"),
    ("❤️", "heart", "Yêu thích"),
    ("😆", "smile", "Haha"),
    ("😮", "surprised", "Wow"),
    ("😢", "cry", "Buồn"),
    ("😠", "rage", "Phẫn nộ"),
];

/// Further reactions behind the picker's "+" button. Each one looks like Zalo's own drawing of
/// the same reaction type (re-notes/47), so both sides see the same feeling.
pub const MORE_REACTIONS: [(&str, &str); 18] = [
    ("😂", "Cười ra nước mắt"),
    ("😍", "Mê tít"),
    ("😘", "Hôn gió"),
    ("🤔", "Suy nghĩ"),
    ("😋", "Ngon quá"),
    ("😭", "Khóc"),
    ("😎", "Ngầu"),
    ("🥺", "Năn nỉ"),
    ("🙏", "Cảm ơn"),
    ("👏", "Vỗ tay"),
    ("👌", "Đồng ý"),
    ("✌️", "Chiến thắng"),
    ("🤝", "Bắt tay"),
    ("😁", "Cười tươi"),
    ("👎", "Không thích"),
    ("💔", "Tan vỡ"),
    ("🌹", "Hoa hồng"),
    ("🎁", "Quà tặng"),
];

/// Languages a message can be translated from, by their code.
pub const TRANSLATE_SOURCES: [(&str, &str); 9] = [
    (AUTO_SOURCE, "Tự động nhận diện"),
    ("en", "Tiếng Anh"),
    ("zh", "Tiếng Trung"),
    ("ja", "Tiếng Nhật"),
    ("ko", "Tiếng Hàn"),
    ("fr", "Tiếng Pháp"),
    ("es", "Tây Ban Nha"),
    ("de", "Tiếng Đức"),
    ("ru", "Tiếng Nga"),
];
/// The language is guessed from the text.
pub const AUTO_SOURCE: &str = "auto";

/// What a row of the menu does.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuChoice {
    ClearReaction,
    Reply,
    Forward,
    CopyText,
    CopyVideoLink(String),
    CopyImage {
        url: String,
        fallback_url: Option<String>,
    },
    Edit,
    HideTranslation,
    /// A translation is on its way; the row does nothing.
    Translating,
    /// Translate, from a language picked in a second menu or a guessed one.
    Translate,
    ShowMap,
    OpenGoogleMaps,
    CopyCoords,
    ShowPhoto,
    SaveMedia {
        url: String,
        file_name: String,
    },
    Print {
        url: String,
        fallback_url: Option<String>,
        title: String,
    },
    PlayVoice {
        url: String,
        file_name: String,
    },
    RevealFile {
        url: String,
        file_name: String,
        is_media: bool,
    },
    SaveFileAs {
        url: String,
        file_name: String,
    },
    UploadToDrive,
    FetchAndKeep,
    KeepOnMachine(bool),
    TogglePin,
    ToggleStar,
    Remind,
    AddToNote,
    QuoteToNote,
    CreateTask(TaskKind),
    ScheduleReminder,
    StartMultiSelect,
    ShowEditHistory,
    Recall,
    DeleteForMe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTone {
    Plain,
    Muted,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuEntry {
    pub group: MenuGroup,
    pub glyph: &'static str,
    pub label: Cow<'static, str>,
    pub tone: MenuTone,
    pub choice: MenuChoice,
}

/// What the menu depends on besides the message.
#[derive(Debug, Clone, Copy, Default)]
pub struct MenuFacts {
    pub now_ms: i64,
    /// A note is open to quote into.
    pub note_open: bool,
    pub translating: bool,
    /// The file of the message can be put on Drive.
    pub uploadable: bool,
    pub on_drive: bool,
    /// Whether the stored file always stays on this machine; `None` without a copy here.
    pub kept: Option<bool>,
}

pub fn has_reactions(msg: &ChatMessage) -> bool {
    !msg.reaction_summaries.is_empty() || !msg.reactions.is_empty()
}

/// Picture behind "Sao chép ảnh" of an image message: `(url, fallback_url)`. Copying such a
/// message's text would only put the "[Hình ảnh]" placeholder on the clipboard.
pub fn copied_image(msg: &ChatMessage) -> Option<(String, Option<String>)> {
    if is_zalo_photo_message(msg) {
        if let Some(thumb_url) = photo_primary_url(msg) {
            return Some((photo_open_target(msg, thumb_url), Some(thumb_url.to_string())));
        }
    }
    if is_zalo_file_or_video_message(msg) && matches!(classify_attachment(msg), Some(AttachmentKind::Image)) {
        if let Some(url) = attachment_download_target(msg) {
            return Some((url.to_string(), msg.link_thumb.clone()));
        }
    }
    None
}

/// Title of a photo in the viewer and the print window.
pub fn photo_name(msg: &ChatMessage) -> String {
    let named = |title: &&str| !title.is_empty() && !title.starts_with("http://") && !title.starts_with("https://");
    msg.link_title.as_deref().filter(named).unwrap_or("Hình ảnh").to_string()
}

/// Rows of the menu of `msg` from top to bottom, below the reactions.
pub fn menu_entries(msg: &ChatMessage, facts: MenuFacts) -> Vec<MenuEntry> {
    let mut menu = Menu { group: MenuGroup::Quick, entries: Vec::new() };
    // Of a message that disappeared only what was kept about it can change.
    let vanished = is_vanished_message(msg);
    if !vanished {
        if has_reactions(msg) {
            menu.toned(MenuTone::Danger, lucide::X, "Bỏ thả cảm xúc", MenuChoice::ClearReaction);
        }
        menu.add(lucide::QUOTE, "Trả lời", MenuChoice::Reply);
        menu.add(lucide::FORWARD, "Chia sẻ", MenuChoice::Forward);
        match copied_image(msg) {
            Some((url, fallback_url)) => {
                menu.add(lucide::COPY, "Sao chép ảnh", MenuChoice::CopyImage { url, fallback_url });
            }
            None => menu.add(lucide::COPY, "Sao chép tin nhắn", MenuChoice::CopyText),
        }
    }
    // Editing is recall plus resend: the other side sees a recall and a new message.
    if can_edit_message(msg, facts.now_ms) && can_edit(msg) {
        menu.add(lucide::SLIDERS, "Sửa", MenuChoice::Edit);
    }
    if !vanished && !msg.text.trim().is_empty() {
        if msg.translation.is_some() {
            menu.add(lucide::GLOBE, "Ẩn bản dịch", MenuChoice::HideTranslation);
        } else if facts.translating {
            menu.toned(MenuTone::Muted, lucide::GLOBE, "Đang dịch…", MenuChoice::Translating);
        } else {
            menu.add(lucide::GLOBE, "Dịch tin nhắn", MenuChoice::Translate);
        }
    }

    menu.group = MenuGroup::Content;
    if !vanished {
        content_entries(&mut menu, msg);
        if facts.uploadable {
            menu.add(lucide::CLOUD, "Tải lên Drive ngay", MenuChoice::UploadToDrive);
        }
    }
    match facts.kept {
        Some(true) => menu.add(lucide::HARD_DRIVE, "Bỏ luôn giữ trên máy", MenuChoice::KeepOnMachine(false)),
        Some(false) => menu.add(lucide::HARD_DRIVE, "Luôn giữ trên máy", MenuChoice::KeepOnMachine(true)),
        None if facts.on_drive => {
            menu.add(lucide::HARD_DRIVE, "Tải về và luôn giữ trên máy", MenuChoice::FetchAndKeep);
        }
        None => {}
    }

    menu.group = MenuGroup::Keep;
    let pin = if msg.is_pinned { "Bỏ ghim tin nhắn" } else { "Ghim tin nhắn" };
    menu.add(lucide::PIN, pin, MenuChoice::TogglePin);
    let star = if msg.is_starred { "Bỏ lưu tin nhắn" } else { "Lưu tin nhắn" };
    menu.add(lucide::STAR, star, MenuChoice::ToggleStar);
    if !vanished {
        menu.add(lucide::BELL, "Nhắc tôi về tin này", MenuChoice::Remind);
    }

    menu.group = MenuGroup::Create;
    if !vanished {
        if !note_message::unavailable(msg) {
            menu.add(lucide::FILE_TEXT, "Thêm vào ghi chú", MenuChoice::AddToNote);
            if facts.note_open {
                menu.add(lucide::MESSAGE_SQUARE, "Trích vào ghi chú đang mở", MenuChoice::QuoteToNote);
            }
            menu.add(lucide::SQUARE_CHECK, "Tạo công việc", MenuChoice::CreateTask(TaskKind::Work));
            menu.add(lucide::CALENDAR, "Tạo lịch hẹn", MenuChoice::CreateTask(TaskKind::Appointment));
        }
        // Sends a message to this chat later, unlike the private reminder above.
        menu.add(lucide::CLOCK, "Hẹn giờ gửi tin nhắc…", MenuChoice::ScheduleReminder);
    }

    menu.group = MenuGroup::Manage;
    menu.add(lucide::LIST_CHECKS, "Chọn nhiều tin nhắn", MenuChoice::StartMultiSelect);
    if msg.is_outgoing && msg.edited {
        menu.add(lucide::HISTORY, "Xem lịch sử sửa", MenuChoice::ShowEditHistory);
    }
    let recalled = msg.text.trim() == "[Tin nhắn đã thu hồi]" || msg.text.starts_with("[Đã thu hồi]");
    if msg.is_outgoing && !vanished && !recalled {
        menu.toned(MenuTone::Warning, lucide::BAN, "Thu hồi", MenuChoice::Recall);
    }
    menu.toned(MenuTone::Danger, lucide::TRASH_2, "Xóa chỉ ở phía tôi", MenuChoice::DeleteForMe);
    menu.entries
}

/// What only a map, a photo or a file offers.
fn content_entries(menu: &mut Menu, msg: &ChatMessage) {
    if msg.resolved_location().is_some() {
        menu.add(lucide::GLOBE, "Xem bản đồ phóng to", MenuChoice::ShowMap);
        menu.add(lucide::EXTERNAL_LINK, "Mở trên Google Maps", MenuChoice::OpenGoogleMaps);
        menu.add(lucide::COPY, "Sao chép tọa độ", MenuChoice::CopyCoords);
    }
    if let Some(thumb_url) = photo_primary_url(msg).filter(|_| is_zalo_photo_message(msg)) {
        let url = photo_open_target(msg, thumb_url);
        menu.add(lucide::EYE, "Xem ảnh phóng to", MenuChoice::ShowPhoto);
        let file_name = msg.link_title.clone().unwrap_or_default();
        menu.add(lucide::DOWNLOAD, "Tải ảnh về máy", MenuChoice::SaveMedia { url: url.clone(), file_name });
        let (fallback_url, title) = (Some(thumb_url.to_string()), photo_name(msg));
        menu.add(lucide::PRINTER, "In ảnh…", MenuChoice::Print { url, fallback_url, title });
    }
    if !is_zalo_file_or_video_message(msg) {
        return;
    }
    let Some(url) = attachment_download_target(msg).map(str::to_string) else { return };
    let remote = msg.link_url.as_deref().unwrap_or_default();
    let file_name = crate::chat::resolve_attachment_file_name(msg.link_title.as_deref(), msg.text.trim(), remote);
    let kind = classify_attachment(msg);
    if !remote.is_empty() && matches!(kind, Some(AttachmentKind::Voice | AttachmentKind::Audio)) {
        let url = msg.voice_playback_url().unwrap_or_else(|| remote.to_string());
        let file_name = file_name.clone();
        menu.add(lucide::MIC, "Nghe tin nhắn thoại", MenuChoice::PlayVoice { url, file_name });
    }
    if matches!(kind, Some(AttachmentKind::Image)) {
        let (fallback_url, title) = (msg.link_thumb.clone(), file_name.clone());
        menu.add(lucide::PRINTER, "In ảnh…", MenuChoice::Print { url: url.clone(), fallback_url, title });
    }
    // Photos and videos go to the OS Downloads folder; other files keep the configurable
    // per-account download folder.
    let is_media = matches!(kind, Some(AttachmentKind::Image | AttachmentKind::Video));
    let reveal = MenuChoice::RevealFile { url: url.clone(), file_name: file_name.clone(), is_media };
    menu.add(lucide::FOLDER_OPEN, "Mở thư mục", reveal);
    if matches!(kind, Some(AttachmentKind::Video)) && !remote.is_empty() {
        menu.add(lucide::COPY, "Sao chép liên kết video", MenuChoice::CopyVideoLink(remote.to_owned()));
    }
    if is_media {
        menu.add(lucide::DOWNLOAD, "Tải về máy", MenuChoice::SaveMedia { url, file_name });
    } else {
        let label = if file_name.chars().count() > 18 {
            format!("Lưu \"{}…\"", truncate_chars(&file_name, 16))
        } else {
            format!("Lưu \"{file_name}\"")
        };
        menu.add(lucide::PAPERCLIP, label, MenuChoice::SaveFileAs { url, file_name });
    }
}

struct Menu {
    group: MenuGroup,
    entries: Vec<MenuEntry>,
}

impl Menu {
    fn add(&mut self, glyph: &'static str, label: impl Into<Cow<'static, str>>, choice: MenuChoice) {
        self.toned(MenuTone::Plain, glyph, label, choice);
    }

    fn toned(&mut self, tone: MenuTone, glyph: &'static str, label: impl Into<Cow<'static, str>>, choice: MenuChoice) {
        self.entries.push(MenuEntry { group: self.group, glyph, label: label.into(), tone, choice });
    }
}

/// Width of the rows, which the reactions and the button that removes one need.
pub fn menu_width(msg: &ChatMessage) -> f32 {
    if has_reactions(msg) {
        285.0
    } else {
        248.0
    }
}

/// Whether a double click on the message or the bar beside it answers it. `has_card`: it holds
/// something that takes clicks of its own.
pub fn answers_double_click(msg: &ChatMessage, has_card: bool) -> bool {
    !has_card && !is_vanished_message(msg)
}
