//! Small square box with a text after it.

use gpui::accesskit::Role;
use gpui::{div, App, Div, ElementId, Hsla, ParentElement, SharedString, Stateful, Styled, Window};

use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;

/// `dot`: the color of a label, shown before the box.
pub(in crate::gpui_ui) fn check_box(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on: bool,
    dot: Option<Hsla>,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (pal, name) = (palette(cx), name.into());
    let check = div().flex().flex_none().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
    let check = check.border(pt(1.0)).border_color(pal.text_secondary).text_color(pal.text_primary);
    let check = check.children(on.then(|| icon(lucide::CHECK, 11.0)));
    let dot = dot
        .map(|color| div().flex_none().w(pt(16.0)).pl(pt(2.0)).child(div().size(pt(8.0)).rounded(pt(4.0)).bg(color)));
    Press::new(id, name.clone())
        .toggle(Role::CheckBox, on)
        .on_click(Some(on_click))
        .render(window, cx)
        .h(pt(20.0))
        .gap(pt(4.0))
        .whitespace_nowrap()
        .children(dot)
        .child(check)
        .child(div().min_w_0().truncate().child(name))
}
