//! The rows of the settings window: wording, values and what changing one does.

use crate::app_core::settings::{default_quick_reply_items, AppSettings, TrayBubbleMode};
use crate::ui_core::appearance::{ConversationDensity, DEFAULT_FONT_CHOICE};
use crate::ui_core::palette::{format_hex_color, parse_hex_color, ThemePalette};
use crate::ui_core::tokens::{fixed, Rgb, Rgba};
use crate::{call_recording, echo_cancel, external_media, media, session};

/// A row with an on/off control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    CloseToTray,
    RememberLogin,
    EchoCancellation,
    RecordCalls,
    OnlineStatus,
    HideTyping,
    HideDelivered,
    HideSeen,
    OutsidePreviews,
    SeenStatus,
    FindByPhone,
    FriendByQr,
    FriendByGroup,
    FriendByCard,
    Animations,
    AvatarWallpaper,
    NotificationSound,
    QuickMessages,
    QuickReplies,
    Markdown,
    StarBold,
    CullRows,
    DoubleClickReply,
    TypingIndicator,
    SuggestStickers,
    SuggestMentions,
    GifSearch,
    StickerKeywords,
}

impl Switch {
    pub const ALL: [Self; 28] = [
        Self::CloseToTray,
        Self::RememberLogin,
        Self::EchoCancellation,
        Self::RecordCalls,
        Self::OnlineStatus,
        Self::HideTyping,
        Self::HideDelivered,
        Self::HideSeen,
        Self::OutsidePreviews,
        Self::SeenStatus,
        Self::FindByPhone,
        Self::FriendByQr,
        Self::FriendByGroup,
        Self::FriendByCard,
        Self::Animations,
        Self::AvatarWallpaper,
        Self::NotificationSound,
        Self::QuickMessages,
        Self::QuickReplies,
        Self::Markdown,
        Self::StarBold,
        Self::CullRows,
        Self::DoubleClickReply,
        Self::TypingIndicator,
        Self::SuggestStickers,
        Self::SuggestMentions,
        Self::GifSearch,
        Self::StickerKeywords,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::CloseToTray => "Thu nhỏ xuống khay hệ thống khi đóng cửa sổ",
            Self::RememberLogin => "Ghi nhớ tài khoản đăng nhập lần trước",
            Self::EchoCancellation => "Khử tiếng vọng",
            Self::RecordCalls => "Tự động ghi âm cuộc gọi",
            Self::OnlineStatus => "Hiển thị trạng thái truy cập",
            Self::HideTyping => "Không gửi trạng thái \"Đang soạn tin\"",
            Self::HideDelivered => "Không gửi trạng thái \"Đã nhận\"",
            Self::HideSeen => "Không gửi trạng thái \"Đã xem\"",
            Self::OutsidePreviews => "Tự tải ảnh xem trước từ trang ngoài",
            Self::SeenStatus => "Hiện trạng thái \"Đã xem\"",
            Self::FindByPhone => "Cho phép tìm thấy qua số điện thoại",
            Self::FriendByQr => "Qua mã QR của tôi",
            Self::FriendByGroup => "Qua nhóm chung",
            Self::FriendByCard => "Qua danh thiếp Zalo",
            Self::Animations => "Bật hiệu ứng chuyển động",
            Self::AvatarWallpaper => "Dùng ảnh đại diện làm hình nền trò chuyện",
            Self::NotificationSound => "Phát âm thanh khi có tin nhắn mới",
            Self::QuickMessages => "Tin nhắn nhanh",
            Self::QuickReplies => "Bật tính năng phản hồi nhanh",
            Self::Markdown => "Hỗ trợ định dạng văn bản Markdown",
            Self::StarBold => "Quy tắc Zalo: *văn bản* để in đậm",
            Self::CullRows => "Chỉ vẽ tin nhắn đang hiển thị (mượt hơn)",
            Self::DoubleClickReply => "Nhấp đúp chuột vào tin nhắn để trả lời nhanh",
            Self::TypingIndicator => "Hiển thị khi người khác đang soạn tin nhắn",
            Self::SuggestStickers => "Gợi ý nhãn dán phù hợp khi soạn tin nhắn",
            Self::SuggestMentions => "Gợi ý nhắc tên",
            Self::GifSearch => "Tìm kiếm ảnh động GIF",
            Self::StickerKeywords => "Tìm nhãn dán theo từ khóa",
        }
    }

    pub fn detail(self) -> Option<&'static str> {
        Some(match self {
            Self::CloseToTray if cfg!(target_os = "macos") => {
                "Nhấn nút đóng (X) sẽ thu nhỏ ứng dụng xuống Dock thay vì thoát hoàn toàn (Ctrl+Q để thoát hẳn)"
            }
            Self::CloseToTray if cfg!(target_os = "linux") => LINUX_TRAY,
            Self::CloseToTray => {
                "Nhấn nút đóng (X) sẽ ẩn ứng dụng xuống khay hệ thống thay vì thoát hoàn toàn (Ctrl+Q để thoát hẳn)"
            }
            Self::EchoCancellation => ECHO,
            Self::RecordCalls => RECORDING,
            Self::HideTyping => "Người khác sẽ không thấy khi bạn đang gõ phím (bạn vẫn thấy khi người khác soạn tin)",
            Self::HideDelivered => "Không gửi xác nhận đã nhận tin nhắn về máy chủ",
            Self::HideSeen => "Xem tin nhắn mà không gửi thông báo đã xem cho người gửi",
            Self::OutsidePreviews => {
                "Tắt để trang web ngoài Zalo không biết địa chỉ IP của bạn; liên kết có thể không hiện ảnh"
            }
            Self::Animations => "Làm mượt hiệu ứng chuyển cảnh và tương tác giao diện",
            Self::QuickMessages => "Cho phép chèn nhanh các câu trả lời đã lưu từ thanh soạn thảo",
            Self::CullRows => "Tắt nếu danh sách tin nhắn bị nhảy hoặc thiếu tin khi cuộn",
            Self::SuggestMentions => "Gợi ý thành viên khi gõ @",
            Self::GifSearch => "Gợi ý và tìm kiếm ảnh động theo từ khóa",
            Self::StickerKeywords => "Gợi ý và tìm kiếm nhãn dán nhanh",
            _ => return None,
        })
    }

    pub fn is_on(self, settings: &AppSettings) -> bool {
        match self {
            Self::CloseToTray => settings.close_to_tray,
            Self::RememberLogin => settings.remember_login,
            Self::EchoCancellation => settings.echo_cancellation,
            Self::RecordCalls => settings.auto_record_calls,
            Self::OnlineStatus => settings.show_online_status,
            Self::HideTyping => settings.block_typing,
            Self::HideDelivered => settings.block_delivered,
            Self::HideSeen => settings.block_seen,
            Self::OutsidePreviews => settings.auto_load_external_previews,
            Self::SeenStatus => settings.show_seen_status,
            Self::FindByPhone => settings.allow_search_by_phone,
            Self::FriendByQr => settings.friend_src_qr,
            Self::FriendByGroup => settings.friend_src_group,
            Self::FriendByCard => settings.friend_src_card,
            Self::Animations => settings.animations_enabled,
            Self::AvatarWallpaper => settings.use_avatar_as_wallpaper,
            Self::NotificationSound => settings.play_notification_sound,
            Self::QuickMessages => settings.quick_messages_enabled,
            Self::QuickReplies => settings.quick_reply_enabled,
            Self::Markdown => settings.render_markdown,
            Self::StarBold => settings.zalo_single_star_bold,
            Self::CullRows => settings.cull_chat_rows,
            Self::DoubleClickReply => settings.double_click_to_reply,
            Self::TypingIndicator => settings.show_typing_indicator,
            Self::SuggestStickers => settings.suggest_stickers_while_typing,
            Self::SuggestMentions => settings.suggest_mentions,
            Self::GifSearch => settings.enable_gif_search,
            Self::StickerKeywords => settings.enable_sticker_keyword_search,
        }
    }

    /// Change the setting and what follows from it, in this process too.
    pub fn set(self, on: bool, settings: &mut AppSettings) {
        let value = match self {
            Self::CloseToTray => &mut settings.close_to_tray,
            Self::RememberLogin => &mut settings.remember_login,
            Self::EchoCancellation => &mut settings.echo_cancellation,
            Self::RecordCalls => &mut settings.auto_record_calls,
            Self::OnlineStatus => &mut settings.show_online_status,
            Self::HideTyping => &mut settings.block_typing,
            Self::HideDelivered => &mut settings.block_delivered,
            Self::HideSeen => &mut settings.block_seen,
            Self::OutsidePreviews => &mut settings.auto_load_external_previews,
            Self::SeenStatus => &mut settings.show_seen_status,
            Self::FindByPhone => &mut settings.allow_search_by_phone,
            Self::FriendByQr => &mut settings.friend_src_qr,
            Self::FriendByGroup => &mut settings.friend_src_group,
            Self::FriendByCard => &mut settings.friend_src_card,
            Self::Animations => &mut settings.animations_enabled,
            Self::AvatarWallpaper => &mut settings.use_avatar_as_wallpaper,
            Self::NotificationSound => &mut settings.play_notification_sound,
            Self::QuickMessages => &mut settings.quick_messages_enabled,
            Self::QuickReplies => &mut settings.quick_reply_enabled,
            Self::Markdown => &mut settings.render_markdown,
            Self::StarBold => &mut settings.zalo_single_star_bold,
            Self::CullRows => &mut settings.cull_chat_rows,
            Self::DoubleClickReply => &mut settings.double_click_to_reply,
            Self::TypingIndicator => &mut settings.show_typing_indicator,
            Self::SuggestStickers => &mut settings.suggest_stickers_while_typing,
            Self::SuggestMentions => &mut settings.suggest_mentions,
            Self::GifSearch => &mut settings.enable_gif_search,
            Self::StickerKeywords => &mut settings.enable_sticker_keyword_search,
        };
        *value = on;
        match self {
            Self::EchoCancellation => echo_cancel::set_enabled(on),
            Self::RecordCalls => call_recording::set_auto_record(on),
            Self::OutsidePreviews => external_media::set_auto_load_external(on),
            Self::HideTyping | Self::HideDelivered | Self::HideSeen => {
                settings.show_seen_status = !settings.block_seen;
                session::set_privacy_blocker(settings.block_typing, settings.block_delivered, settings.block_seen);
            }
            _ => {}
        }
    }
}

