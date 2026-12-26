//! Popover whose rows a view draws itself, so that they can use all of its state. A view shows one
//! at a time and names it by a key.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, relative, AnyElement, App, Bounds, Div, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseDownEvent, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::FocusTrapElement;

use super::popup::{arrow_keys, measure, surface, Close, BORDER, MENU_PRIORITY, POPOVER_PAD, SCREEN_MARGIN};
use crate::gpui_ui::theme::{pt, pt_px};

/// The open popover of a view.
pub struct DropCard {
    open: Option<SharedString>,
    /// Where the control that opened it was drawn last.
    place: Rc<Cell<Bounds<Pixels>>>,
    focus: FocusHandle,
    before: Option<FocusHandle>,
    /// The card was drawn since [`DropCard::close_unless_drawn`] looked last.
    drawn: Cell<bool>,
}

impl DropCard {
    pub fn new(cx: &mut App) -> Self {
        Self { open: None, place: Rc::default(), focus: cx.focus_handle(), before: None, drawn: Cell::new(false) }
    }

    pub fn is(&self, key: &str) -> bool {
        self.open.as_deref() == Some(key)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Open `key`, or close it when it is open.
    pub fn toggle(&mut self, key: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
        let key = key.into();
        if self.is(&key) {
            self.close(window, cx);
            return;
        }
        if self.open.replace(key).is_none() {
            self.before = window.focused(cx);
        }
        self.focus.focus(window, cx);
    }

    /// Close whatever is open and give the focus back. Returns whether something was.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let had_focus = self.focus.contains_focused(window, cx);
        let before = self.before.take();
        if had_focus {
            match before {
                Some(before) => before.focus(window, cx),
                None => window.blur(cx),
            }
        }
        self.open.take().is_some()
    }

    /// Call after drawing the view: a card whose control is gone closes. Returns whether one did.
    pub fn close_unless_drawn(&mut self, window: &mut Window, cx: &mut App) -> bool {
        !self.drawn.replace(false) && self.close(window, cx)
    }

    /// The part of the window with it is no longer drawn.
    pub fn forget(&mut self) {
        self.open = None;
        self.before = None;
    }

    /// `trigger` with `rows` in a card under it, at least `min_width` wide. A click outside closes
    /// it through `close`, and so does Escape.
    pub fn attach(
        &self,
        trigger: impl IntoElement,
        min_width: f32,
        rows: Vec<AnyElement>,
        close: Close,
        window: &Window,
        cx: &App,
    ) -> Div {
        self.drawn.set(true);
        let (place, menu) = (self.place.clone(), self.focus.clone());
        let escape = close.clone();
        let card = surface(POPOVER_PAD, window, cx)
            .id("drop-card")
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .occlude()
            .min_w(pt(min_width + 2.0 * (POPOVER_PAD + BORDER)))
            .max_h(window.viewport_size().height - pt_px(2.0 * SCREEN_MARGIN, window))
            .overflow_y_scroll()
            .track_focus(&self.focus)
            .on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                // The control itself closes it on the click that follows.
                if !place.get().contains(&event.position) {
                    close(window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    return escape(window, cx);
                }
                arrow_keys(&menu, event, window, cx);
            })
            .children(rows)
            .focus_trap("drop-card-trap", &self.focus);
        let popup = anchored().snap_to_window_with_margin(pt_px(SCREEN_MARGIN, window)).child(card);
        div()
            .relative()
            .flex_none()
            .child(measure(self.place.clone()))
            .child(trigger)
            .child(div().absolute().left_0().top(relative(1.0)).child(deferred(popup).with_priority(MENU_PRIORITY)))
    }
}
