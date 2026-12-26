//! Attachment tiles of a file grid.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, img, App, ClickEvent, ElementId, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    RenderOnce, SharedString, Styled, StyledImage, Window,
};

use super::paint::dashed_outline;
use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::control_metrics::FILE_TILE_HEIGHT;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Attached file: a kind badge ("DOC", "XLS"), the name and a detail line. The body opens the
/// file, ✕ removes it.
#[derive(IntoElement)]
pub struct FileTile {
    id: ElementId,
    kind: SharedString,
    name: SharedString,
    detail: SharedString,
    /// Drawn in place of the kind.
    picture: Option<Arc<RenderImage>>,
    on_open: ClickHandler,
    /// The room for ✕ is kept even without it.
    on_remove: Option<ClickHandler>,
}

impl FileTile {
    pub fn new(
        id: impl Into<ElementId>,
        kind: impl Into<SharedString>,
        name: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            name: name.into(),
            detail: detail.into(),
            picture: None,
            on_open: Rc::new(on_open),
            on_remove: None,
        }
    }

    /// Show a small picture of the file in place of its kind.
    pub fn picture(mut self, picture: Option<Arc<RenderImage>>) -> Self {
        self.picture = picture;
        self
    }

    pub fn on_remove(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for FileTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(36.0))
            .mr(pt(10.0))
            .rounded(pt(6.0))
            .bg(pal.bg_input_track)
            .role_text(TextRole::Caption)
            .strong()
            .text_color(pal.text_secondary)
            .map(|badge| match self.picture {
                Some(picture) => badge.child(img(picture).size_full().rounded(pt(6.0)).object_fit(ObjectFit::Fill)),
                None => badge.child(self.kind),
            });
        let remove = self.on_remove.map(|remove| {
            let name = format!("Gỡ tệp {}", self.name);
            Press::new((self.id.clone(), "remove"), name.clone())
                .tooltip(Some(name.into()))
                .on_click(Some(Rc::new(move |event, window, cx| {
                    cx.stop_propagation();
                    remove(event, window, cx);
                })))
                .render(window, cx)
                .occlude()
                .justify_center()
                .size(pt(24.0))
                .text_color(pal.text_muted)
                .child(icon(lucide::X, 13.0))
        });
        Press::new(self.id, format!("Mở tệp {}", self.name))
            .tooltip(Some(self.name.clone()))
            .radius(8.0)
            .on_click(Some(self.on_open))
            .render(window, cx)
            .w_full()
            .h(pt(FILE_TILE_HEIGHT))
            .pl(pt(7.0))
            .pr(pt(5.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .hover(|style| style.bg(pal.bg_hover))
            .child(badge)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .mr(pt(if remove.is_some() { 4.0 } else { 28.0 }))
                    .gap(pt(1.0))
                    .child(div().truncate().role_text(TextRole::Label).text_color(pal.text_primary).child(written(self.name)))
                    .child(div().truncate().role_text(TextRole::Caption).text_color(pal.text_muted).child(self.detail)),
            )
            .children(remove)
    }
}

/// Last tile of the grid: dashed, "Thêm hoặc kéo thả tệp".
#[derive(IntoElement)]
pub struct AddFileTile {
    id: ElementId,
    text: SharedString,
    hint: Option<SharedString>,
    enabled: bool,
    on_click: ClickHandler,
}

impl AddFileTile {
    pub fn new(
        id: impl Into<ElementId>,
        text: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), text: text.into(), hint: None, enabled: true, on_click: Rc::new(on_click) }
    }

    /// Tooltip that tells the other ways to add a file.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for AddFileTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        Press::new(self.id, self.text.clone())
            .enabled(self.enabled)
            .fade_disabled()
            .tooltip(self.hint)
            .radius(8.0)
            .on_click(Some(self.on_click))
            .render(window, cx)
            .justify_center()
            .w_full()
            .h(pt(FILE_TILE_HEIGHT))
            .gap(pt(3.0))
            .role_text(TextRole::Label)
            .text_color(if self.enabled { pal.text_secondary } else { pal.text_muted })
            .when(self.enabled, |el| el.hover(|style| style.bg(pal.bg_hover)))
            .child(dashed_outline(pal.text_muted.opacity(150.0 / 255.0), 8.0))
            .child(icon(lucide::PLUS, 12.0))
            .child(self.text)
    }
}