const LINUX_TRAY: &str = "Nhấn nút đóng (X) sẽ ẩn ứng dụng xuống khay hệ thống khi phiên làm việc hỗ trợ khay (X11); trên Wayland hoặc khi không có khay ứng dụng sẽ thoát (Ctrl+Q để thoát hẳn)";
const ECHO: &str =
    "Lọc tiếng loa lọt vào micro khi gọi bằng loa ngoài, để người bên kia không nghe lại tiếng của chính họ.";
const RECORDING: &str = "Lưu mọi cuộc gọi thành tệp MP3 trên máy này (kênh trái: bạn, kênh phải: người bên kia). Áp dụng từ cuộc gọi tiếp theo. Bên kia không được thông báo — hãy xin phép trước khi ghi âm.";

/// A row that picks one of a few values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Contacts,
    Language,
    Birthday,
    MessagesFrom,
    CallsFrom,
    TrayBubble,
    ExcelPaste,
    SendKey,
}

const CONTACTS: &[&str] = &["Hiển thị tất cả danh bạ", "Chỉ hiển thị bạn bè đang sử dụng Zalo"];
const LANGUAGES: &[&str] = &["Tiếng Việt", "English"];
const BIRTHDAYS: &[&str] = &["Không hiện", "Hiện ngày, tháng, năm", "Hiện ngày, tháng"];
const MESSAGES_FROM: &[&str] = &["Tất cả mọi người", "Chỉ bạn bè"];
const CALLS_FROM: &[&str] = &["Bạn bè và người lạ từng liên hệ", "Tất cả mọi người", "Chỉ bạn bè"];
const EXCEL: &[&str] = &["Dạng hình ảnh", "Dạng văn bản", "Luôn hỏi khi dán"];
const EXCEL_KEYS: [&str; 3] = ["image", "text", "ask"];
const SEND: &[&str] = &["Enter để gửi (Shift + Enter để xuống dòng)", "Ctrl + Enter để gửi (Enter để xuống dòng)"];
const SEND_KEYS: [&str; 2] = ["enter", "cmd_enter"];
const BUBBLES: [TrayBubbleMode; 3] = [TrayBubbleMode::Full, TrayBubbleMode::Simple, TrayBubbleMode::Off];

