//! Primary button with an arrow that offers more ("Ghi chú mới ▾").

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, Styled, Window,
};
use gpui_component::Selectable;

use super::popup::{popover, Close};
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{hovered_fill, palette, pt};
use crate::ui_core::control_metrics::{BUTTON_PAD_X, CONTROL_HEIGHT};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

const ARROW: f32 = 26.0;
const RADIUS: f32 = 8.0;

/// The arrow half, which opens the menu.
#[derive(IntoElement)]
struct Arrow {
    id: ElementId,
    name: SharedString,
    open: bool,
}

impl Selectable for Arrow {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Arrow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let hint = (!self.open).then(|| self.name.clone());
        let line = div().absolute().left_0().top(pt(7.0)).bottom(pt(7.0)).w(pt(1.0));
        Press::new(self.id, self.name)
            .tooltip(hint)
            .radius(RADIUS)
            .expanded(self.open)
            .render(window, cx)
            .rounded_l(pt(0.0))
            .justify_center()
            .w(pt(ARROW))
            .h(pt(CONTROL_HEIGHT))
            .bg(pal.primary)
            .hover(|style| style.bg(hovered_fill(&pal, pal.primary)))
            .text_color(pal.primary_fg)
            .child(line.bg(pal.primary_fg.opacity(110.0 / 255.0)))
            .child(icon(lucide::CHEVRON_DOWN, 14.0))
    }
}

type Rows = Rc<dyn Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement>>;

/// `text` runs the main action, the arrow opens a menu of `rows`.
#[derive(IntoElement)]
pub struct SplitButton {
    id: SharedString,
    text: SharedString,
    hint: SharedString,
    on_click: ClickHandler,
    rows: Rows,
}

impl SplitButton {
    pub fn new(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            hint: hint.into(),
            on_click: Rc::new(on_click),
            rows: Rc::new(rows),
        }
    }
}

impl RenderOnce for SplitButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let part = |name: &str| SharedString::from(format!("{}-{name}", self.id));
        let main = Press::new(part("main"), self.text.clone())
            .tooltip(Some(self.hint))
            .radius(RADIUS)
            .on_click(Some(self.on_click))
            .render(window, cx)
            .rounded_r(pt(0.0))
            .h(pt(CONTROL_HEIGHT))
            .px(pt(BUTTON_PAD_X))
            .whitespace_nowrap()
            .role_text(TextRole::Body)
            .strong()
            .text_color(pal.primary_fg)
            .bg(pal.primary)
            .hover(|style| style.bg(hovered_fill(&pal, pal.primary)))
            .child(self.text.clone());
        let name = format!("Chọn loại để {}", self.text.to_lowercase()).into();
        let arrow = Arrow { id: part("arrow").into(), name, open: false };
        let rows = self.rows;
        let menu = popover(part("menu"), arrow, 200.0, move |close, window, cx| rows(close, window, cx));
        div().flex().flex_none().child(main).child(menu)
    }
}
