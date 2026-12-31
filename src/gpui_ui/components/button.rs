//! Action buttons, icon buttons and frameless text buttons.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled,
    Window,
};
use gpui_component::Selectable;

use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{hovered_fill, palette, pt, soft_stroke, soft_tint};
use crate::ui_core::control_metrics::{BUTTON_PAD_X, CONTROL_HEIGHT, ICON_SIZE};
use crate::ui_core::type_scale::TextRole;

const DISABLED_FILL: f32 = 0.45;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Secondary,
    Danger,
    Accent,
}

/// A 30pt button with a text label.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: Kind,
    text: SharedString,
    glyph: Option<&'static str>,
    hint: Option<SharedString>,
    tooltip: Option<SharedString>,
    enabled: bool,
    open: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    fn new(id: impl Into<ElementId>, kind: Kind, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            text: text.into(),
            glyph: None,
            hint: None,
            tooltip: None,
            enabled: true,
            open: false,
            on_click: None,
        }
    }

    /// The one main action of a page or panel (Tạo, Lưu).
    pub fn primary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Primary, text)
    }

    /// Any other text action (Hủy, Tải lại…).
    pub fn secondary(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Secondary, text)
    }

    /// Destructive confirmation (Xóa vĩnh viễn, Bỏ thay đổi).
    pub fn danger(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Danger, text)
    }

    /// The action that stands out in a row of its own, where it is not the main one of the page (Kết bạn).
    pub fn accent(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Accent, text)
    }

    /// Icon before the text.
    pub fn glyph(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Keyboard shortcut drawn faintly after the text ("Lưu  Ctrl+S").
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for Button {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let solid = match self.kind {
            Kind::Primary => Some(pal.primary),
            Kind::Danger => Some(pal.danger),
            Kind::Secondary | Kind::Accent => None,
        };
        let is_accent = self.kind == Kind::Accent && self.enabled;
        let color = match (solid, self.enabled) {
            _ if is_accent => pal.primary_text,
            (Some(_), _) => pal.primary_fg,
            (None, true) => pal.text_primary,
            (None, false) => pal.text_muted,
        };
        let (fill, hover) = match (solid, self.enabled) {
            _ if is_accent => (soft_tint(&pal, pal.primary), pal.primary.opacity(if pal.is_dark { 0.34 } else { 0.20 })),
            (Some(fill), true) => (fill, hovered_fill(&pal, fill)),
            (Some(fill), false) => (fill.opacity(DISABLED_FILL), fill.opacity(DISABLED_FILL)),
            (None, true) => (pal.bg_elevated, pal.bg_hover),
            (None, false) => (pal.bg_elevated, pal.bg_elevated),
        };
        Press::new(self.id, self.text.clone())
            .enabled(self.enabled)
            .fade_disabled()
            .tooltip(self.tooltip)
            .radius(8.0)
            .on_click(self.on_click)
            .render(window, cx)
            .h(pt(CONTROL_HEIGHT))
            .px(pt(BUTTON_PAD_X))
            .gap(pt(8.0))
            .whitespace_nowrap()
            .role_text(TextRole::Body)
            .text_color(color)
            .bg(if self.open { hover } else { fill })
            .hover(|style| style.bg(hover))
            .when(solid.is_some() || is_accent, |el| el.strong())
            .when(solid.is_none(), |el| {
                el.px(pt(BUTTON_PAD_X - 1.0)).border(pt(1.0)).border_color(if is_accent { soft_stroke(&pal, pal.primary) } else { pal.border })
            })
            .children(self.glyph.map(|glyph| icon(glyph, 14.0)))
            .child(self.text)
            .when_some(self.hint, |el, hint| {
                let faint = color.opacity(170.0 / 255.0);
                el.child(div().role_text(TextRole::Caption).font_weight(Default::default()).text_color(faint).child(hint))
            })
    }
}

/// 30pt icon-only button; its name is also its tooltip.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    glyph: &'static str,
    name: SharedString,
    active: Option<bool>,
    enabled: bool,
    open: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, glyph: &'static str, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), glyph, name: name.into(), active: None, enabled: true, open: false, on_click: None }
    }

    /// Stay highlighted while a state is on (Ghim, Lưu trữ).
    pub fn active(mut self, active: bool) -> Self {
        self.active = Some(active);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for IconButton {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let highlighted = self.open || self.active == Some(true);
        let color = match (self.enabled, highlighted) {
            (false, _) => pal.text_muted,
            (true, true) => pal.primary_text,
            (true, false) => pal.text_secondary,
        };
        let press = Press::new(self.id, self.name.clone())
            .enabled(self.enabled)
            .fade_disabled()
            .tooltip((!self.open).then_some(self.name))
            .on_click(self.on_click);
        let press = match self.active {
            Some(active) => press.toggle(Role::CheckBox, active),
            None => press,
        };
        press
            .render(window, cx)
            .size(pt(CONTROL_HEIGHT))
            .justify_center()
            .text_color(color)
            .when(highlighted, |el| el.bg(pal.bg_selected))
            .when(self.enabled && !highlighted, |el| el.hover(|style| style.bg(pal.bg_hover)))
            .child(icon(self.glyph, ICON_SIZE))
    }
}

/// Frameless accent action inside a pane ("+ Thêm mục", "Gỡ nguồn").
#[derive(IntoElement)]
pub struct TextButton {
    id: ElementId,
    glyph: Option<&'static str>,
    text: SharedString,
    trailing: Option<&'static str>,
    enabled: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl TextButton {
    pub fn new(id: impl Into<ElementId>, glyph: Option<&'static str>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), glyph, text: text.into(), trailing: None, enabled: true, tooltip: None, on_click: None }
    }

    /// Icon after the text.
    pub fn trailing(mut self, glyph: &'static str) -> Self {
        self.trailing = Some(glyph);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Says what a click does.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for TextButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        Press::new(self.id, self.text.clone())
            .enabled(self.enabled)
            .fade_disabled()
            .tooltip(self.tooltip)
            .on_click(self.on_click)
            .render(window, cx)
            .gap(pt(3.0))
            .whitespace_nowrap()
            .role_text(TextRole::Label)
            .text_color(if self.enabled { pal.primary_text } else { pal.text_muted })
            .children(self.glyph.map(|glyph| icon(glyph, 12.0)))
            .child(written(self.text))
            .children(self.trailing.map(|glyph| icon(glyph, 12.0)))
    }
}