impl Choice {
    pub fn title(self) -> &'static str {
        match self {
            Self::Contacts => "Danh bạ",
            Self::Language => "Ngôn ngữ hiển thị",
            Self::Birthday => "Hiện ngày sinh",
            Self::MessagesFrom => "Cho phép nhắn tin",
            Self::CallsFrom => "Cho phép gọi điện",
            Self::TrayBubble => "Bong bóng chat ở khay hệ thống",
            Self::ExcelPaste => "Hiển thị nội dung file Excel",
            Self::SendKey => "Phím tắt gửi tin nhắn",
        }
    }

    pub fn options(self) -> Vec<&'static str> {
        match self {
            Self::Contacts => CONTACTS.to_vec(),
            Self::Language => LANGUAGES.to_vec(),
            Self::Birthday => BIRTHDAYS.to_vec(),
            Self::MessagesFrom => MESSAGES_FROM.to_vec(),
            Self::CallsFrom => CALLS_FROM.to_vec(),
            Self::TrayBubble => BUBBLES.map(TrayBubbleMode::label).to_vec(),
            Self::ExcelPaste => EXCEL.to_vec(),
            Self::SendKey => SEND.to_vec(),
        }
    }

    /// Smaller text under an option.
    pub fn option_detail(self, option: usize) -> Option<&'static str> {
        BUBBLES.get(option).filter(|_| self == Self::TrayBubble).map(|mode| mode.description())
    }

    /// `None` for a stored value that no option stands for.
    pub fn chosen(self, settings: &AppSettings) -> Option<usize> {
        let among = |options: &[&str], value: &str| options.iter().position(|option| *option == value);
        match self {
            Self::Contacts => Some(usize::from(!settings.show_all_contacts)),
            Self::Language => among(LANGUAGES, &settings.language),
            Self::Birthday => among(BIRTHDAYS, &settings.show_birthday),
            Self::MessagesFrom => among(MESSAGES_FROM, &settings.allow_message_from),
            Self::CallsFrom => among(CALLS_FROM, &settings.allow_call_from),
            Self::TrayBubble => BUBBLES.iter().position(|mode| *mode == settings.tray_bubble_mode),
            Self::ExcelPaste => among(&EXCEL_KEYS, &settings.excel_paste_mode),
            Self::SendKey => among(&SEND_KEYS, &settings.send_message_key),
        }
    }

    pub fn pick(self, option: usize, settings: &mut AppSettings) {
        let store = |options: &[&str], value: &mut String| {
            if let Some(option) = options.get(option) {
                *value = (*option).to_owned();
            }
        };
        match self {
            Self::Contacts => settings.show_all_contacts = option == 0,
            Self::Language => store(LANGUAGES, &mut settings.language),
            Self::Birthday => store(BIRTHDAYS, &mut settings.show_birthday),
            Self::MessagesFrom => store(MESSAGES_FROM, &mut settings.allow_message_from),
            Self::CallsFrom => store(CALLS_FROM, &mut settings.allow_call_from),
            Self::TrayBubble => {
                settings.tray_bubble_mode = BUBBLES.get(option).copied().unwrap_or(settings.tray_bubble_mode);
            }
            Self::ExcelPaste => store(&EXCEL_KEYS, &mut settings.excel_paste_mode),
            Self::SendKey => store(&SEND_KEYS, &mut settings.send_message_key),
        }
    }
}

