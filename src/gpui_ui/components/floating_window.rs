//! Titled card floating in the middle of the window.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::paint::close_cross;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, window_shadow};
use crate::ui_core::type_scale::{self, TextRole};

const PAD: f32 = 13.0;
/// The same around small windows and questions.
const SMALL_PAD: f32 = 5.0;
const ASKING_PAD: f32 = 17.0;
/// The same at the sides of a window that shows a document.
pub const ROOMY_PAD: f32 = 17.0;
/// Title row with the line under it.
const HEADER: f32 = 49.0;
const CLOSE: f32 = 21.0;
const CLOSE_HINT: &str = "Đóng";

/// Covers its parent without blocking what is around the card.
#[derive(IntoElement)]
pub struct FloatingWindow {
    id: ElementId,
    title: SharedString,
    /// Icon before the title.
    glyph: Option<&'static str>,
    content: AnyElement,
    /// Width and height of the card, when they do not follow its content.
    size: Option<(f32, f32)>,
    /// The card has the measures of a window that shows a document.
    roomy: bool,
    /// Width of a card in the upper left corner, as high as its content.
    corner: Option<f32>,
    /// Width of a card framed in the accent color.
    framed: Option<f32>,
    /// Width of a card in the middle, as high as its content.
    wide: Option<f32>,
    /// Focus of the card. Kept off its surroundings, which would take clicks from what is there.
    focus: Option<FocusHandle>,
    /// Drawn without a cross, like a window whose content has a button to close it.
    plain: bool,
    /// `None`: only the buttons of the content close it.
    on_close: Option<ClickHandler>,
}

impl FloatingWindow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
        on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let on_close: ClickHandler = Rc::new(on_close);
        Self { on_close: Some(on_close), ..Self::bare(id, title, content) }
    }

    /// Card this wide for a question that its content answers, with much room around it and no shadow.
    pub fn asking(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        content: impl IntoElement,
        width: f32,
    ) -> Self {
        Self { wide: Some(width), ..Self::bare(id, title, content) }
    }

    fn bare(id: impl Into<ElementId>, title: impl Into<SharedString>, content: impl IntoElement) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            glyph: None,
            content: content.into_any_element(),
            size: None,
            roomy: false,
            corner: None,
            framed: None,
            wide: None,
            focus: None,
            plain: false,
            on_close: None,
        }
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn without_cross(mut self) -> Self {
        self.plain = true;
        self
    }

    /// Icon before the title.
    pub fn led_by(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Card this wide, framed in the accent color.
    pub fn framed(mut self, width: f32) -> Self {
        self.framed = Some(width);
        self
    }

    /// Card this wide in the upper left corner, with less room around its content.
    pub fn in_corner(mut self, width: f32) -> Self {
        self.corner = Some(width);
        self
    }

    /// Card for a question: as large as given, with less room around its content.
    pub fn sized(mut self, width: f32, height: f32) -> Self {
        self.size = Some((width, height));
        self
    }

    /// Card around content this wide, as high as it, with less room around it.
    pub fn as_wide_as(mut self, width: f32) -> Self {
        self.wide = Some(width + 2.0 * (SMALL_PAD + 1.0));
        self
    }

    /// Window for a document, as large as given. Its content is narrower by twice [`ROOMY_PAD`].
    pub fn holding(mut self, width: f32, height: f32) -> Self {
        self.roomy = true;
        self.size = Some((width, height));
        self
    }
}

impl RenderOnce for FloatingWindow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let (pad, header) = match self.framed {
            _ if self.roomy => (ROOMY_PAD, HEADER),
            _ if self.on_close.is_none() => (ASKING_PAD, 56.0),
            _ if self.size.is_some() || self.corner.or(self.wide).is_some() => (SMALL_PAD, 36.0),
            Some(_) => (19.0, 52.0),
            None => (PAD, HEADER),
        };
        let (line, radius) = if self.framed.is_some() { (pal.primary, 14.0) } else { (pal.border, 12.0) };
        let is_asking = self.on_close.is_none();
        let close = self.on_close.filter(|_| !self.plain).map(|on_close| {
            Press::new((self.id.clone(), "close"), CLOSE_HINT)
                .on_click(Some(on_close))
                .render(window, cx)
                .justify_center()
                .size(pt(CLOSE))
                .text_color(pal.text_primary)
                .child(close_cross())
        });
        let title = div().min_w_0().truncate().role_text(TextRole::Heading).child(self.title.clone());
        let glyph = self.glyph.map(|glyph| icon(glyph, type_scale::size(TextRole::Heading)));
        let title =
            div().flex().flex_1().min_w_0().items_center().justify_center().gap(pt(5.0)).children(glyph).child(title);
        let header = div()
            .flex()
            .items_center()
            .flex_none()
            .h(pt(header))
            .px(pt(pad))
            .gap(pt(8.0))
            .bg(pal.bg_hover)
            .rounded_t(pt(radius - 1.0))
            .border_b(pt(1.0))
            .border_color(line)
            .child(title)
            .children(close);
        let content = div().p(pt(pad)).when(self.roomy, |el| el.py(pt(PAD)).flex_1().min_h_0()).child(self.content);
        let content = content.when(self.framed.is_some(), |el| el.pt(pt(17.0)).pb(pt(15.0)));
        let content = content.when(is_asking, |el| el.pt(pt(19.0)));
        let card = div()
            .id(self.id)
            .role(Role::Dialog)
            .aria_label(self.title)
            .flex()
            .flex_col()
            .flex_none()
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(line)
            .rounded(pt(radius))
            .when(!is_asking, |el| el.shadow(window_shadow(&pal, window)))
            .text_color(pal.text_primary)
            .occlude()
            .when_some(self.focus, |el, focus| el.track_focus(&focus))
            .when_some(self.size, |el, (width, height)| el.w(pt(width)).h(pt(height)))
            .when_some(self.framed.or(self.corner).or(self.wide), |el, width| el.w(pt(width)))
            .child(header)
            .child(content);
        let place = div().absolute().inset_0().flex();
        match self.corner {
            Some(_) => place.items_start().p(pt(16.0)).child(card),
            None => place.items_center().justify_center().child(card),
        }
    }
}
