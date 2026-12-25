//! On/off controls: the switch of the settings pages and the round check of task rows.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::paint::check_ring;
use super::press::Press;
use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{palette, pt, white};
use crate::ui_core::control_metrics::ROUND_CHECK;
use crate::ui_core::lucide;

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const SWITCH_WIDTH: f32 = 36.0;
const SWITCH_HEIGHT: f32 = 20.0;
const KNOB: f32 = 14.0;
/// Smallest area that takes a click.
const MIN_HIT: f32 = 24.0;
const GROUP: &str = "toggle";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Switch,
    RoundCheck,
}

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    kind: Kind,
    name: SharedString,
    on: bool,
    enabled: bool,
    on_change: ChangeHandler,
}

impl Toggle {
    fn new(
        id: impl Into<ElementId>,
        kind: Kind,
        name: impl Into<SharedString>,
        on: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), kind, name: name.into(), on, enabled: true, on_change: Rc::new(on_change) }
    }

    /// Switch; `on_change` gets the new state.
    pub fn switch(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        on: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(id, Kind::Switch, name, on, on_change)
    }

    /// Completion circle of a task row.
    pub fn round_check(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        checked: bool,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self::new(id, Kind::RoundCheck, name, checked, on_change)
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let Self { id, kind, name, on, enabled, on_change } = self;
        let (role, radius) = match kind {
            Kind::Switch => (Role::Switch, SWITCH_HEIGHT * 0.5),
            Kind::RoundCheck => (Role::CheckBox, ROUND_CHECK * 0.5),
        };
        let (width, height) = match kind {
            Kind::Switch => (SWITCH_WIDTH, SWITCH_HEIGHT),
            Kind::RoundCheck => (ROUND_CHECK, ROUND_CHECK),
        };
        let (margin_x, margin_y) = ((MIN_HIT - width).max(0.0) * 0.5, (MIN_HIT - height).max(0.0) * 0.5);
        let base = Press::new(id, name)
            .toggle(role, on)
            .enabled(enabled)
            .hit_margin(margin_x, margin_y)
            .radius(radius)
            .on_click(Some(Rc::new(move |_, window, cx| on_change(!on, window, cx))))
            .render(window, cx);
        let base = base.group(GROUP).justify_center().size(pt(MIN_HIT)).mx(pt(-margin_x)).my(pt(-margin_y));
        match kind {
            Kind::Switch => {
                let (fill, hover) = if on {
                    (pal.primary, pal.primary_hover)
                } else {
                    (pal.border, pal.text_muted.opacity(0.65))
                };
                let track = div()
                    .flex()
                    .items_center()
                    .w(pt(SWITCH_WIDTH))
                    .h(pt(SWITCH_HEIGHT))
                    .px(pt((SWITCH_HEIGHT - KNOB) * 0.5))
                    .rounded(pt(radius))
                    .bg(fill)
                    .when(on, |el| el.justify_end())
                    .when(enabled, |el| el.group_hover(GROUP, |style| style.bg(hover)))
                    .child(div().size(pt(KNOB)).rounded(pt(KNOB * 0.5)).bg(white()));
                base.w(pt(SWITCH_WIDTH)).child(track)
            }
            Kind::RoundCheck => {
                let mark = div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(pt(ROUND_CHECK))
                    .rounded(pt(radius));
                base.child(if on {
                    mark.bg(if enabled { pal.primary } else { pal.text_muted })
                        .text_color(pal.primary_fg)
                        .child(icon(lucide::CHECK, 12.0))
                } else {
                    mark.child(
                        check_ring(ROUND_CHECK, radius)
                            .border_color(if enabled { pal.text_secondary } else { pal.border })
                            .when(enabled, |ring| {
                                ring.group_hover(GROUP, |style| style.border_color(pal.primary_text))
                            }),
                    )
                })
            }
        }
    }
}
