//! Card of a queued toast. Its queue, lifetime and wording rules live in `ui_core::toast`.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, relative, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::live::announce;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, toast_shadow};
use crate::ui_core::lucide;
use crate::ui_core::toast::{ToastKind, ToastLook, ToastTone, TOAST_DISMISS_TOOLTIP};
use crate::ui_core::type_scale::TextRole;

/// Weight of a toast's action button.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastButton {
    /// "Mở thư mục".
    Plain,
    /// "Hoàn tác".
    Accent,
    /// "Thử lại" on an error.
    Danger,
}

struct Action {
    look: ToastButton,
    glyph: &'static str,
    text: SharedString,
    run: ClickHandler,
}

/// Lets the pointer through: the caller occludes what is behind, where it can also follow the hover.
#[derive(IntoElement)]
pub struct ToastCard {
    id: ElementId,
    text: SharedString,
    kind: ToastKind,
    /// Share of the lifetime left; `None` for a toast that stays until dismissed.
    remaining: Option<f32>,
    action: Option<Action>,
    on_dismiss: ClickHandler,
}

impl ToastCard {
    pub fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        kind: ToastKind,
        remaining: Option<f32>,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), text: text.into(), kind, remaining, action: None, on_dismiss: Rc::new(on_dismiss) }
    }

    pub fn action(
        mut self,
        look: ToastButton,
        glyph: &'static str,
        text: impl Into<SharedString>,
        run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some(Action { look, glyph, text: text.into(), run: Rc::new(run) });
        self
    }
}

/// Widest a toast gets; it shrinks with the window.
const MAX_WIDTH: f32 = 388.0;

impl RenderOnce for ToastCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let look = ToastLook::of(&self.text, self.kind);
        let (accent, glyph) = match look.tone {
            ToastTone::Good => (pal.accent_online, lucide::CHECK),
            ToastTone::Working => (pal.primary_hover, lucide::REFRESH),
            ToastTone::Caution => (pal.warning, lucide::INFO),
            ToastTone::Failed => (pal.danger_text, lucide::BAN),
        };
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(26.0))
            .rounded(pt(8.0))
            .bg(accent.opacity(if pal.is_dark { 0.16 } else { 0.10 }))
            .border(pt(1.0))
            .border_color(accent.opacity(if pal.is_dark { 0.34 } else { 0.28 }))
            .text_color(accent)
            .child(icon(glyph, 13.5));
        let action = self.action.map(|action| {
            let hint = (action.look == ToastButton::Plain).then(|| "Mở thư mục chứa tập tin vừa lưu".into());
            let least = if hint.is_some() { 98.0 } else { 88.0 };
            let (fill, border, color) = match action.look {
                ToastButton::Plain => (pal.bg_app, pal.border, pal.text_primary),
                ToastButton::Accent => (pal.bg_elevated, pal.border, pal.primary_text),
                ToastButton::Danger => (pal.danger, pal.border, pal.primary_fg),
            };
            Press::new((self.id.clone(), "action"), action.text.clone())
                .tooltip(hint)
                .on_click(Some(action.run))
                .render(window, cx)
                .self_start()
                .mt(pt(5.0))
                .min_h(pt(27.2))
                .min_w(pt(least))
                .px(pt(9.0))
                .gap(pt(3.0))
                .bg(fill)
                .border(pt(1.0))
                .border_color(border)
                .text_color(color)
                .child(icon(action.glyph, 12.0))
                .child(action.text)
        });
        let message = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(pt(3.0))
            .role_text(TextRole::Label)
            .when(look.detail.is_none(), |el| el.pt(pt(3.0)))
            .child(div().text_color(pal.text_primary).child(look.headline.to_owned()))
            .children(look.detail.map(|detail| div().text_color(pal.text_secondary).child(detail.to_owned())))
            .children(action);
        let dismiss = Press::new((self.id.clone(), "dismiss"), TOAST_DISMISS_TOOLTIP)
            .tooltip(Some(TOAST_DISMISS_TOOLTIP.into()))
            .on_click(Some(self.on_dismiss))
            .render(window, cx)
            .justify_center()
            .size(pt(24.0))
            .text_color(pal.text_muted)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::X, 12.0));
        let left = self.remaining.unwrap_or(1.0).clamp(0.0, 1.0);
        let hairline = div()
            .absolute()
            .left(pt(11.0))
            .right(pt(11.0))
            .bottom(pt(1.0))
            .h(pt(2.0))
            .rounded(pt(1.0))
            .bg(pal.border.opacity(0.5))
            .child(div().h_full().w(relative(left)).rounded(pt(1.0)).bg(accent.opacity(0.85)));
        let role = if self.kind == ToastKind::Error { Role::Alert } else { Role::Status };
        div()
            .id(self.id)
            .role(role)
            .aria_label(self.text.clone())
            .relative()
            .child(announce("told", self.text, self.kind == ToastKind::Error))
            .flex()
            .items_start()
            .max_w(pt(MAX_WIDTH))
            .pt(pt(9.0))
            .pb(pt(11.0))
            .pl(pt(11.0))
            .pr(pt(9.0))
            .gap(pt(10.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(toast_shadow(&pal, window))
            .child(badge)
            .child(message)
            .child(dismiss)
            .child(hairline)
    }
}
