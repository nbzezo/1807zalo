//! Inline messages: notices, empty states, section headings and progress.

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, relative, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::button::Button;
use super::live::announce;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::control_metrics::{CONTROL_HEIGHT, PROGRESS_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Danger,
    Warning,
    Info,
}

/// Inline banner for errors, pending work and resumable drafts.
#[derive(IntoElement)]
pub struct Notice {
    id: ElementId,
    tone: Tone,
    text: SharedString,
    action: Option<Button>,
}

impl Notice {
    pub fn new(id: impl Into<ElementId>, tone: Tone, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), tone, text: text.into(), action: None }
    }

    /// Button at the right, normally [`Button::secondary`].
    pub fn action(mut self, action: Button) -> Self {
        self.action = Some(action);
        self
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let danger = |alpha: f32| pal.danger.opacity(alpha / 255.0);
        let (fill, border, color, glyph, role) = match self.tone {
            Tone::Danger => (danger(20.0), danger(90.0), pal.danger_text, lucide::BAN, Role::Alert),
            Tone::Warning => (pal.warning_bg, pal.warning_border, pal.warning_fg, lucide::INFO, Role::Status),
            Tone::Info => (pal.bg_elevated, pal.border, pal.text_primary, lucide::INFO, Role::Status),
        };
        let told = (self.tone == Tone::Danger).then(|| announce("told", self.text.clone(), true));
        div()
            .id(self.id)
            .role(role)
            .aria_label(self.text.clone())
            .relative()
            .children(told)
            .flex()
            .items_center()
            .w_full()
            .min_h(pt(CONTROL_HEIGHT + 12.0))
            .px(pt(11.0))
            .py(pt(5.0))
            .gap(pt(8.0))
            .bg(fill)
            .border(pt(1.0))
            .border_color(border)
            .rounded(pt(8.0))
            .role_text(TextRole::Body)
            .text_color(color)
            .child(icon(glyph, 14.0))
            .child(div().flex_1().min_w_0().pt(pt(1.5)).child(self.text))
            .children(self.action)
    }
}

/// Centered block of an empty page: icon, title, hint.
pub fn empty_state(
    glyph: &'static str,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let pal = palette(cx);
    div()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .pt(pt(32.0))
        .gap(pt(6.0))
        .text_center()
        .child(icon(glyph, 28.0).h(pt(35.4)).text_color(pal.text_muted))
        .child(div().role_text(TextRole::Title).strong().text_color(pal.text_primary).child(title.into()))
        .child(div().role_text(TextRole::Body).text_color(pal.text_secondary).child(hint.into()))
}

/// Group heading inside a list ("Quá hạn 3"); `alert` draws it in the danger color.
pub fn section_header(text: impl Into<SharedString>, count: Option<usize>, alert: bool, cx: &App) -> Div {
    let pal = palette(cx);
    div()
        .flex()
        .items_center()
        .pt(pt(4.0))
        .min_h(pt(24.0))
        .gap(pt(8.0))
        .child(
            div()
                .role_text(TextRole::Label)
                .strong()
                .text_color(if alert { pal.danger_text } else { pal.text_secondary })
                .child(text.into()),
        )
        .children(count.map(|count| {
            div().role_text(TextRole::Caption).text_color(pal.text_muted).child(count.to_string())
        }))
}

/// Thin progress track for checklists.
pub fn progress_bar(done: usize, total: usize, cx: &App) -> Div {
    let pal = palette(cx);
    let fraction = if total == 0 { 0.0 } else { done.min(total) as f32 / total as f32 };
    let radius = pt(PROGRESS_HEIGHT * 0.5);
    div()
        .w_full()
        .h(pt(PROGRESS_HEIGHT))
        .rounded(radius)
        .bg(pal.bg_input_track)
        .when(fraction > 0.0, |el| el.child(div().h_full().w(relative(fraction)).rounded(radius).bg(pal.primary)))
}
