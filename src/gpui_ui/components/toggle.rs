//! On/off controls: the switch of the settings pages and the round check of task rows.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};

use super::paint::check_ring;
use super::press::Press;
use crate::chat_motion::{ease_out_back, KNOB_SECS};
use crate::gpui_ui::motion::travel;
use crate::gpui_ui::text::icon;
use crate::gpui_ui::theme::{mix, palette, pt, white, Palette};
use crate::ui_core::control_metrics::ROUND_CHECK;
use crate::ui_core::lucide;

type ChangeHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const SWITCH_WIDTH: f32 = 36.0;
const SWITCH_HEIGHT: f32 = 20.0;
const KNOB: f32 = 14.0;
/// How far the knob goes from off to on.
const KNOB_WAY: f32 = SWITCH_WIDTH - SWITCH_HEIGHT;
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
        let knob_id = (id.clone(), "knob");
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
                let (at, _) = travel(knob_id, if on { 1.0 } else { 0.0 }, KNOB_SECS, ease_out_back, window, cx);
                let fill = mix(pal.border, pal.primary, at);
                let knob = mix(white(), pal.primary_fg, at);
                let hover = mix(pal.text_muted.opacity(0.65), pal.primary_hover, at);
                let track = div()
                    .flex()
                    .items_center()
                    .w(pt(SWITCH_WIDTH))
                    .h(pt(SWITCH_HEIGHT))
                    .px(pt((SWITCH_HEIGHT - KNOB) * 0.5))
                    .rounded(pt(radius))
                    .bg(fill)
                    .when(enabled, |el| el.group_hover(GROUP, |style| style.bg(hover)))
                    .child(div().ml(pt(at * KNOB_WAY)).flex_none().size(pt(KNOB)).rounded(pt(KNOB * 0.5)).bg(knob));
                base.w(pt(SWITCH_WIDTH)).child(track)
            }
            Kind::RoundCheck => base.child(round_mark(on, enabled, &pal)),
        }
    }
}

/// What [`Toggle::round_check`] draws, for a row that is the control itself.
pub fn round_mark(on: bool, enabled: bool, pal: &Palette) -> Div {
    let radius = ROUND_CHECK * 0.5;
    let mark = div().relative().flex().flex_none().items_center().justify_center();
    let mark = mark.size(pt(ROUND_CHECK)).rounded(pt(radius));
    if on {
        let mark = mark.bg(if enabled { pal.primary } else { pal.text_muted }).text_color(pal.primary_fg);
        return mark.child(icon(lucide::CHECK, 12.0));
    }
    let (edge, over) = (if enabled { pal.text_secondary } else { pal.border }, pal.primary_text);
    let ring = check_ring(ROUND_CHECK, radius).border_color(edge);
    mark.child(ring.when(enabled, |ring| ring.group_hover(GROUP, |style| style.border_color(over))))
}
