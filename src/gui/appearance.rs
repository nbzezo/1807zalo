//! Appearance preferences shared by the settings modal, the sidebar and the message stream:
//! the default font choice and the conversation density levels.

/// Font choice key that follows the operating system's UI font.
pub const DEFAULT_FONT_CHOICE: &str = "system";

/// Move a pre-existing `"default"` (bundled Be Vietnam Pro) choice to the system font once.
///
/// Returns the font choice to use and whether the one-time migration is now recorded.
/// Explicit choices such as `"arial"` or a custom path are kept untouched.
pub fn migrate_font_choice(current: &str, already_migrated: bool) -> (String, bool) {
    if already_migrated {
        return (current.to_string(), true);
    }
    let trimmed = current.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
        (DEFAULT_FONT_CHOICE.to_string(), true)
    } else {
        (current.to_string(), true)
    }
}

/// How tightly the conversation list and the message stream are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationDensity {
    /// More rows and messages per screen.
    Compact,
    /// The original layout.
    #[default]
    Standard,
    /// Larger rows, avatars and gaps.
    Comfortable,
}

/// Vertical size of the reference row the sidebar text offsets were designed for.
const STANDARD_ROW_HEIGHT: f32 = 58.0;

impl ConversationDensity {
    /// Every level, in the order the settings picker shows them.
    pub const ALL: [ConversationDensity; 3] = [
        ConversationDensity::Compact,
        ConversationDensity::Standard,
        ConversationDensity::Comfortable,
    ];

    /// Vietnamese label for the settings picker.
    pub fn label(self) -> &'static str {
        match self {
            ConversationDensity::Compact => "Gọn",
            ConversationDensity::Standard => "Tiêu chuẩn",
            ConversationDensity::Comfortable => "Thoáng",
        }
    }

    /// Vietnamese one-line description for the settings picker.
    pub fn description(self) -> &'static str {
        match self {
            ConversationDensity::Compact => "Hiển thị nhiều hội thoại và tin nhắn hơn trên một màn hình",
            ConversationDensity::Standard => "Cân bằng giữa mật độ và độ dễ đọc",
            ConversationDensity::Comfortable => "Dòng cao, avatar lớn, khoảng cách rộng dễ nhìn",
        }
    }

    /// Height of one conversation row in the sidebar (`rail` = icon-only sidebar).
    pub fn sidebar_row_height(self, rail: bool) -> f32 {
        match (self, rail) {
            (ConversationDensity::Compact, true) => 44.0,
            (ConversationDensity::Compact, false) => 48.0,
            (ConversationDensity::Standard, true) => 50.0,
            (ConversationDensity::Standard, false) => STANDARD_ROW_HEIGHT,
            (ConversationDensity::Comfortable, true) => 56.0,
            (ConversationDensity::Comfortable, false) => 68.0,
        }
    }

    /// Avatar radius inside a conversation row.
    pub fn sidebar_avatar_radius(self, rail: bool) -> f32 {
        match (self, rail) {
            (ConversationDensity::Compact, true) => 17.0,
            (ConversationDensity::Compact, false) => 18.0,
            (ConversationDensity::Standard, true) => 19.0,
            (ConversationDensity::Standard, false) => 22.0,
            (ConversationDensity::Comfortable, true) => 21.0,
            (ConversationDensity::Comfortable, false) => 25.0,
        }
    }

    /// Offset added to the standard row's text baselines so the two text lines stay centred.
    pub fn sidebar_text_offset(self) -> f32 {
        (self.sidebar_row_height(false) - STANDARD_ROW_HEIGHT) * 0.5
    }

    /// Gap below a message: `same_cluster` = next message is from the same sender,
    /// `card` = this message carries a reaction badge or a rich card.
    pub fn message_gap(self, same_cluster: bool, card: bool) -> f32 {
        let (tight, card_gap, sender_change) = match self {
            ConversationDensity::Compact => (2.0, 6.0, 10.0),
            ConversationDensity::Standard => (6.0, 10.0, 16.0),
            ConversationDensity::Comfortable => (9.0, 13.0, 22.0),
        };
        match (same_cluster, card) {
            (true, true) => card_gap,
            (true, false) => tight,
            (false, _) => sender_change,
        }
    }

    /// Inner padding `(horizontal, vertical)` of a text bubble.
    pub fn bubble_padding(self) -> (f32, f32) {
        match self {
            ConversationDensity::Compact => (10.0, 6.0),
            ConversationDensity::Standard => (12.0, 10.0),
            ConversationDensity::Comfortable => (14.0, 12.0),
        }
    }

    /// Store the active density for widgets that only receive an `eframe::egui::Context`.
    pub fn store(self, ctx: &eframe::egui::Context) {
        ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(DENSITY_KEY), self));
    }

    /// Read the density stored by [`ConversationDensity::store`] (standard when unset).
    pub fn current(ctx: &eframe::egui::Context) -> Self {
        ctx.data(|d| d.get_temp::<ConversationDensity>(eframe::egui::Id::new(DENSITY_KEY)))
            .unwrap_or_default()
    }
}

const DENSITY_KEY: &str = "conversation_density";
