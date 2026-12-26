//! Buttons of the login and lock screens. Each sits in a form that sets its size.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, transparent_black, App, ClickEvent, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window,
};

use super::press::{ClickHandler, Press};
use crate::gpui_ui::fonts;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint};
use crate::ui_core::type_scale::{self, TextRole};

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// The main action, in the accent color.
    Primary,
    Danger,
    /// Another action worth noticing, tinted in the accent color.
    Accent,
    /// An action that takes something away, tinted.
    SoftDanger,
    /// Any other action.
    Plain,
    /// Any other action, on a panel in the color of [`Self::Plain`].
    Raised,
    /// Any other action, on a filled button.
    Filled,
    /// A minor action, as text only.
    Bare,
    /// An action in a color of its own, tinted.
    Tinted(Hsla),
    /// The main action, in a color of its own.
    Solid(Hsla),
    /// The main action while the form is incomplete. It still answers a click.
    Unready,
}

#[derive(IntoElement)]
pub struct FormButton {
    id: ElementId,
    look: Look,
    glyph: Option<&'static str>,
    /// The icon is a letter of the text.
    letter: bool,
    text: SharedString,
    second_line: Option<SharedString>,
    role: TextRole,
    ink: Option<Hsla>,
    edge: Option<Hsla>,
    width: Option<f32>,
    full: bool,
    left: bool,
    height: Option<f32>,
    pad_y: f32,
    radius: f32,
    enabled: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl FormButton {
    fn new(id: impl Into<ElementId>, look: Look, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            look,
            glyph: None,
            letter: false,
            text: text.into(),
            second_line: None,
            role: TextRole::Body,
            ink: None,
            edge: None,
            width: None,
            full: false,
            left: false,
            height: None,
            pad_y: 6.0,
            radius: 8.0,
            enabled: true,
            tooltip: None,
            on_click: None,
        }
    }

    /// `ready` is false while the form is incomplete.
    pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>, ready: bool) -> Self {
        Self::new(id, if ready { Look::Primary } else { Look::Unready }, text)
    }

    pub fn danger(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Danger, text)
    }

    pub fn accent(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Accent, text)
    }

    pub fn soft_danger(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::SoftDanger, text)
    }

    pub fn plain(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Plain, text)
    }

    pub fn raised(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Raised, text)
    }

    pub fn filled(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Filled, text)
    }

    pub fn bare(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Look::Bare, text)
    }

    pub fn tinted(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self::new(id, Look::Tinted(color), text)
    }

    pub fn solid(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self::new(id, Look::Solid(color), text)
    }

    /// As low as its text.
    pub fn small(mut self) -> Self {
        self.pad_y = 0.0;
        self.letter = true;
        self
    }

    pub fn glyph(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Text below, starting under the icon.
    pub fn second_line(mut self, text: impl Into<SharedString>) -> Self {
        self.second_line = Some(text.into());
        self
    }

    /// An icon as close to the text as another word.
    pub fn letter(mut self, glyph: &'static str) -> Self {
        self.letter = true;
        self.glyph(glyph)
    }

    pub fn role(mut self, role: TextRole) -> Self {
        self.role = role;
        self
    }

    /// Color of the text and the icon.
    pub fn ink(mut self, color: Hsla) -> Self {
        self.ink = Some(color);
        self
    }

    pub fn edge(mut self, color: Hsla) -> Self {
        self.edge = Some(color);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// As wide as the form.
    pub fn full_width(mut self) -> Self {
        self.full = true;
        self
    }

    /// Text at the left edge.
    pub fn align_left(mut self) -> Self {
        self.left = true;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for FormButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let (fill, ink): (Hsla, Hsla) = match self.look {
            Look::Primary => (pal.primary, pal.primary_fg),
            Look::Danger => (pal.danger, pal.primary_fg),
            Look::Accent => {
                (soft_tint(&pal, pal.primary), if pal.is_dark { pal.primary_hover } else { pal.primary })
            }
            Look::SoftDanger => (soft_tint(&pal, pal.danger), pal.danger_text),
            Look::Plain => (pal.bg_input, pal.text_primary),
            Look::Raised => (pal.bg_elevated, pal.text_primary),
            Look::Filled => (if pal.is_dark { pal.bg_hover } else { pal.bg_input_track }, pal.text_primary),
            Look::Bare => (transparent_black(), pal.text_primary),
            Look::Tinted(color) => (soft_tint(&pal, color), color),
            Look::Solid(color) => (color, pal.primary_fg),
            Look::Unready => (pal.bg_hover, pal.text_secondary),
        };
        let edge = match self.look {
            Look::Accent => soft_stroke(&pal, pal.primary),
            Look::SoftDanger => soft_stroke(&pal, pal.danger),
            Look::Tinted(color) => soft_stroke(&pal, color),
            Look::Bare => transparent_black(),
            _ => pal.border,
        };
        let size = type_scale::size(self.role);
        let height = self.height.unwrap_or(size * fonts::line_ratio() + self.pad_y * 2.0);
        Press::new(self.id, self.text.clone())
            .enabled(self.enabled)
            .fade_disabled()
            .radius(self.radius)
            .tooltip(self.tooltip)
            .on_click(self.on_click)
            .render(window, cx)
            .map(|el| if self.left { el.pl(pt(9.0)) } else { el.justify_center() })
            .h(pt(height))
            .map(|el| match self.width {
                Some(width) => el.w(pt(width)),
                None if self.full => el.w_full(),
                None => el.px(pt(9.0)),
            })
            .gap(pt(size * if self.letter { 0.28 } else { 0.5 }))
            .whitespace_nowrap()
            .role_text(self.role)
            .text_color(self.ink.unwrap_or(ink))
            .bg(fill)
            .border(pt(1.0))
            .border_color(self.edge.unwrap_or(edge))
            .when(self.enabled && matches!(self.look, Look::Primary | Look::Danger | Look::Solid(_)), |el| {
                el.hover(|style| style.border_color(pal.primary))
            })
            .when(self.enabled && self.look == Look::Raised, |el| {
                el.hover(|style| style.border_color(pal.primary).bg(pal.bg_hover))
            })
            .map(|el| {
                let glyph = self.glyph.map(|glyph| icon(glyph, size).when(self.letter, |el| el.mt(pt(2.0))));
                let text = (!self.text.is_empty()).then(|| div().child(self.text));
                let Some(second) = self.second_line else { return el.children(glyph).children(text) };
                let first = div().flex().items_center().gap(pt(size * 0.5)).children(glyph).children(text);
                el.child(div().flex().flex_col().child(first).child(second))
            })
    }
}
