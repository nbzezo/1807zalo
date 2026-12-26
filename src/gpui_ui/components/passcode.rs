//! What a passcode is typed into: four boxes for a PIN, and the button that shows what was typed.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Div, Entity, InteractiveElement, MouseButton, MouseDownEvent, ParentElement, Stateful, Styled, Window,
};
use gpui_component::input::{Input, InputState};

use super::press::{ClickHandler, Press};
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{pt, Palette};
use crate::ui_core::passcode::active_pin4_box_index;
use crate::ui_core::type_scale::TextRole;

pub const DIGITS: usize = 4;

/// Size of the boxes of a PIN and the room between two.
#[derive(Clone, Copy)]
pub struct PinSize {
    pub width: f32,
    pub height: f32,
    pub gap: f32,
}

impl PinSize {
    /// Alone in the middle of the lock screen.
    pub const LARGE: Self = Self { width: 44.0, height: 48.0, gap: 10.0 };
    /// In a form.
    pub const SMALL: Self = Self { width: 40.0, height: 42.0, gap: 8.0 };

    pub fn row(self) -> Div {
        div().flex().gap(pt(self.gap))
    }

    pub fn empty_box(self) -> Div {
        div().flex().flex_none().items_center().justify_center().w(pt(self.width)).h(pt(self.height)).rounded(pt(9.0))
    }
}

/// Four boxes that show `typed`, over an invisible field that takes the keys and the clipboard.
/// `on_press` has to put the focus there.
pub fn pin_boxes(
    id: &'static str,
    typed: &str,
    look: (PinSize, bool, bool),
    field: &Entity<InputState>,
    on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + Clone + 'static,
    pal: &Palette,
) -> Div {
    let (size, focused, shown) = look;
    let digits: Vec<char> = typed.chars().take(DIGITS).collect();
    let active = active_pin4_box_index(digits.len(), focused);
    let boxes = (0..DIGITS).map(|index| {
        let digit = digits.get(index).copied();
        let is_active = active == Some(index);
        let (width, color) = match digit {
            _ if is_active => (1.6, pal.primary),
            Some(_) if focused => (1.3, pal.primary.opacity(0.75)),
            Some(_) => (1.3, pal.border),
            None => (1.0, pal.border),
        };
        let content = match digit {
            Some(digit) if shown => {
                div().role_text(TextRole::Heading).strong().text_color(pal.text_primary).child(digit.to_string())
            }
            Some(_) => icon("●", 17.0).text_color(pal.primary),
            None if is_active => div().w(pt(1.8)).h(pt(16.0)).bg(pal.primary),
            None => icon("○", 16.0).text_color(pal.text_muted.opacity(0.55)),
        };
        let tint = pal.primary.opacity(if pal.is_dark { 0.14 } else { 0.08 });
        size.empty_box()
            .bg(if is_active { pal.bg_input.blend(tint) } else { pal.bg_input })
            .id((id, index))
            .cursor_text()
            .border(pt(width))
            .border_color(color)
            .when(digit.is_none() && !is_active, |el| el.hover(|style| style.border_color(pal.primary_hover)))
            .on_mouse_down(MouseButton::Left, on_press.clone())
            .child(content)
    });
    let boxes: Vec<_> = boxes.collect();
    let hidden = div()
        .absolute()
        .top_0()
        .left_0()
        .size(pt(2.0))
        .overflow_hidden()
        .opacity(0.0)
        .child(Input::new(field).appearance(false).aria_label("Nhấn để nhập 4 chữ số PIN"));
    size.row().relative().children(boxes).child(hidden)
}

/// Button that shows or hides what was typed.
pub fn show_toggle(
    id: impl Into<gpui::ElementId>,
    shown: bool,
    on_click: ClickHandler,
    pal: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (text, hint) = if shown { ("Ẩn", "Ẩn mã khoá") } else { ("Hiện", "Hiện mã khoá để kiểm tra") };
    let press = Press::new(id, hint).tooltip(Some(hint.into())).on_click(Some(on_click)).render(window, cx);
    show_button(press, text, shown, pal)
}

pub fn show_button<E: Styled + ParentElement>(button: E, text: &'static str, on: bool, pal: &Palette) -> E {
    let accent = if pal.is_dark { pal.primary_hover } else { pal.primary };
    button
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(pt(27.0))
        .min_w(pt(42.0))
        .px(pt(9.0))
        .rounded(pt(6.0))
        .border(pt(1.0))
        .border_color(pal.border.opacity(0.75))
        .bg(if on { pal.primary.opacity(0.14) } else { pal.bg_hover.opacity(0.8) })
        .role_text(TextRole::Label)
        .text_color(if on { accent } else { pal.text_secondary })
        .child(text)
}
