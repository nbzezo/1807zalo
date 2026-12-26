//! Text fields. Editing, selection and input methods come from `gpui-component`; the frame is ours.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use crate::gpui_ui::fonts;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::lucide;
use crate::ui_core::type_scale::{self, TextRole};

/// Side of the text the search icon is at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

/// Single-line text field.
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
    name: SharedString,
    search: Option<Edge>,
    height: Option<f32>,
    pad_x: f32,
    suffix: Option<AnyElement>,
}

impl TextField {
    /// `name` is what a screen reader says; the placeholder belongs to `state`.
    pub fn new(state: &Entity<InputState>, name: impl Into<SharedString>) -> Self {
        Self { state: state.clone(), name: name.into(), search: None, height: None, pad_x: 10.0, suffix: None }
    }

    /// Height of the frame, when it does not follow the text.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Text nearer to the frame, as in the dialogs of the main screen.
    pub fn tight(mut self) -> Self {
        self.pad_x = 6.0;
        self
    }

    /// Control inside the frame, after the text.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }

    /// Lower frame led by a search icon.
    pub fn search(mut self) -> Self {
        self.search = Some(Edge::Start);
        self
    }

    /// Lower frame with a search icon after the text.
    pub fn search_at_end(mut self) -> Self {
        self.search = Some(Edge::End);
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let focused = self.state.focus_handle(cx).is_focused(window);
        let line = type_scale::size(TextRole::Body) * fonts::line_ratio();
        let border = if focused { 1.4 } else { 1.0 };
        let (pad_x, pad_y) = if self.search.is_some() { (8.0, 3.0) } else { (self.pad_x, 6.0) };
        let glass = || icon(lucide::SEARCH, 14.0).text_color(pal.text_muted);
        let input = Input::new(&self.state).appearance(false).aria_label(self.name.clone());
        let input = Styled::h(input, pt(line + 4.0)).px(pt(4.0)).py(pt(2.0)).role_text(TextRole::Body);
        div()
            .debug_selector(|| self.name.to_string())
            .flex()
            .items_center()
            .w_full()
            .gap(pt(6.0))
            .px(pt(pad_x - border))
            .py(pt(pad_y - border))
            .when(self.search.is_some(), |el| el.h(pt(29.0)))
            .when_some(self.height, |el, height| el.h(pt(height)))
            .bg(pal.bg_input)
            .border(pt(border))
            .border_color(if focused { pal.primary } else { pal.border })
            .rounded(pt(8.0))
            .text_color(pal.text_primary)
            .when(self.search == Some(Edge::Start), |el| el.child(glass()))
            .child(input)
            .when(self.search == Some(Edge::End), |el| el.child(glass()))
            .children(self.suffix)
    }
}
