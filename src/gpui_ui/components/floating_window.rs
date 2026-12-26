//! Titled card floating in the middle of the window.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::paint::close_cross;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, window_shadow};
use crate::ui_core::type_scale::TextRole;

const PAD: f32 = 13.0;
/// Title row with the line under it.
const HEADER: f32 = 49.0;
const CLOSE: f32 = 21.0;
const CLOSE_HINT: &str = "Đóng";

/// Covers its parent without blocking what is around the card.
#[derive(IntoElement)]
pub struct FloatingWindow {
    id: ElementId,
    title: SharedString,
    content: AnyElement,
    /// Width and height of the card, when they do not follow its content.
    size: Option<(f32, f32)>,
    on_close: ClickHandler,
}

impl FloatingWindow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
        on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), title: title.into(), content: content.into_any_element(), size: None, on_close: Rc::new(on_close) }
    }

    /// Card for a question: as large as given, with less room around its content.
    pub fn sized(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }
}

impl RenderOnce for FloatingWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let (pad, header) = if self.size.is_some() { (5.0, 36.0) } else { (PAD, HEADER) };
        let close = Press::new((self.id.clone(), "close"), CLOSE_HINT)
            .on_click(Some(self.on_close))
            .render(window, cx)
            .justify_center()
            .size(pt(CLOSE))
            .text_color(pal.text_primary)
            .child(close_cross());
        let header = div()
            .flex()
            .items_center()
            .flex_none()
            .h(pt(header))
            .px(pt(pad))
            .gap(pt(8.0))
            .bg(pal.bg_hover)
            .rounded_t(pt(11.0))
            .border_b(pt(1.0))
            .border_color(pal.border)
            .child(div().flex_1().text_center().role_text(TextRole::Heading).child(self.title.clone()))
            .child(close);
        let card = div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .flex_none()
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(window_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .when_some(self.size, |el, (width, height)| el.w(pt(width)).h(pt(height)))
            .child(header)
            .child(div().p(pt(pad)).child(self.content));
        div().absolute().inset_0().flex().items_center().justify_center().child(card)
    }
}
