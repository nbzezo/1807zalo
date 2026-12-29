//! Round search field above the conversation list.

use std::rc::Rc;

use gpui::{
    div, App, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
};
use gpui_component::input::{Input, InputState};

use super::press::{ClickHandler, Press};
use super::tooltip;
use crate::gpui_ui::fonts;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

#[derive(IntoElement)]
pub struct SearchBox {
    state: Entity<InputState>,
    name: SharedString,
    hint: SharedString,
}

impl SearchBox {
    /// `name` is what a screen reader says, `hint` the tooltip; the placeholder belongs to `state`.
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>, hint: impl Into<SharedString>) -> Self {
        Self { state: state.clone(), name: name.into(), hint: hint.into() }
    }
}

impl RenderOnce for SearchBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let focused = self.state.focus_handle(cx).is_focused(window);
        let filled = !self.state.read(cx).value().is_empty();
        let border = if focused { 1.3 } else { 1.0 };
        let line = match (focused, filled) {
            (true, _) => pal.primary.opacity(0.9),
            (false, true) => pal.primary.opacity(0.65),
            (false, false) => pal.bg_input,
        };
        let height = type_scale::size(TextRole::Body) * fonts::line_ratio();
        let input = Input::new(&self.state).appearance(false).aria_label(self.name);
        let input = Styled::h(input, pt(height)).p(pt(0.0)).role_text(TextRole::Body);
        let text = div()
            .id("search-text")
            .absolute()
            .left(pt(32.5 - border))
            .right(pt(if filled { 28.0 } else { 10.0 } - border))
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .child(input);
        let clear = filled.then(|| {
            let state = self.state.clone();
            let click: ClickHandler =
                Rc::new(move |_, window, cx| state.update(cx, |state, cx| state.set_value("", window, cx)));
            let button = Press::new("search-clear", "Xóa tìm kiếm")
                .tooltip(Some("Xóa tìm kiếm".into()))
                .radius(9.0)
                .on_click(Some(click))
                .render(window, cx);
            button
                .absolute()
                .right(pt(6.0 - border))
                .top(pt(7.0 - border))
                .size(pt(18.0))
                .justify_center()
                .text_color(pal.text_muted)
                .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
                .child(icon(lucide::X, 11.5))
        });
        let glyph = icon(lucide::SEARCH, 13.5).absolute().left(pt(16.0 - 6.75 - border));
        let ink = if focused || filled { pal.primary_hover } else { pal.text_muted };
        div()
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(pt(32.0))
            .rounded(pt(16.0))
            .bg(pal.bg_input)
            .border(pt(border))
            .border_color(line)
            .text_color(pal.text_primary)
            .child(glyph.text_color(ink).top(pt(16.0 - 6.75 - border - 13.5 * 0.1325)))
            .child(tooltip::attach(text, "search-text".into(), self.hint, window, cx))
            .children(clear)
    }
}