/// A row with a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slider {
    MicGain,
    /// In percent.
    TextSize,
    AnimationSpeed,
    WheelSpeed,
    TrackpadSpeed,
}

impl Slider {
    pub fn title(self) -> &'static str {
        match self {
            Self::MicGain => "Âm lượng thu âm",
            Self::TextSize => "Tỷ lệ tùy chỉnh",
            Self::AnimationSpeed => "Tốc độ chuyển động",
            Self::WheelSpeed => "Tốc độ cuộn chuột",
            Self::TrackpadSpeed => "Tốc độ cuộn trackpad",
        }
    }

    /// Least, greatest and step.
    pub fn range(self) -> (f32, f32, f32) {
        match self {
            Self::MicGain => (0.0, 200.0, 5.0),
            Self::TextSize => (80.0, 140.0, 5.0),
            Self::AnimationSpeed => (0.5, 2.0, 0.05),
            Self::WheelSpeed | Self::TrackpadSpeed => (0.5, 4.0, 0.1),
        }
    }

    pub fn value(self, settings: &AppSettings) -> f32 {
        match self {
            Self::MicGain => settings.mic_gain_percent as f32,
            Self::TextSize => (settings.font_scale * 100.0).round(),
            Self::AnimationSpeed => settings.normalized_animation_speed(),
            Self::WheelSpeed => settings.scroll_speed,
            Self::TrackpadSpeed => settings.trackpad_scroll_speed,
        }
    }

    /// The value as shown beside the slider.
    pub fn text(self, settings: &AppSettings) -> String {
        let value = self.value(settings);
        match self {
            Self::MicGain | Self::TextSize => format!("{value:.0}%"),
            Self::AnimationSpeed => format!("{value:.2}x"),
            Self::WheelSpeed | Self::TrackpadSpeed => format!("{value:.1}x"),
        }
    }

    /// The value at `part` (0 to 1) of the way along the slider.
    pub fn value_at(self, part: f32) -> f32 {
        let (min, max, step) = self.range();
        let raw = min + part.clamp(0.0, 1.0) * (max - min);
        ((raw / step).round() * step).max(min).min(max)
    }

    pub fn set(self, value: f32, settings: &mut AppSettings) {
        match self {
            Self::MicGain => {
                settings.mic_gain_percent = value.round().clamp(0.0, 200.0) as u32;
                media::set_mic_gain_percent(settings.mic_gain_percent);
            }
            Self::TextSize => settings.font_scale = value.round() / 100.0,
            Self::AnimationSpeed => {
                settings.animation_speed = (value * 20.0).round() / 20.0;
                settings.animation_speed = settings.normalized_animation_speed();
            }
            Self::WheelSpeed => settings.scroll_speed = value,
            Self::TrackpadSpeed => settings.trackpad_scroll_speed = value,
        }
    }
}

