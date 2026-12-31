//! Rows of popover menus, right-click menus and left-column lists.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, ClickEvent, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Stateful, Styled, Window,
};

use super::chip::dot;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_tint};
use crate::ui_core::control_metrics::{CONTEXT_MENU_DOT_ROW, CONTEXT_MENU_ROW, CONTEXT_MENU_TEXT, CONTROL_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

#[derive(Clone, Copy)]
enum Kind {
    Popover,
    /// Row of a popover that looks like a button.
    Button,
    Context,
    /// Row of a right-click menu in the text size of the page.
    ContextButton,
    /// Label color, and whether it is the chosen one.
    ContextDot(Hsla, bool),
    /// Row of the menu of a message, in this color.
    Message(Hsla),
}

/// Row of a menu.
#[derive(IntoElement)]
pub struct MenuItem {
    id: ElementId,
    kind: Kind,
    glyph: Option<&'static str>,
    text: SharedString,
    about: Option<SharedString>,
    shortcut: Option<SharedString>,
    danger: bool,
    enabled: bool,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    fn of_kind(id: impl Into<ElementId>, kind: Kind, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            glyph: None,
            text: text.into(),
            about: None,
            shortcut: None,
            danger: false,
            enabled: true,
            on_click: None,
        }
    }

    /// Row of a popover menu.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::of_kind(id, Kind::Popover, text)
    }

    /// Row of a popover menu whose rows look like buttons.
    pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::of_kind(id, Kind::Button, text)
    }

    /// Row of a right-click menu.
    pub fn context(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::of_kind(id, Kind::Context, text)
    }

    /// Row that ends a list of labels in a right-click menu ("Quản lý phân loại").
    pub fn context_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self::of_kind(id, Kind::ContextButton, text)
    }

    /// Row of a right-click menu that picks a label color.
    pub fn context_dot(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla, checked: bool) -> Self {
        Self::of_kind(id, Kind::ContextDot(color, checked), text)
    }

    /// Row of the menu of a message.
    pub fn message(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Self {
        Self::of_kind(id, Kind::Message(color), text)
    }

    pub fn icon(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// What a popover row does, on a second line.
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = Some(text.into());
        self
    }

    /// Key combination shown at the right of a popover row.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }

    /// Paint a destructive action in the danger color.
    pub fn danger(mut self) -> Self {
        self.danger = true;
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

impl RenderOnce for MenuItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let (color, icon_color) = match (self.enabled, self.danger) {
            (false, _) => (pal.text_muted, pal.text_secondary),
            (true, true) => (pal.danger_text, pal.danger_text),
            (true, false) => (pal.text_primary, pal.text_secondary),
        };
        let row = Press::new(self.id, self.text.clone())
            .role(Role::MenuItem)
            .enabled(self.enabled)
            .on_click(self.on_click)
            .render(window, cx)
            .w_full()
            .whitespace_nowrap()
            .text_color(color);
        match self.kind {
            Kind::Popover => row
                .map(|el| if self.about.is_some() { el.py(pt(6.0)) } else { el.h(pt(CONTROL_HEIGHT)) })
                .min_w(pt(180.0))
                .px(pt(8.0))
                .role_text(TextRole::Body)
                .when(self.enabled, |el| el.hover(|style| style.bg(pal.bg_hover)))
                .children(self.glyph.map(|glyph| {
                    div().flex_none().w(pt(24.0)).text_color(icon_color).child(icon(glyph, 15.0).ml(pt(0.5)))
                }))
                .child(div().flex_1().child(self.text).children(self.about.map(|about| {
                    div().role_text(TextRole::Caption).text_color(pal.text_muted).child(about)
                })))
                .children(self.shortcut.map(|keys| {
                    div().flex_none().pl(pt(8.0)).role_text(TextRole::Caption).text_color(pal.text_muted).child(keys)
                })),
            Kind::Button => row
                .h(pt(28.0))
                .px(pt(11.0))
                .gap(pt(8.0))
                .border(pt(1.0))
                .border_color(pal.border)
                .role_text(TextRole::Body)
                .hover(|style| style.bg(pal.bg_hover))
                .children(self.glyph.map(|glyph| icon(glyph, type_scale::size(TextRole::Body))))
                .child(self.text),
            Kind::Context => {
                let hover = if self.danger { soft_tint(&pal, pal.danger) } else { pal.bg_hover };
                row.h(pt(CONTEXT_MENU_ROW))
                    .pl(pt(if self.glyph.is_some() { 7.5 } else { 10.0 }))
                    .sized_text(CONTEXT_MENU_TEXT)
                    .when(self.enabled, |el| el.hover(|style| style.bg(hover)))
                    .children(self.glyph.map(|glyph| icon(glyph, 13.0).mr(pt(8.5)).text_color(icon_color)))
                    .child(self.text)
            }
            Kind::ContextButton => row
                .h(pt(CONTEXT_MENU_ROW))
                .pl(pt(8.0))
                .role_text(TextRole::Body)
                .hover(|style| style.bg(pal.bg_hover))
                .child(self.text),
            Kind::Message(color) => {
                let hover = if self.enabled { pal.bg_hover } else { gpui::transparent_black() };
                message_row(row, self.glyph, self.text, color, hover)
            }
            Kind::ContextDot(color, checked) => row
                .h(pt(CONTEXT_MENU_DOT_ROW))
                .pl(pt(9.0))
                .pr(pt(6.0))
                .sized_text(CONTEXT_MENU_TEXT)
                .when(checked, |el| el.bg(pal.bg_selected))
                .when(self.enabled && !checked, |el| el.hover(|style| style.bg(pal.bg_hover)))
                .child(dot(8.0, color).mr(pt(9.0)))
                .child(div().flex_1().child(self.text))
                .when(checked, |el| el.child(icon(lucide::CHECK, 12.0).text_color(pal.primary))),
        }
    }
}

