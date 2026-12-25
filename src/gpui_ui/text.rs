//! Text styles: roles of the shared type scale and icons of the Lucide font.

use gpui::{div, Div, FontWeight, ParentElement, SharedString, Styled};

use super::fonts;
use super::theme::pt;
use crate::ui_core::type_scale::{self, TextRole};

pub trait TextRoleExt: Styled {
    /// Size and line height of a role.
    fn role_text(self, role: TextRole) -> Self {
        self.sized_text(type_scale::size(role))
    }

    /// Text whose size follows another measure, such as an avatar's initials.
    fn sized_text(self, size: f32) -> Self {
        self.text_size(pt(size)).line_height(pt(size * fonts::line_ratio()))
    }

    /// The one emphasis weight of the interface, `Weight::SemiBold` in egui. A colored
    /// `RichText::strong()` there is plain text, not this.
    fn strong(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }
}

impl<T: Styled> TextRoleExt for T {}

/// How far icons sit above the middle of their box, relative to their size. egui centers the text
/// line around an icon, not the glyph, and the interface keeps that look.
const ICON_RISE: f32 = 0.1325;

/// One Lucide glyph, centered in a square of `size` points. It takes the text color around it.
pub fn icon(glyph: impl Into<SharedString>, size: f32) -> Div {
    div()
        .relative()
        .top(pt(-size * ICON_RISE))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(size))
        .font_family(fonts::ICONS)
        .font_weight(FontWeight::NORMAL)
        .text_size(pt(size))
        .line_height(pt(size))
        .child(glyph.into())
}