/// Text sizes offered as buttons.
pub const TEXT_SIZES: [(&str, f32); 4] = [("90%", 0.90), ("100%", 1.00), ("110%", 1.10), ("125%", 1.25)];
/// Animation speeds offered as buttons.
pub const ANIMATION_SPEEDS: [(&str, f32); 3] = [("0.75x Chậm", 0.75), ("1.0x Chuẩn", 1.0), ("1.5x Nhanh", 1.5)];
/// Keys and names of the offered light and dark modes.
pub const THEME_MODES: [(&str, &str); 3] = [("light", "Sáng"), ("dark", "Tối"), ("system", "Hệ thống")];

pub fn is_text_size(settings: &AppSettings, size: f32) -> bool {
    (settings.font_scale - size).abs() < 0.01
}

pub fn is_animation_speed(settings: &AppSettings, speed: f32) -> bool {
    (settings.animation_speed - speed).abs() < 0.05
}

const FONTS: [(&str, &str); 5] = [
    ("default", "Be Vietnam Pro (tích hợp sẵn)"),
    ("open_sans", "Open Sans"),
    ("segoe_ui", "Segoe UI"),
    ("arial", "Arial"),
    ("tahoma", "Tahoma"),
];

/// Keys and names of the typefaces on offer.
pub fn font_choices() -> Vec<(&'static str, String)> {
    let system = match crate::system_font::system_ui_font() {
        Some(files) => format!("Theo hệ thống ({})", files.family),
        None => "Theo hệ thống".to_owned(),
    };
    let bundled = FONTS.map(|(key, name)| (key, name.to_owned()));
    std::iter::once((DEFAULT_FONT_CHOICE, system)).chain(bundled).collect()
}

/// Key in [`font_choices`] of the stored typeface.
pub fn font_choice(settings: &AppSettings) -> &'static str {
    match settings.font_family.as_str() {
        "system" => DEFAULT_FONT_CHOICE,
        "segoe" => "segoe_ui",
        stored => FONTS.iter().find(|(key, _)| *key == stored).map_or("default", |(key, _)| key),
    }
}

