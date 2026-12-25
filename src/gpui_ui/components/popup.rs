//! Floating surfaces: the shared card, popovers under a control and right-click menus.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, px, AnyElement, App, Div, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Pixels, Point, RenderOnce, Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::{FocusTrapElement, Selectable};

use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::ui_core::type_scale::TextRole;

/// Closest a floating surface gets to the window edge.
pub(super) const SCREEN_MARGIN: f32 = 4.0;
/// Drawing order above the page: menus, then toasts, then tooltips.
/// `gpui-component` draws its popovers at 100, and either can open inside one.
const MENU_PRIORITY: usize = 110;
pub(in crate::gpui_ui) const TOAST_PRIORITY: usize = 115;
pub(super) const TOOLTIP_PRIORITY: usize = 120;
const BORDER: f32 = 1.0;
/// Room around the rows of a popover, inside its border.
pub(super) const POPOVER_PAD: f32 = 5.0;
/// The same for right-click menus, dropdown lists and tooltips.
pub(super) const MENU_PAD: f32 = 6.0;

/// Closes the popup it was given to.
pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// Card of menus, popovers and tooltips.
pub(super) fn surface(pad: f32, window: &Window, cx: &App) -> Div {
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
}

/// Up and Down move between the rows of `menu` and wrap around at its ends.
fn arrow_keys(menu: &FocusHandle, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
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
    Popover::new(id)
        .appearance(false)
        .offset(px(0.0))
        .trigger(trigger)
        .content(move |_, window, cx| {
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

type Rows = Rc<dyn Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement>>;

/// An element with a menu that opens at the pointer on a right click.
#[derive(IntoElement)]
pub struct ContextMenu {
    id: ElementId,
    width: f32,
    target: AnyElement,
    rows: Rows,
}

struct MenuState {
    at: Option<Point<Pixels>>,
    focus: FocusHandle,
    /// What had the focus before the menu took it.
    focused_before: Option<FocusHandle>,
}

pub fn context_menu(
    id: impl Into<ElementId>,
    width: f32,
    target: impl IntoElement,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> ContextMenu {
    ContextMenu { id: id.into(), width, target: target.into_any_element(), rows: Rc::new(rows) }
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = (self.id.clone(), "menu");
        let state = window.use_keyed_state(key, cx, |_, cx| MenuState {
            at: None,
            focus: cx.focus_handle(),
            focused_before: None,
        });
        let (at, focus) = (state.read(cx).at, state.read(cx).focus.clone());
        let opened = state.clone();
        let close: Close = Rc::new(move |window, cx| {
            state.update(cx, |menu, cx| {
                menu.at = None;
                if let Some(focus) = menu.focused_before.take() {
                    focus.focus(window, cx);
                }
                cx.notify();
            });
        });
        div()
            .id(self.id)
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                opened.update(cx, |menu, cx| {
                    if menu.at.replace(event.position).is_none() {
                        menu.focused_before = window.focused(cx);
                    }
                    menu.focus.focus(window, cx);
                    cx.notify();
                });
                cx.stop_propagation();
            })
            .child(self.target)
            .when_some(at, |el, at| {
                let rows = (self.rows)(&close, window, cx);
                let (outside, escape) = (close.clone(), close);
                let menu = focus.clone();
                let card = surface(MENU_PAD, window, cx)
                    .occlude()
                    .w(pt(self.width + 2.0 * (MENU_PAD + BORDER)))
                    .gap(pt(1.0))
                    .track_focus(&focus)
                    .on_mouse_down_out(move |_, window, cx| outside(window, cx))
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            return escape(window, cx);
                        }
                        arrow_keys(&menu, event, window, cx);
                    })
                    .children(rows)
                    .focus_trap("menu-trap", &focus);
                let popup = anchored()
                    .position(at)
                    .snap_to_window_with_margin(pt_px(SCREEN_MARGIN, window))
                    .child(card);
                el.child(deferred(popup).with_priority(MENU_PRIORITY))
            })
    }
}
