//! Small square box with a text after it.

use gpui::accesskit::Role;
use gpui::{div, App, Div, ElementId, Hsla, InteractiveElement, ParentElement, SharedString, Stateful, Styled, Window};

use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;

/// Names the box for its outline under the pointer.
const GROUP: &str = "check-box";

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
    let edge = palette(cx).text_secondary;
    draw(id.into(), name.into(), (on, 11.0, edge, edge), dot, on_click, window, cx)
}

/// The same with the outline of a button, for the cards of the settings.
pub(in crate::gpui_ui) fn faint_check_box(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    on: bool,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    draw(id.into(), name.into(), (on, 13.0, pal.border, pal.primary), None, on_click, window, cx)
}

/// `mark`: size of the check mark. `edge` and `over`: colors of the outline, the second under the pointer.
fn draw(
    id: ElementId,
    name: SharedString,
    (on, mark, edge, over): (bool, f32, Hsla, Hsla),
    dot: Option<Hsla>,
    on_click: ClickHandler,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let pal = palette(cx);
    let check = div().flex().flex_none().items_center().justify_center().size(pt(14.0)).rounded(pt(4.0));
    let check = check.border(pt(1.0)).border_color(edge).text_color(pal.text_primary);
    let check = check.group_hover(GROUP, |style| style.border_color(over));
    let check = check.children(on.then(|| icon(lucide::CHECK, mark)));
    let dot = dot
        .map(|color| div().flex_none().w(pt(16.0)).pl(pt(2.0)).child(div().size(pt(8.0)).rounded(pt(4.0)).bg(color)));
    Press::new(id, name.clone())
        .toggle(Role::CheckBox, on)
        .on_click(Some(on_click))
        .render(window, cx)
        .group(GROUP)
        .h(pt(20.0))
        .gap(pt(4.0))
        .whitespace_nowrap()
        .children(dot)
        .child(check)
        .child(div().min_w_0().truncate().child(name))
}
