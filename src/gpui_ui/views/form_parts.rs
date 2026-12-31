//! Parts that the windows with a form share: the name of a field, a switch with its words and the
//! row of buttons at the end.

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Window,
};

use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Width of a window that wants `widest`: the main window has a margin on both sides of it.
pub(super) fn room_for(widest: f32, window: &Window) -> f32 {
    (view_size(window).0 - 72.0).clamp(240.0, widest.max(240.0))
}

/// Name of a field, above it.
pub(super) fn field_name(text: impl Into<SharedString>, cx: &App) -> Div {
    div().role_text(TextRole::Label).strong().text_color(palette(cx).text_secondary).child(text.into())
}

/// `field` below its name.
pub(super) fn named_field(name: impl Into<SharedString>, field: impl IntoElement, cx: &App) -> Div {
    div().flex().flex_col().gap(pt(5.0)).child(field_name(name, cx)).child(field)
}

/// Small words that explain what is above them.
pub(super) fn about(text: impl Into<SharedString>, cx: &App) -> Div {
    div().role_text(TextRole::Label).text_color(palette(cx).text_secondary).child(text.into())
}

/// A switch at the right of its words. `sub` says what it means.
pub(super) fn switch_row(
    id: impl Into<ElementId>,
    name: &'static str,
    sub: Option<&'static str>,
    on: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let pal = palette(cx);
    let words = div()
        .flex_1()
        .min_w_0()
        .child(div().role_text(TextRole::Body).text_color(pal.text_primary).child(name))
        .children(sub.map(|sub| div().role_text(TextRole::Label).text_color(pal.text_secondary).child(sub)));
    div().flex().items_center().gap(pt(10.0)).child(words).child(Toggle::switch(id, name, on, on_change))
}

/// A small cross inside a field.
pub(super) fn cross(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let pal = palette(cx);
    Press::new(id, name)
        .radius(6.0)
        .on_click(Some(Rc::new(on_click)))
        .render(window, cx)
        .flex_none()
        .size(pt(20.0))
        .justify_center()
        .text_color(pal.text_muted)
        .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
        .child(icon(lucide::X, 13.0))
        .into_any_element()
}

/// Buttons at the right end of a form.
pub(super) fn buttons(all: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let all = all.into_iter().map(IntoElement::into_any_element);
    div().flex().flex_wrap().justify_end().gap(pt(8.0)).pt(pt(4.0)).children(all)
}

/// Chips that stand side by side and go to the next line where there is no room.
pub(super) fn chips(all: impl IntoIterator<Item = impl IntoElement>) -> Div {
    let all = all.into_iter().map(IntoElement::into_any_element);
    div().flex().flex_wrap().gap(pt(6.0)).children(all)
}
