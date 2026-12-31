//! Centered confirmation over a scrim.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, FocusHandle, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::FocusTrapElement;

use super::button::Button;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, popup_shadow, pt, pt_px};
use crate::ui_core::type_scale::TextRole;

const WIDTH: f32 = 400.0;
const MIN_WIDTH: f32 = 200.0;

/// Button a dialog was closed with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialogChoice {
    Confirm,
    Cancel,
    Alternate,
}

type ChoiceHandler = Rc<dyn Fn(DialogChoice, &mut Window, &mut App)>;

/// Covers its parent, which must be the window's root. Escape cancels, so `focus` has to be
/// focused when the dialog opens.
#[derive(IntoElement)]
pub struct Dialog {
    focus: FocusHandle,
    title: SharedString,
    body: SharedString,
    confirm: SharedString,
    cancel: SharedString,
    alternate: Option<SharedString>,
    choice: Option<AnyElement>,
    danger: bool,
    enabled: bool,
    on_choice: ChoiceHandler,
}

impl Dialog {
    pub fn new(
        focus: &FocusHandle,
        title: impl Into<SharedString>,
        body: impl Into<SharedString>,
        confirm: impl Into<SharedString>,
        cancel: impl Into<SharedString>,
        on_choice: impl Fn(DialogChoice, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            focus: focus.clone(),
            title: title.into(),
            body: body.into(),
            confirm: confirm.into(),
            cancel: cancel.into(),
            alternate: None,
            choice: None,
            danger: false,
            enabled: true,
            on_choice: Rc::new(on_choice),
        }
    }

    /// Third button, drawn as the primary action at the right ("Lưu" next to "Bỏ thay đổi").
    pub fn alternate(mut self, text: impl Into<SharedString>) -> Self {
        self.alternate = Some(text.into());
        self
    }

    /// Something to choose below the text ("Không hỏi lại").
    pub fn choice(mut self, choice: impl IntoElement) -> Self {
        self.choice = Some(choice.into_any_element());
        self
    }

    /// The confirming button destroys something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Whether every button but cancel can be used, `false` while the action runs.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pal = palette(cx);
        let screen = window.viewport_size().width;
        let width = (screen - pt_px(32.0, window)).min(pt_px(WIDTH, window)).max(pt_px(MIN_WIDTH, window));
        let answer = |button: Button, choice: DialogChoice| {
            let on_choice = self.on_choice.clone();
            button.on_click(move |_, window, cx| on_choice(choice, window, cx))
        };
        let has_alternate = self.alternate.is_some();
        let confirm = match (self.danger, has_alternate) {
            (true, _) => Button::danger("dialog-confirm", self.confirm),
            (false, true) => Button::secondary("dialog-confirm", self.confirm),
            (false, false) => Button::primary("dialog-confirm", self.confirm),
        };
        let confirm = answer(confirm.enabled(self.enabled), DialogChoice::Confirm);
        let cancel = answer(Button::secondary("dialog-cancel", self.cancel), DialogChoice::Cancel);
        let alternate = self.alternate.map(|text| {
            answer(Button::primary("dialog-alternate", text).enabled(self.enabled), DialogChoice::Alternate)
        });
        let buttons = div().flex().justify_end().gap(pt(8.0)).pt(pt(4.0)).map(|row| match alternate {
            Some(alternate) => row.child(confirm).child(cancel).child(alternate),
            None => row.child(cancel).child(confirm),
        });
        let on_choice = self.on_choice;
        let card = div()
            .flex()
            .flex_col()
            .w(width)
            .p(pt(19.0))
            .gap(pt(10.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .child(div().role_text(TextRole::Title).strong().text_color(pal.text_primary).child(self.title.clone()))
            .child(div().role_text(TextRole::Body).text_color(pal.text_secondary).child(self.body))
            .children(self.choice.map(|choice| div().flex().pt(pt(4.0)).role_text(TextRole::Body).child(choice)))
            .child(buttons);
        div()
            .id("dialog")
            .role(Role::AlertDialog)
            .aria_label(self.title)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    on_choice(DialogChoice::Cancel, window, cx);
                }
            })
            .child(card)
            .focus_trap("dialog-focus", &self.focus)
    }
}
