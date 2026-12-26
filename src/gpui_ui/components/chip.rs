//! Pills: filter chips, read-only badges and count pills.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ClickEvent, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};
use gpui_component::Selectable;

use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, labelled, spoken, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent};
use crate::ui_core::control_metrics::{CHIP_DOT, CHIP_PAD_X, COMPACT_HEIGHT, ICON_SIZE};
use crate::ui_core::type_scale::TextRole;

const CHIP_RADIUS: f32 = 11.0;

/// Disc in a label or list color.
pub(super) fn dot(diameter: f32, color: Hsla) -> Div {
    div().flex_none().size(pt(diameter)).rounded(pt(diameter * 0.5)).bg(color)
}

/// Toggleable pill for quick views and filters.
#[derive(IntoElement)]
pub struct Chip {
    id: ElementId,
    label: SharedString,
    selected: bool,
    dot: Option<Hsla>,
    trailing: Option<&'static str>,
    hint: Option<SharedString>,
    open: bool,
    on_click: Option<ClickHandler>,
}

impl Chip {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected,
            dot: None,
            trailing: None,
            hint: None,
            open: false,
            on_click: None,
        }
    }

    /// Lead with a label color.
    pub fn dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }

    /// End with a small icon: an arrow for a dropdown, ✕ for a filter that a click removes.
    pub fn trailing(mut self, glyph: &'static str) -> Self {
        self.trailing = Some(glyph);
        self
    }

    /// What a click does, told by a tooltip and to screen readers.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for Chip {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let name = self.hint.clone().unwrap_or_else(|| spoken(&self.label).to_owned().into());
        Press::new(self.id, name)
            .toggle(Role::Button, self.selected)
            .tooltip(self.hint)
            .radius(CHIP_RADIUS)
            .on_click(self.on_click)
            .render(window, cx)
            .h(pt(COMPACT_HEIGHT))
            .px(pt(CHIP_PAD_X - 1.0))
            .border(pt(1.0))
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .map(|el| {
                if self.selected {
                    el.bg(pal.bg_selected).border_color(transparent()).text_color(pal.primary_text).strong()
                } else {
                    el.border_color(pal.border)
                        .text_color(pal.text_secondary)
                        .hover(|style| style.bg(pal.bg_hover))
                }
            })
            .children(self.dot.map(|color| dot(CHIP_DOT, color).mr(pt(6.0))))
            .child(labelled(self.label))
            .children(self.trailing.map(|glyph| icon(glyph, 12.0).ml(pt(4.0))))
    }
}

/// Pill with a leading icon or label color (quick-add preview). `set` marks a value that was
/// chosen rather than suggested.
#[derive(IntoElement)]
pub struct Badge {
    id: ElementId,
    glyph: &'static str,
    text: SharedString,
    set: bool,
    dot: Option<Hsla>,
    on_click: Option<ClickHandler>,
}

impl Badge {
    pub fn new(id: impl Into<ElementId>, glyph: &'static str, text: impl Into<SharedString>, set: bool) -> Self {
        Self { id: id.into(), glyph, text: text.into(), set, dot: None, on_click: None }
    }

    /// Lead with a label color instead of the icon.
    pub fn dot(mut self, color: Hsla) -> Self {
        self.dot = Some(color);
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let mark = match self.dot {
            Some(color) => dot(CHIP_DOT, color).mr(pt(12.0)),
            None => div()
                .flex_none()
                .w(pt(ICON_SIZE + 6.0))
                .text_color(pal.text_secondary)
                .child(icon(self.glyph, 13.0).ml(pt(-0.5))),
        };
        Press::new(self.id, self.text.clone())
            .radius(CHIP_RADIUS)
            .on_click(self.on_click)
            .render(window, cx)
            .h(pt(COMPACT_HEIGHT))
            .px(pt(CHIP_PAD_X - 1.0))
            .border(pt(1.0))
            .border_color(if self.set { transparent() } else { pal.border })
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(if self.set { pal.text_primary } else { pal.text_secondary })
            .when(self.set, |el| el.bg(pal.bg_input_track))
            .hover(|style| style.bg(pal.bg_hover))
            .child(mark)
            .child(self.text)
    }
}
