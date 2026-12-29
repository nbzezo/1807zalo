//! Dropdown that picks one of a few named values.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::popover::Popover;
use gpui_component::Selectable;

use super::paint::{drop_arrow, ARROW_WIDTH};
use super::popup::{measure, padded_popover, place_of, popup_anchor, Close, Place, MENU_PAD};
use super::press::Press;
use crate::gpui_ui::fonts::line_ratio;
use crate::gpui_ui::text::{text_width, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent};
use crate::ui_core::type_scale::{size, TextRole};

/// Between two values of the list.
const ROW_GAP: f32 = 6.0;

/// Beside the text, between the text and the arrow, and beside the arrow.
const PAD: f32 = 9.0;
const ARROW_GAP: f32 = 8.0;
const ARROW_PAD: f32 = 2.1;
/// What the closed box holds besides its text: both edges, the padding and the arrow.
const AROUND_TEXT: f32 = 2.0 * (1.0 + PAD) + ARROW_GAP + 2.0 * ARROW_PAD + ARROW_WIDTH;

/// Color of the closed box.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Raised,
    Filled,
    Sunken,
}

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    name: SharedString,
    options: Rc<[SharedString]>,
    chosen: usize,
    width: f32,
    look: Look,
    empty: SharedString,
    on_change: ChangeHandler,
}

impl Select {
    /// `chosen` and the argument of `on_change` index `options`; `width` is that of the closed box.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        chosen: usize,
        width: f32,
        on_change: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        Self {
            id: id.into(),
            name: name.into(),
            options,
            chosen,
            width,
            look: Look::Raised,
            empty: SharedString::default(),
            on_change: Rc::new(on_change),
        }
    }

    /// Filled like the buttons of the settings.
    pub fn filled(mut self) -> Self {
        self.look = Look::Filled;
        self
    }

    /// In the color of a text field.
    pub fn sunken(mut self) -> Self {
        self.look = Look::Sunken;
        self
    }

    /// Shown while nothing is chosen.
    pub fn empty_text(mut self, text: impl Into<SharedString>) -> Self {
        self.empty = text.into();
        self
    }
}

/// Box like a closed [`Select`] that shows `text` and opens `rows` of its own. It is `width` wide,
/// or as wide as its text needs.
pub fn drop_down(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    text: impl Into<SharedString>,
    width: f32,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Popover {
    let id = id.into();
    let trigger = Trigger {
        id: (id.clone(), "value").into(),
        name: name.into(),
        text: text.into(),
        width,
        grows: true,
        look: Look::Raised,
        open: false,
        place: None,
    };
    padded_popover(id, trigger, MENU_PAD, width - 14.0, rows)
}

/// Row of a dropdown list. The chosen one is tinted.
pub fn option_row(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    chosen: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (pal, text) = (palette(cx), text.into());
    Press::new(id, text.clone())
        .role(Role::ListBoxOption)
        .radius(8.0)
        .on_click(Some(Rc::new(move |_, window, cx| on_click(window, cx))))
        .render(window, cx)
        .aria_selected(chosen)
        .w_full()
        .px(pt(9.0))
        .py(pt(5.0))
        .border(pt(1.0))
        .border_color(transparent())
        .whitespace_nowrap()
        .map(|el| {
            if chosen {
                el.bg(pal.bg_selected)
            } else {
                el.hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
            }
        })
        .child(text)
}

/// Closed state: the chosen value and an arrow.
#[derive(IntoElement)]
struct Trigger {
    id: ElementId,
    name: SharedString,
    text: SharedString,
    width: f32,
    /// Whether a longer text makes the box wider instead of being cut.
    grows: bool,
    look: Look,
    open: bool,
    place: Option<Place>,
}

impl Selectable for Trigger {
    fn selected(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let fill = match (self.open, self.look) {
            (false, Look::Raised) => pal.bg_elevated,
            (false, Look::Sunken) => pal.bg_input,
            (false, Look::Filled) if !pal.is_dark => pal.bg_input_track,
            _ => pal.bg_hover,
        };
        let width = if self.grows {
            let text = text_width(self.text.clone(), size(TextRole::Body), window);
            self.width.max((text + AROUND_TEXT).ceil())
        } else {
            self.width
        };
        let hovered_edge = if self.look == Look::Sunken && !self.open { pal.border } else { pal.primary };
        let highlight = |fill, border| move |style: gpui::StyleRefinement| style.bg(fill).border_color(border);
        Press::new(self.id, format!("{}: {}", self.name, self.text))
            .role(Role::ComboBox)
            .radius(8.0)
            .render(window, cx)
            .w(pt(width))
            .px(pt(PAD))
            .py(pt(5.0))
            .gap(pt(ARROW_GAP))
            .border(pt(1.0))
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .bg(fill)
            .border_color(if self.open { pal.primary } else { pal.border })
            .hover(highlight(pal.bg_hover, hovered_edge))
            .children(self.place.map(measure))
            .child(div().flex_1().min_w_0().truncate().child(self.text))
            .child(div().px(pt(ARROW_PAD)).child(drop_arrow(pal.text_primary)))
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, name, options, chosen, width, look, empty, on_change } = self;
        let text = options.get(chosen).cloned().unwrap_or(empty);
        let place = place_of(&id, window, cx);
        let row = size(TextRole::Body) * line_ratio() + 12.0;
        let height = options.len() as f32 * (row + ROW_GAP) - ROW_GAP + 2.0 * (MENU_PAD + 1.0);
        let anchor = popup_anchor(&place, height, window);
        let value = (id.clone(), "value").into();
        let trigger = Trigger { id: value, name, text, width, grows: false, look, open: false, place: Some(place) };
        let row_id = id.clone();
        padded_popover(id, trigger, MENU_PAD, width - 14.0, move |close, window, cx| {
            let rows = options.iter().enumerate().map(|(index, option)| {
                let (close, on_change) = (close.clone(), on_change.clone());
                let pick = move |window: &mut Window, cx: &mut App| {
                    if index != chosen {
                        on_change(index, window, cx);
                    }
                    close(window, cx);
                };
                option_row((row_id.clone(), index.to_string()), option.clone(), index == chosen, pick, window, cx)
                    .when(index > 0, |el| el.mt(pt(ROW_GAP)))
                    .into_any_element()
            });
            rows.collect()
        })
        .anchor(anchor)
    }
}
