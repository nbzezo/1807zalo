//! Shell of a chat bubble: fill, border, corners, padding and shadow.

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, Styled, Window};

use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{bubble_shadow, palette, pt, Palette};
use crate::ui_core::appearance::ConversationDensity;
use crate::ui_core::bubble::cluster_corners;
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

/// `continues_cluster`: the previous message is from the same sender.
pub fn bubble(
    outgoing: bool,
    continues_cluster: bool,
    density: ConversationDensity,
    window: &Window,
    cx: &App,
) -> Div {
    let pal = palette(cx);
    let [top_left, top_right, bottom_right, bottom_left] =
        cluster_corners(outgoing, continues_cluster).map(|radius| pt(f32::from(radius)));
    let (pad_x, pad_y) = density.bubble_padding();
    let outlined = !outgoing && pal.bubble_in_border != pal.bubble_in_bg;
    let edge = if outlined { 1.0 } else { 0.0 };
    div()
        .flex()
        .flex_col()
        .px(pt(pad_x - edge))
        .py(pt(pad_y - edge))
        .rounded_tl(top_left)
        .rounded_tr(top_right)
        .rounded_br(bottom_right)
        .rounded_bl(bottom_left)
        .shadow(bubble_shadow(&pal, outgoing, window))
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
