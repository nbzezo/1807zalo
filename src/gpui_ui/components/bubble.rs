//! Shell of a chat bubble: fill, corners, padding and a border where the user's theme has one.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Styled};

use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, Palette};
use crate::ui_core::appearance::ConversationDensity;
use crate::ui_core::bubble::RADIUS;
use crate::ui_core::type_scale::TextRole;

/// Palette for what is drawn inside a bubble.
pub fn bubble_palette(outgoing: bool, cx: &App) -> Palette {
    let pal = palette(cx);
    if outgoing {
        pal.on_outgoing_bubble()
    } else {
        pal
    }
}

pub fn bubble(outgoing: bool, density: ConversationDensity, cx: &App) -> Div {
    let pal = palette(cx);
    let (pad_x, pad_y) = density.bubble_padding();
    let outlined = !outgoing && pal.bubble_in_border != pal.bubble_in_bg;
    let edge = if outlined { 1.0 } else { 0.0 };
    div()
        .flex()
        .flex_col()
        .px(pt(pad_x - edge))
        .py(pt(pad_y - edge))
        .rounded(pt(RADIUS))
        .role_text(TextRole::Body)
        .map(|el| {
            if outgoing {
                el.bg(pal.bubble_out_bg).text_color(pal.bubble_out_text)
            } else {
                el.bg(pal.bubble_in_bg).text_color(pal.bubble_in_text)
            }
        })
        .when(outlined, |el| el.border(pt(1.0)).border_color(pal.bubble_in_border))
}
