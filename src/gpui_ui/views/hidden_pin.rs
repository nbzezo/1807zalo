//! Asks for the PIN of hidden conversations before one opens.

use gpui::accesskit::Role;
use gpui::{
    div, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;
use zeroize::Zeroizing;

use crate::app_core::settings::AppSettings;
use crate::app_lock::{verify_hidden_pin_digest, PasscodeMode};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::ui_core::lucide;
use crate::ui_core::passcode::sanitize_passcode_draft;
use crate::ui_core::type_scale::TextRole;

/// What the PIN is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinFor {
    Opening,
    /// The conversation is no longer to be hidden.
    Showing,
}

impl PinFor {
    /// Title, explanation and button.
    fn texts(self) -> [&'static str; 3] {
        match self {
            Self::Opening => {
                ["Mở khoá cuộc trò chuyện ẩn", "Nhập mã PIN 4 số để xem nội dung cuộc trò chuyện này.", "Mở khoá"]
            }
            Self::Showing => {
                ["Bỏ ẩn cuộc trò chuyện", "Nhập mã PIN 4 số để xác nhận bỏ ẩn cuộc trò chuyện này.", "Bỏ ẩn"]
            }
        }
    }
}

pub enum HiddenPinEvent {
    /// The PIN was right for the conversation with this id.
    Unlocked(String),
    Forgotten,
    Closed,
}

pub struct HiddenPin {
    thread_id: String,
    reason: PinFor,
    settings: Entity<AppSettings>,
    field: Entity<InputState>,
    typed: Zeroizing<String>,
    error: Option<&'static str>,
    focus: FocusHandle,
    _subscription: Subscription,
}

impl EventEmitter<HiddenPinEvent> for HiddenPin {}

impl HiddenPin {
    /// Takes the focus.
    pub fn new(
        thread_id: String,
        reason: PinFor,
        settings: Entity<AppSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("••••").masked(true));
        field.update(cx, |field, cx| field.focus(window, cx));
        let typed = cx.subscribe_in(&field, window, |view, field, event, window, cx| match event {
            InputEvent::Change => {
                let raw = field.read(cx).value();
                let digits = sanitize_passcode_draft(PasscodeMode::Pin4, &raw);
                // Enter reaches the field as text too, without changing it.
                if digits != *view.typed {
                    view.typed = Zeroizing::new(digits.clone());
                    view.error = None;
                    cx.notify();
                }
                if digits != raw.as_ref() {
                    field.update(cx, |field, cx| field.set_value(digits, window, cx));
                }
            }
            InputEvent::PressEnter { .. } => view.submit(cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        Self {
            thread_id,
            reason,
            settings,
            field,
            typed: Zeroizing::default(),
            error: None,
            focus: cx.focus_handle(),
            _subscription: typed,
        }
    }

    pub fn error(&self) -> Option<&'static str> {
        self.error
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let pin = self.field.read(cx).value();
        let settings = self.settings.read(cx);
        if verify_hidden_pin_digest(&pin, &settings.hidden_chat_pin_salt, &settings.hidden_chat_pin_hash) {
            cx.emit(HiddenPinEvent::Unlocked(self.thread_id.clone()));
        } else {
            self.error = Some("Mã PIN không đúng");
        }
        cx.notify();
    }
}

impl Render for HiddenPin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let [heading, about, unlock] = self.reason.texts();
        let width = (view_size(window).0 - 32.0).clamp(260.0, 360.0);
        let label = |text: &'static str| div().role_text(TextRole::Label).child(text);
        let close = Press::new("pin-close", "Đóng")
            .on_click(Some(std::rc::Rc::new(cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Closed)))))
            .render(window, cx)
            .justify_center()
            .size(pt(24.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover))
            .child(icon(lucide::X, 14.0));
        let title = div().flex_1().min_w_0().mb(pt(5.0)).role_text(TextRole::Title).child(heading);
        let unlock = FormButton::primary("pin-unlock", unlock, true)
            .role(TextRole::Label)
            .height(30.0)
            .on_click(cx.listener(|view, _, _, cx| view.submit(cx)));
        let cancel = FormButton::filled("pin-cancel", "Huỷ")
            .role(TextRole::Label)
            .height(30.0)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Closed)));
        let forgotten = Press::new("pin-forgotten", "Quên mã PIN?")
            .on_click(Some(std::rc::Rc::new(cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Forgotten)))))
            .render(window, cx)
            .role_text(TextRole::Label)
            .text_color(pal.link_text)
            .child("Quên mã PIN?");
        let buttons = div().flex().items_center().gap(pt(8.0)).child(unlock).child(cancel);
        let about = label(about).text_color(pal.text_secondary);
        let card = div()
            .flex()
            .flex_col()
            .w(pt(width))
            .p(pt(18.0))
            .pb(pt(16.0))
            .gap(pt(6.0))
            .bg(pal.bg_elevated)
            .border(pt(1.2))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .text_color(pal.text_primary)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().items_center().child(title).child(close))
            .child(about.pt(pt(5.0)))
            .child(label("Mã PIN (4 chữ số)").pt(pt(10.0)))
            .child(div().pb(pt(8.0)).child(TextField::new(&self.field, "Mã PIN (4 chữ số)").height(30.0).tight()))
            .children(self.error.map(|error| label(error).pb(pt(6.0)).text_color(pal.danger_text)))
            .child(buttons.child(div().flex_1()).child(forgotten));
        div()
            .id("hidden-pin")
            .role(Role::Dialog)
            .aria_label(heading)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(crate::gpui_ui::theme::dim(&pal))
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Closed)))
            .child(card)
            .focus_trap("hidden-pin-focus", &self.focus)
    }
}
