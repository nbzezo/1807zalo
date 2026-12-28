//! Floating surfaces: the shared card and popovers under a control.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, div, px, Anchor, AnyElement, App, Bounds, Div, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::{FocusTrapElement, Selectable};

use crate::gpui_ui::shortcuts::OpenPage;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::ui_core::type_scale::TextRole;

/// Closest a floating surface gets to the window edge.
pub(super) const SCREEN_MARGIN: f32 = 4.0;
/// Drawing order above the page: menus, then toasts, then tooltips.
/// `gpui-component` draws its popovers at 100, and either can open inside one.
pub(in crate::gpui_ui) const MENU_PRIORITY: usize = 110;
/// Questions over the whole window that a page asks itself.
pub(in crate::gpui_ui) const DIALOG_PRIORITY: usize = 113;
pub(in crate::gpui_ui) const TOAST_PRIORITY: usize = 115;
pub(super) const TOOLTIP_PRIORITY: usize = 120;
pub(super) const BORDER: f32 = 1.0;
/// Room around the rows of a popover, inside its border.
pub(in crate::gpui_ui) const POPOVER_PAD: f32 = 5.0;
/// The same for right-click menus, dropdown lists and tooltips.
pub(super) const MENU_PAD: f32 = 6.0;

/// Where a control that opens a popup was drawn last.
pub(super) type Place = Rc<Cell<Bounds<Pixels>>>;

/// The place of the control `id`, which has [`measure`] as a child.
pub(super) fn place_of(id: &ElementId, window: &mut Window, cx: &mut App) -> Place {
    window.use_keyed_state((id.clone(), "place"), cx, |_, _| Place::default()).read(cx).clone()
}

pub(super) fn measure(place: Place) -> impl IntoElement {
    canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {}).absolute().inset_0()
}

/// A popup of this `height` opens below its control, or above where it fits only there.
pub(super) fn popup_anchor(place: &Place, height: f32, window: &Window) -> Anchor {
    let (control, height) = (place.get(), pt_px(height, window));
    let below = control.bottom() + height <= window.viewport_size().height;
    if below || control.top() < height {
        Anchor::TopLeft
    } else {
        Anchor::BottomLeft
    }
}

/// Closes the popup it was given to.
pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// Marks where the keys go while a menu is open.
const MENU_CONTEXT: &str = "zalo_menu";

/// Whether an open menu has the keys.
pub fn menu_has_focus(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains(MENU_CONTEXT))
}

/// Card of menus, popovers and tooltips.
pub(in crate::gpui_ui) fn surface(pad: f32, window: &Window, cx: &App) -> Div {
    let pal = palette(cx);
    div()
        .flex()
        .flex_col()
        .p(pt(pad))
        .bg(pal.bg_elevated)
        .border(pt(BORDER))
        .border_color(pal.border)
        .rounded(pt(10.0))
        .shadow(popup_shadow(&pal, window))
        .role_text(TextRole::Body)
        .text_color(pal.text_primary)
        .key_context(MENU_CONTEXT)
        // An open menu keeps the page behind it.
        .on_action(|_: &OpenPage, _, _| {})
}

/// Up and Down move between the rows of `menu` and wrap around at its ends.
pub(in crate::gpui_ui) fn arrow_keys(menu: &FocusHandle, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let down = match event.keystroke.key.as_str() {
        "down" => true,
        "up" => false,
        _ => return,
    };
    cx.stop_propagation();
    let on_a_row = |window: &Window, cx: &App| menu.contains_focused(window, cx) && !menu.is_focused(window);
    if down {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
    if on_a_row(window, cx) {
        return;
    }
    menu.focus(window, cx);
    window.focus_next(cx);
    if down || !on_a_row(window, cx) {
        return;
    }
    let first = window.focused(cx);
    let mut last = first.clone();
    loop {
        window.focus_next(cx);
        let next = window.focused(cx);
        if next == first || !on_a_row(window, cx) {
            break;
        }
        last = next;
    }
    if let Some(last) = last {
        last.focus(window, cx);
    }
}

/// Card whose rows are at least `min_width` wide under `trigger`, opened by clicking it. A click outside or Escape
/// closes it; rows close it through the [`Close`] they get.
pub fn popover(
    id: impl Into<ElementId>,
    trigger: impl Selectable + IntoElement + 'static,
    min_width: f32,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Popover {
    padded_popover(id, trigger, POPOVER_PAD, min_width, rows)
}

pub(super) fn padded_popover(
    id: impl Into<ElementId>,
    trigger: impl Selectable + IntoElement + 'static,
    pad: f32,
    min_width: f32,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Popover {
    let id = id.into();
    let rows_id = (id.clone(), "rows");
    Popover::new(id).appearance(false).offset(px(0.0)).trigger(trigger).content(move |_, window, cx| {
        let popup = cx.entity();
        let close: Close = Rc::new(move |window, cx| popup.update(cx, |popup, cx| popup.dismiss(window, cx)));
        let rows = rows(&close, window, cx);
        // Lives as long as the popover is open, so each opening starts above the first row.
        let focus = window.use_keyed_state(rows_id.clone(), cx, |window, cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            focus
        });
        let focus = focus.read(cx).clone();
        let menu = focus.clone();
        surface(pad, window, cx)
            .occlude()
            .min_w(pt(min_width + 2.0 * (pad + BORDER)))
            .track_focus(&focus)
            .on_key_down(move |event, window, cx| arrow_keys(&menu, event, window, cx))
            .children(rows)
            .focus_trap("popover-trap", &focus)
    })
}
