//! Base of every clickable control: pointer, keyboard, focus ring, tooltip and accessibility.

use std::rc::Rc;

use gpui::accesskit::{Role, Toggled};
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use super::tooltip;
use crate::gpui_ui::theme::{palette, pt, pt_px};
use crate::ui_core::focus::{should_show_focus_ring, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Pointer travel in points that turns a click into a drag.
const CLICK_SLOP: f32 = 6.0;

/// Whether the pointer `moved` too far since the press for a click.
pub(in crate::gpui_ui) fn is_drag(moved: Point<Pixels>, window: &Window) -> bool {
    moved.x.as_f32().hypot(moved.y.as_f32()) > pt_px(CLICK_SLOP, window).as_f32()
}

/// Ring around a focused control with corners of `radius`, drawn `margin` inside its element.
pub(super) fn focus_ring(radius: f32, margin: (f32, f32), cx: &App) -> Div {
    let (x, y) = (pt(margin.0 - FOCUS_RING_OFFSET), pt(margin.1 - FOCUS_RING_OFFSET));
    let ring = div().absolute().left(x).right(x).top(y).bottom(y).rounded(pt(radius + FOCUS_RING_OFFSET));
    ring.border(pt(FOCUS_RING_WIDTH)).border_color(palette(cx).primary_hover)
}

/// Strength of a control inside a disabled block.
const DISABLED_OPACITY: f32 = 0.5;

/// `part` of a page, faded and out of reach of the pointer unless `enabled`.
pub(in crate::gpui_ui) fn usable(part: impl IntoElement, enabled: bool) -> Div {
    let cover = (!enabled).then(|| div().absolute().inset_0().occlude());
    div().relative().h_full().when(!enabled, |el| el.opacity(DISABLED_OPACITY)).child(part).children(cover)
}

pub(in crate::gpui_ui) struct Press {
    id: ElementId,
    name: SharedString,
    role: Role,
    toggled: Option<bool>,
    expanded: Option<bool>,
    enabled: bool,
    faded: bool,
    tabbed: bool,
    radius: f32,
    /// Room for the pointer around what is drawn, horizontally and vertically.
    margin: (f32, f32),
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl Press {
    /// `name` is what a screen reader says.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            role: Role::Button,
            toggled: None,
            expanded: None,
            enabled: true,
            faded: false,
            tabbed: true,
            radius: 6.0,
            margin: (0.0, 0.0),
            tooltip: None,
            on_click: None,
        }
    }

    /// A control with an on/off state.
    pub fn toggle(mut self, role: Role, on: bool) -> Self {
        self.role = role;
        self.toggled = Some(on);
        self
    }

    /// A control that shows or hides more below it.
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Draw the control at half strength while it is disabled.
    pub fn fade_disabled(mut self) -> Self {
        self.faded = true;
        self
    }

    /// Corner radius of the control, which its focus ring follows.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// The element reaches this far beyond the drawn control, to be easier to hit. The caller draws
    /// the control in a child and takes the room back from the layout.
    pub fn hit_margin(mut self, x: f32, y: f32) -> Self {
        self.margin = (x, y);
        self
    }

    /// Tab passes the control.
    pub fn untabbed(mut self) -> Self {
        self.tabbed = false;
        self
    }

    pub fn tooltip(mut self, text: Option<SharedString>) -> Self {
        self.tooltip = text;
        self
    }

    pub fn on_click(mut self, handler: Option<ClickHandler>) -> Self {
        self.on_click = handler;
        self
    }

    /// The control's outer element, a centered row for the caller to size, color and fill.
    pub fn render(self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let key = (self.id.clone(), "focus");
        let focus = window.use_keyed_state(key, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        // A disabled control keeps the focus it has, so that keys still reach the dialog around it.
        let focus = focus.tab_stop(self.enabled && self.tabbed);
        let ring = should_show_focus_ring(focus.is_focused(window), window.last_input_was_keyboard());
        let toggled = self.toggled.map(|on| if on { Toggled::True } else { Toggled::False });
        let element = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .rounded(pt(self.radius))
            .role(self.role)
            .debug_selector(|| self.name.to_string())
            .aria_label(self.name)
            .when_some(toggled, |el, toggled| el.aria_toggled(toggled))
            .when_some(self.expanded, |el, open| el.aria_expanded(open))
            // A click must not take the focus from the text field in use.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                if !self.enabled {
                    cx.stop_propagation();
                }
            })
            .on_mouse_down(MouseButton::Right, |_, window, _| window.prevent_default())
            .track_focus(&focus)
            .when(self.faded && !self.enabled, |el| el.opacity(DISABLED_OPACITY))
            .when(self.enabled, |el| {
                el.cursor_pointer().when_some(self.on_click, |el, click| {
                    el.on_click(move |event, window, cx| {
                        let dragged = match event {
                            ClickEvent::Mouse(mouse) => is_drag(mouse.up.position - mouse.down.position, window),
                            _ => false,
                        };
                        if !dragged {
                            click(event, window, cx);
                        }
                    })
                })
            })
            .children(ring.then(|| focus_ring(self.radius, self.margin, cx)));
        match self.tooltip {
            Some(text) => tooltip::attach(element, self.id, text, window, cx),
            None => element,
        }
    }
}
