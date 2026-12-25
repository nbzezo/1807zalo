//! Letter avatars and count pills.

use gpui::{div, App, Div, Hsla, ParentElement, Styled};

use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, white};
use crate::ui_core::avatar;
use crate::ui_core::palette::PaletteColor;
use crate::ui_core::count_pill::{BADGE_PILL_HEIGHT, BADGE_PILL_PAD_X};
use crate::ui_core::type_scale::TextRole;

/// Disc with the initials of a contact or group that has no photo.
pub fn avatar(name: &str, is_group: bool, diameter: f32) -> Div {
    let radius = diameter * 0.5;
    let [r, g, b] = avatar::color(name, is_group);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(diameter))
        .rounded(pt(radius))
        .bg(Hsla::from_rgba([r, g, b, u8::MAX]))
        .sized_text(avatar::label_size(radius))
        .text_color(white())
        .child(avatar::label(name, radius))
}

/// Unread count ("9+", "99+"), as wide as its label needs.
pub fn count_pill(label: impl Into<gpui::SharedString>, cx: &App) -> Div {
    let pal = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(pt(BADGE_PILL_HEIGHT))
        .min_w(pt(BADGE_PILL_HEIGHT))
        .px(pt(BADGE_PILL_PAD_X))
        .rounded(pt(BADGE_PILL_HEIGHT * 0.5))
        .role_text(TextRole::Caption)
        .bg(pal.primary)
        .text_color(pal.primary_fg)
        .child(label.into())
}
