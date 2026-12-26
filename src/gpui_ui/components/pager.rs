//! Steps through the pages of a long list ("1–48 / 120").

use std::ops::Range;

use gpui::{div, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window};

use super::button::IconButton;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

type StepHandler = std::rc::Rc<dyn Fn(isize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Pager {
    id: SharedString,
    shown: Range<usize>,
    total: usize,
    on_step: StepHandler,
}

impl Pager {
    /// `shown` are the places of the rows on this page. `on_step` gets -1 or 1.
    pub fn new(
        id: impl Into<SharedString>,
        shown: Range<usize>,
        total: usize,
        on_step: impl Fn(isize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), shown, total, on_step: std::rc::Rc::new(on_step) }
    }
}

impl RenderOnce for Pager {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let step = |name: &str, glyph, hint: &'static str, enabled: bool, by: isize| {
            let on_step = self.on_step.clone();
            IconButton::new(SharedString::from(format!("{}-{name}", self.id)), glyph, hint)
                .enabled(enabled)
                .on_click(move |_, window, cx| on_step(by, window, cx))
        };
        let first = if self.total == 0 { 0 } else { self.shown.start + 1 };
        let place = format!("{first}–{} / {}", self.shown.end, self.total);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(8.0))
            .child(step("back", lucide::CHEVRON_LEFT, "Trang trước", self.shown.start > 0, -1))
            .child(div().role_text(TextRole::Label).text_color(palette(cx).text_secondary).child(place))
            .child(step("next", lucide::CHEVRON_RIGHT, "Trang sau", self.shown.end < self.total, 1))
    }
}
