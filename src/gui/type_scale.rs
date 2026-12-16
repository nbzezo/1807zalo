//! Type scale for the egui desktop UI (UI/UX plan, wave 2): five text roles plus named
//! exceptions, each with a fixed size and line height in egui points. Pure data, no egui
//! dependency, so `tests/type_scale_regressions.rs` can check the scale directly. Widgets turn a
//! role into a `FontId` through `theme::role_font` / `RichText::role`; the user's "Cỡ chữ"
//! setting scales everything uniformly through `ctx.set_zoom_factor`.

/// Semantic text role. Widgets pick a role, never a raw point size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// Times, delivery status, badges, group tags, sidebar section headers.
    Caption,
    /// Message previews, tabs, sender names, secondary text that carries meaning.
    Label,
    /// Bubble text, composer, search box, conversation names, navigation items.
    Body,
    /// Conversation name in the chat header, dialog titles.
    Title,
    /// Settings page titles, empty states, QR login.
    Heading,
    /// Messages made only of emoji.
    EmojiJumbo,
    /// Letter avatars; callers usually scale this with the avatar radius.
    AvatarInitial,
    /// Code blocks and other monospace text.
    Mono,
}

/// Smallest size any reading text may use.
pub const MIN_TEXT_SIZE: f32 = 11.0;

/// Every role, in declaration order.
pub const ALL_ROLES: [TextRole; 8] = [
    TextRole::Caption,
    TextRole::Label,
    TextRole::Body,
    TextRole::Title,
    TextRole::Heading,
    TextRole::EmojiJumbo,
    TextRole::AvatarInitial,
    TextRole::Mono,
];

/// The five reading roles, smallest first.
pub const READING_ROLES: [TextRole; 5] = [
    TextRole::Caption,
    TextRole::Label,
    TextRole::Body,
    TextRole::Title,
    TextRole::Heading,
];

/// Font size of a role, in egui points (before the user's zoom factor).
pub const fn size(role: TextRole) -> f32 {
    match role {
        TextRole::Caption => 11.0,
        TextRole::Label => 12.0,
        TextRole::Body => 13.5,
        TextRole::Title => 15.0,
        TextRole::Heading => 18.0,
        TextRole::EmojiJumbo => 36.0,
        TextRole::AvatarInitial => 13.0,
        TextRole::Mono => 12.5,
    }
}

/// Line height of a role, in egui points.
pub const fn line_height(role: TextRole) -> f32 {
    match role {
        TextRole::Caption => 15.0,
        TextRole::Label => 16.0,
        TextRole::Body => 19.0,
        TextRole::Title => 20.0,
        TextRole::Heading => 24.0,
        TextRole::EmojiJumbo => 48.0,
        TextRole::AvatarInitial => 17.0,
        TextRole::Mono => 17.0,
    }
}

/// Role that replaces a legacy hard-coded point size, by size alone. The 11–11.8 band defaults
/// to `Caption` (metadata); the migration promotes it to `Label` where the text carries meaning.
pub fn map_legacy_size(px: f32) -> TextRole {
    if px < 12.0 {
        TextRole::Caption
    } else if px < 13.0 {
        TextRole::Label
    } else if px < 14.5 {
        TextRole::Body
    } else if px < 17.0 {
        TextRole::Title
    } else {
        TextRole::Heading
    }
}
