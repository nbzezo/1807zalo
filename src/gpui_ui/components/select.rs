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

use super::paint::drop_arrow;
use super::popup::{padded_popover, Close, MENU_PAD};
use super::press::Press;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, transparent};
use crate::ui_core::type_scale::TextRole;

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    name: SharedString,
    options: Rc<[SharedString]>,
    chosen: usize,
    width: f32,
    filled: bool,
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
        Self { id: id.into(), name: name.into(), options, chosen, width, filled: false, on_change: Rc::new(on_change) }
    }

    /// Filled like the buttons of the settings.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
}

/// Box like a closed [`Select`] that shows `text` and opens `rows` of its own.
pub fn drop_down(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    text: impl Into<SharedString>,
    width: f32,
    rows: impl Fn(&Close, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
) -> Popover {
    let id = id.into();
    let trigger =
        Trigger { id: (id.clone(), "value").into(), name: name.into(), text: text.into(), width, filled: false, open: false };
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
    filled: bool,
    open: bool,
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
        let fill = match (self.open, self.filled) {
            (false, false) => pal.bg_elevated,
            (false, true) if !pal.is_dark => pal.bg_input_track,
            _ => pal.bg_hover,
        };
        let highlight = |fill, border| move |style: gpui::StyleRefinement| style.bg(fill).border_color(border);
        Press::new(self.id, format!("{}: {}", self.name, self.text))
            .role(Role::ComboBox)
            .radius(8.0)
            .render(window, cx)
            .w(pt(self.width))
            .px(pt(9.0))
            .py(pt(5.0))
            .gap(pt(8.0))
            .border(pt(1.0))
            .role_text(TextRole::Body)
            .text_color(pal.text_primary)
            .bg(fill)
            .border_color(if self.open { pal.primary } else { pal.border })
            .hover(highlight(pal.bg_hover, pal.primary))
            .child(div().flex_1().min_w_0().truncate().child(self.text))
            .child(div().px(pt(2.1)).child(drop_arrow(pal.text_primary)))
    }
}

impl RenderOnce for Select {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Self { id, name, options, chosen, width, filled, on_change } = self;
        let text = options.get(chosen).cloned().unwrap_or_default();
        let trigger = Trigger { id: (id.clone(), "value").into(), name, text, width, filled, open: false };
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
                    .when(index > 0, |el| el.mt(pt(6.0)))
                    .into_any_element()
            });
            rows.collect()
        })
    }
}
