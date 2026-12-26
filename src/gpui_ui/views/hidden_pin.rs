//! Asks for the PIN of hidden conversations before one opens, and sets, changes or takes it away.

use gpui::accesskit::Role;
use gpui::{
    div, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;
use zeroize::Zeroizing;

use super::settings_rows::{danger_button, label, main_button};
use crate::app_core::model::hidden_pin::{self, PinTask, TypedPins};
use crate::app_core::settings::AppSettings;
use crate::app_lock::PasscodeMode;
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
    /// The PIN itself is set, changed or taken away.
    Managing(PinTask),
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
            Self::Managing(task) => [task.title(), task.detail(), task.button()],
        }
    }

    /// Whether `ask` is asked for.
    fn asks(self, ask: Ask) -> bool {
        match (self, ask) {
            (Self::Managing(task), Ask::Current) => task.asks_current(),
            (Self::Managing(task), _) => task.asks_new(),
            _ => ask == Ask::Current,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Current,
    New,
    Confirm,
}

impl Ask {
    const ALL: [Self; 3] = [Self::Current, Self::New, Self::Confirm];

    fn name(self, reason: PinFor) -> &'static str {
        match self {
            Self::Current if matches!(reason, PinFor::Managing(_)) => "Mã PIN hiện tại",
            Self::Current => "Mã PIN (4 chữ số)",
            Self::New => "Mã PIN mới (4 chữ số)",
            Self::Confirm => "Xác nhận mã PIN",
        }
    }
}

pub enum HiddenPinEvent {
    /// The PIN was right for the conversation with this id.
    Unlocked(String),
    /// The PIN was set, changed or taken away.
    Managed(PinTask),
    Closed,
}

pub struct HiddenPin {
    thread_id: String,
    reason: PinFor,
    settings: Entity<AppSettings>,
    fields: [Entity<InputState>; 3],
    typed: TypedPins,
    error: Option<String>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<HiddenPinEvent> for HiddenPin {}

impl HiddenPin {
    /// Takes the focus. `thread_id` is empty when the PIN itself is changed.
    pub fn new(
        thread_id: String,
        reason: PinFor,
        settings: Entity<AppSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let fields = Ask::ALL.map(|_| cx.new(|cx| InputState::new(window, cx).placeholder("••••").masked(true)));
        let subscriptions = Ask::ALL.map(|ask| {
            cx.subscribe_in(&fields[ask as usize], window, move |view, _, event, window, cx| match event {
                InputEvent::Change => view.changed(ask, window, cx),
                InputEvent::PressEnter { .. } if ask != Ask::New => view.submit(cx),
                InputEvent::PressEnter { .. } | InputEvent::Focus | InputEvent::Blur => cx.notify(),
            })
        });
        let focus = cx.focus_handle();
        match Ask::ALL.into_iter().find(|ask| reason.asks(*ask)) {
            Some(first) => fields[first as usize].update(cx, |field, cx| field.focus(window, cx)),
            None => focus.focus(window, cx),
        }
        Self {
            thread_id,
            reason,
            settings,
            fields,
            typed: TypedPins::default(),
            error: None,
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn changed(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let field = &self.fields[ask as usize];
        let raw = field.read(cx).value();
        let digits = Zeroizing::new(sanitize_passcode_draft(PasscodeMode::Pin4, &raw));
        if *digits != raw.as_ref() {
            field.update(cx, |field, cx| field.set_value(digits.as_str().to_owned(), window, cx));
        }
        let typed = match ask {
            Ask::Current => &mut self.typed.current,
            Ask::New => &mut self.typed.new,
            Ask::Confirm => &mut self.typed.confirm,
        };
        // Enter reaches the field as text too, without changing it.
        if *typed != digits {
            *typed = digits;
            self.error = None;
            cx.notify();
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The PIN is not known any more: offer to take it away.
    fn forgotten(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reason = PinFor::Managing(PinTask::Forget);
        self.typed = TypedPins::default();
        self.error = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if let PinFor::Managing(task) = self.reason {
            let typed = &self.typed;
            match self.settings.update(cx, |settings, _| hidden_pin::apply(task, typed, settings)) {
                Ok(()) => cx.emit(HiddenPinEvent::Managed(task)),
                Err(why) => self.error = Some(why),
            }
        } else if hidden_pin::is_right(&self.typed.current, self.settings.read(cx)) {
            cx.emit(HiddenPinEvent::Unlocked(self.thread_id.clone()));
        } else {
            self.error = Some("Mã PIN không đúng".into());
        }
        cx.notify();
    }
}

impl Render for HiddenPin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let [heading, about, unlock] = self.reason.texts();
        let width = (view_size(window).0 - 32.0).clamp(260.0, 360.0);
        let close = Press::new("pin-close", "Đóng")
            .on_click(Some(std::rc::Rc::new(cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Closed)))))
            .render(window, cx)
            .justify_center()
            .size(pt(24.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover))
            .child(icon(lucide::X, 14.0));
        let title = div().flex_1().min_w_0().mb(pt(5.0)).role_text(TextRole::Title).child(heading);
        let on_submit = cx.listener(|view: &mut Self, _: &ClickEvent, _, cx| view.submit(cx));
        let unlock = match self.reason {
            PinFor::Managing(PinTask::Remove | PinTask::Forget) => {
                danger_button("pin-unlock", unlock).on_click(on_submit).into_any_element()
            }
            _ => main_button("pin-unlock", unlock).on_click(on_submit).into_any_element(),
        };
        let cancel = FormButton::filled("pin-cancel", "Huỷ")
            .role(TextRole::Label)
            .height(30.0)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(HiddenPinEvent::Closed)));
        let forgotten = (!matches!(self.reason, PinFor::Managing(_))).then(|| {
            Press::new("pin-forgotten", "Quên mã PIN?")
                .on_click(Some(std::rc::Rc::new(cx.listener(|view, _, window, cx| view.forgotten(window, cx)))))
                .render(window, cx)
                .role_text(TextRole::Label)
                .text_color(pal.link_text)
                .child("Quên mã PIN?")
        });
        let buttons = div().flex().items_center().gap(pt(8.0)).child(unlock).child(cancel);
        let fields = Ask::ALL.into_iter().filter(|ask| self.reason.asks(*ask)).map(|ask| {
            let name = ask.name(self.reason);
            let field = TextField::new(&self.fields[ask as usize], name).height(30.0).tight();
            div().flex().flex_col().gap(pt(6.0)).pb(pt(8.0)).child(label(name)).child(field)
        });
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
            .child(div().flex().flex_col().gap(pt(6.0)).pt(pt(10.0)).children(fields))
            .children(self.error.clone().map(|error| label(error).pb(pt(6.0)).text_color(pal.danger_text)))
            .child(buttons.child(div().flex_1()).children(forgotten));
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