/// Look of a row in the menu of a message.
pub(super) fn message_row(
    row: Stateful<Div>,
    glyph: Option<&'static str>,
    text: SharedString,
    color: Hsla,
    hover: Hsla,
) -> Stateful<Div> {
    let left = if glyph.is_some() { 0.0 } else { 10.0 };
    let glyph = glyph.map(|glyph| {
        div().flex().flex_none().w(pt(36.0)).justify_center().child(icon(glyph, type_scale::size(TextRole::Body)).top_0())
    });
    row.w_full()
        .h(pt(30.0))
        .pl(pt(left))
        .whitespace_nowrap()
        .role_text(TextRole::Body)
        .text_color(color)
        .hover(move |style| style.bg(hover))
        .children(glyph)
        .child(text)
}

/// Line between groups of rows in a right-click menu.
pub fn menu_divider(cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(6.0))
        .px(pt(6.0))
        .child(div().flex_1().h(pt(1.0)).bg(palette(cx).border))
}

/// What leads a left-column row: an icon, a color dot (task lists, labels) or the emoji of a page.
#[derive(Clone)]
pub enum NavMark {
    Icon(&'static str),
    Dot(Hsla),
    Emoji(SharedString),
}

/// Row of a page's left column ("Hôm nay 3").
#[derive(IntoElement)]
pub struct NavItem {
    id: ElementId,
    mark: NavMark,
    text: SharedString,
    count: Option<usize>,
    alert: bool,
    selected: bool,
    hint: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl NavItem {
    pub fn new(id: impl Into<ElementId>, mark: NavMark, text: impl Into<SharedString>, selected: bool) -> Self {
        Self { id: id.into(), mark, text: text.into(), count: None, alert: false, selected, hint: None, on_click: None }
    }

    /// Number at the right; `alert` draws a non-zero one in the danger color (Quá hạn).
    pub fn count(mut self, count: usize, alert: bool) -> Self {
        self.count = Some(count);
        self.alert = alert && count > 0;
        self
    }

    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NavItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let name: SharedString = match self.count {
            Some(count) => format!("{}, {count}", self.text).into(),
            None => self.text.clone(),
        };
        let mark = match self.mark {
            NavMark::Dot(color) => dot(10.0, color).ml(pt(2.0)),
            NavMark::Emoji(emoji) => {
                div().flex().justify_center().w(pt(16.0)).whitespace_nowrap().child(written(emoji))
            }
            NavMark::Icon(glyph) => icon(glyph, 15.0).ml(pt(0.5)).text_color(if self.selected {
                pal.text_primary
            } else {
                pal.text_secondary
            }),
        };
        Press::new(self.id, name)
            .toggle(Role::Button, self.selected)
            .tooltip(self.hint)
            .on_click(self.on_click)
            .render(window, cx)
            .w_full()
            .min_w(pt(120.0))
            .h(pt(CONTROL_HEIGHT + 2.0))
            .px(pt(8.0))
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .map(
                |el| {
                    if self.selected {
                        el.bg(pal.bg_selected).strong()
                    } else {
                        el.hover(|style| style.bg(pal.bg_hover))
                    }
                },
            )
            .child(div().flex_none().w(pt(24.0)).child(mark))
            .child(div().flex_1().min_w_0().truncate().child(written(self.text)))
            .children(self.count.map(|count| {
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .w(pt(28.0))
                    .role_text(TextRole::Caption)
                    .map(|el| {
                        if self.alert {
                            el.text_color(pal.danger_text).strong()
                        } else {
                            el.text_color(pal.text_muted).font_weight(Default::default())
                        }
                    })
                    .child(count.to_string())
            }))
    }
}