/// A color the user may change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomColor {
    Primary,
    Accent,
    BubbleOut,
    BubbleIn,
}

impl CustomColor {
    pub const ALL: [Self; 4] = [Self::Primary, Self::Accent, Self::BubbleOut, Self::BubbleIn];

    pub fn title(self) -> &'static str {
        match self {
            Self::Primary => "Màu chủ đạo",
            Self::Accent => "Màu điểm nhấn & trạng thái",
            Self::BubbleOut => "Bong bóng tin nhắn gửi đi",
            Self::BubbleIn => "Bong bóng tin nhắn nhận",
        }
    }

    /// The color set by the user, as `#RRGGBB`.
    pub fn stored(self, settings: &AppSettings) -> Option<&str> {
        let color = match self {
            Self::Primary => &settings.custom_primary_color,
            Self::Accent => &settings.custom_accent_color,
            Self::BubbleOut => &settings.custom_bubble_out_bg,
            Self::BubbleIn => &settings.custom_bubble_in_bg,
        };
        color.as_deref()
    }

    /// The color set by the user, when it can be read.
    pub fn custom(self, settings: &AppSettings) -> Option<Rgba> {
        self.stored(settings).and_then(parse_hex_color)
    }

    /// The color in use without one set by the user.
    pub fn of<C: Copy>(self, palette: &ThemePalette<C>) -> C {
        match self {
            Self::Primary => palette.primary,
            Self::Accent => palette.accent_online,
            Self::BubbleOut => palette.bubble_out_bg,
            Self::BubbleIn => palette.bubble_in_bg,
        }
    }

    /// `None` goes back to the built-in color.
    pub fn set(self, color: Option<Rgba>, settings: &mut AppSettings) {
        let value = match self {
            Self::Primary => &mut settings.custom_primary_color,
            Self::Accent => &mut settings.custom_accent_color,
            Self::BubbleOut => &mut settings.custom_bubble_out_bg,
            Self::BubbleIn => &mut settings.custom_bubble_in_bg,
        };
        *value = color.map(format_hex_color);
    }
}

/// Text and time on a sample bubble of a color.
pub fn sample_inks([r, g, b, _]: Rgba, outgoing: bool) -> (Rgb, Rgb) {
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b) > 140.0;
    match (light, outgoing) {
        (true, false) => (fixed::PREVIEW_TEXT_ON_LIGHT, fixed::PREVIEW_IN_META_ON_LIGHT),
        (true, true) => (fixed::PREVIEW_TEXT_ON_LIGHT, fixed::PREVIEW_OUT_META_ON_LIGHT),
        (false, false) => (fixed::PREVIEW_IN_TEXT_ON_DARK, fixed::PREVIEW_IN_META_ON_DARK),
        (false, true) => (fixed::PREVIEW_OUT_TEXT_ON_DARK, fixed::PREVIEW_OUT_META_ON_DARK),
    }
}

/// Typeface, sizes and colors as after installing.
pub fn reset_appearance(settings: &mut AppSettings) {
    settings.font_family = DEFAULT_FONT_CHOICE.to_owned();
    settings.font_scale = 1.0;
    settings.conversation_density = ConversationDensity::Standard;
    for color in CustomColor::ALL {
        color.set(None, settings);
    }
}

/// Target language of translations as stored: a lower-case code.
pub fn language_code(typed: &str) -> String {
    match typed.trim() {
        "" => "vi".to_owned(),
        code => code.to_ascii_lowercase(),
    }
}

/// Most ready answers to a declined call, and the most characters in one.
pub const MAX_QUICK_REPLIES: usize = 5;
pub const MAX_QUICK_REPLY_CHARS: usize = 120;

/// Add a ready answer. Returns whether there was text and room.
pub fn add_quick_reply(typed: &str, settings: &mut AppSettings) -> bool {
    let text = typed.trim();
    let fits = !text.is_empty() && settings.quick_reply_items.len() < MAX_QUICK_REPLIES;
    if fits {
        settings.quick_reply_items.push(text.chars().take(MAX_QUICK_REPLY_CHARS).collect());
    }
    fits
}

pub fn reset_quick_replies(settings: &mut AppSettings) {
    settings.quick_reply_items = default_quick_reply_items();
}
