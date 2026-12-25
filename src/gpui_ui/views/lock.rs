//! Lock screen: the passcode entry that opens the app again.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, Context, Div, Entity, EventEmitter, Focusable, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::app_core::model::lock::LockModel;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::app_lock::{classify_sleep_jump, PasscodeMode};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size, Palette};
use crate::login::unix_now;
use crate::ui_core::passcode::{
    active_pin4_box_index, classify_pin4_submit, lockout_notice, pin_helper, sanitize_passcode_draft, Pin4SubmitAction,
    CORRUPTED_NOTICE, FORGOT_WARNING, PIN_INCOMPLETE,
};
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

/// Space between two rows, on top of the gap named at each place.
const ROW: f32 = 6.0;
/// How often the wait after wrong passcodes is counted down.
const COUNTDOWN: Duration = Duration::from_millis(500);
const DIGITS: usize = 4;

pub enum LockEvent {
    Opened,
    /// The computer slept, and somebody uses the app before the next look at the clock.
    Due,
}

pub struct LockView {
    model: LockModel,
    field: Entity<InputState>,
    /// Whether the passcode is readable while it is typed.
    shown: bool,
    epoch: Instant,
    /// When the wall clock was last looked at, in Unix seconds.
    last_wall: i64,
    countdown: Option<Task<()>>,
    _subscription: Subscription,
}

impl EventEmitter<LockEvent> for LockView {}

impl LockView {
    pub fn new(model: LockModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Nhập mật khẩu mở khoá").masked(true));
        let typed = cx.subscribe_in(&field, window, |view, _, event, window, cx| match event {
            InputEvent::Change => view.typed(window, cx),
            InputEvent::PressEnter { .. } => view.enter(window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        let epoch = cx.background_executor().now();
        Self { model, field, shown: false, epoch, last_wall: unix_now(), countdown: None, _subscription: typed }
    }

    pub fn model(&self) -> &LockModel {
        &self.model
    }

    fn now(&self, cx: &App) -> f64 {
        cx.background_executor().now().duration_since(self.epoch).as_secs_f64()
    }

    /// Whether the computer slept since the last call. Only the wall clock tells on Windows, where
    /// the clock of the interface goes on during sleep.
    pub fn slept(&mut self, now_unix: i64) -> bool {
        let last = std::mem::replace(&mut self.last_wall, now_unix);
        let config = &self.model.config;
        config.enabled && classify_sleep_jump(last, now_unix, config.lock_on_sleep).is_some()
    }

    pub fn note_activity(&mut self, cx: &mut Context<Self>) {
        if self.slept(unix_now()) {
            cx.emit(LockEvent::Due);
        }
        let now = self.now(cx);
        self.model.note_activity(now);
    }

    /// Follow the clocks. Returns whether the lock is due.
    pub fn tick(&mut self, cx: &App) -> bool {
        let now = self.now(cx);
        let slept = self.slept(unix_now());
        self.model.tick(now, unix_now(), false) || slept
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model.close();
        self.reset_field(window, cx);
        cx.notify();
    }

    /// Every account signed out because the passcode was forgotten.
    pub fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.now(cx);
        self.model.forget(now, unix_now());
        self.reset_field(window, cx);
        cx.notify();
    }

    fn reset_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = false;
        self.field.update(cx, |field, cx| {
            field.set_masked(true, window, cx);
            field.set_value("", window, cx);
        });
    }

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.field.read(cx).value();
        if raw.as_ref() == self.model.input {
            return;
        }
        let text = sanitize_passcode_draft(self.model.config.mode, &raw);
        if text != raw.as_ref() {
            self.field.update(cx, |field, cx| field.set_value(text.clone(), window, cx));
        }
        self.model.input = text;
        self.model.error = None;
        if self.model.config.mode == PasscodeMode::Pin4
            && classify_pin4_submit(&self.model.input, false) == Pin4SubmitAction::Submit
        {
            self.submit(window, cx);
        }
        cx.notify();
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.model.config.mode {
            PasscodeMode::Custom if !self.model.input.is_empty() => self.submit(window, cx),
            PasscodeMode::Pin4 if classify_pin4_submit(&self.model.input, true) == Pin4SubmitAction::Incomplete => {
                self.model.error = Some(PIN_INCOMPLETE.into());
            }
            _ => {}
        }
        cx.notify();
    }

    fn unlock_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.input.is_empty() {
            self.model.error = Some("Vui lòng nhập mật khẩu".into());
            self.model.focus_requested = true;
            cx.notify();
        } else {
            self.submit(window, cx);
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let candidate = std::mem::take(&mut self.model.input);
        let now = self.now(cx);
        if self.model.submit(&candidate, now, unix_now()) {
            self.reset_field(window, cx);
            cx.emit(LockEvent::Opened);
        } else {
            self.field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        cx.notify();
    }

    fn toggle_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = !self.shown;
        let masked = !self.shown;
        self.field.update(cx, |field, cx| field.set_masked(masked, window, cx));
        self.model.focus_requested = true;
        cx.notify();
    }

    fn sign_out_all(&mut self, cx: &mut Context<Self>) {
        if let Some(tx) = WORKER_TX.get() {
            let _ = tx.send(WorkerCmd::ForgetLockAndSignOutAll);
        }
        self.model.confirm_forgot = false;
        cx.notify();
    }

    /// Redraw until wrong passcodes no longer hold the lock.
    fn count_down(&mut self, cx: &mut Context<Self>) {
        if self.countdown.is_none() {
            self.countdown = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(COUNTDOWN).await;
                let _ = view.update(cx, |view, cx| {
                    view.countdown = None;
                    cx.notify();
                });
            }));
        }
    }

    fn entry(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let entry = match self.model.config.mode {
            PasscodeMode::Pin4 => self.pin(pal, window, cx),
            PasscodeMode::Custom => self.passcode(pal, window, cx),
        };
        let error = self.model.error.clone().map(|error| {
            div()
                .flex()
                .justify_center()
                .pt(pt(8.0 + ROW))
                .role_text(TextRole::Label)
                .text_color(pal.danger_text)
                .child(error)
        });
        div().w_full().child(entry).children(error)
    }

    fn toggle(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (text, hint) =
            if self.shown { ("Ẩn", "Ẩn mã khoá") } else { ("Hiện", "Hiện mã khoá để kiểm tra") };
        let press = Press::new("lock-show", hint)
            .tooltip(Some(hint.into()))
            .on_click(Some(Rc::new(cx.listener(|view, _, window, cx| view.toggle_shown(window, cx)))))
            .render(window, cx);
        show_button(press, text, self.shown, pal).into_any_element()
    }

    /// Four boxes over an invisible text field, which takes the keys and the clipboard.
    fn pin(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let focused = self.field.focus_handle(cx).is_focused(window) || self.model.focus_requested;
        let digits: Vec<char> = self.model.input.chars().take(DIGITS).collect();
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
                Some(digit) if self.shown => {
                    div().role_text(TextRole::Heading).strong().text_color(pal.text_primary).child(digit.to_string())
                }
                Some(_) => icon("●", 17.0).text_color(pal.primary),
                None if is_active => div().w(pt(1.8)).h(pt(16.0)).bg(pal.primary),
                None => icon("○", 16.0).text_color(pal.text_muted.opacity(0.55)),
            };
            let tint = pal.primary.opacity(if pal.is_dark { 0.14 } else { 0.08 });
            pin_box(pal.bg_input)
                .id(("lock-pin", index))
                .cursor_text()
                .border(pt(width))
                .border_color(color)
                .when(is_active, |el| el.bg(pal.bg_input.blend(tint)))
                .when(digit.is_none() && !is_active, |el| el.hover(|style| style.border_color(pal.primary_hover)))
                .on_mouse_down(MouseButton::Left, cx.listener(|view, _, window, cx| view.focus_field(window, cx)))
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
            .child(Input::new(&self.field).appearance(false).aria_label("Nhấn để nhập 4 chữ số PIN"));
        let helper = div()
            .id("lock-helper")
            .flex()
            .items_center()
            .h(pt(22.0))
            .cursor_pointer()
            .role_text(TextRole::Caption)
            .text_color(pal.text_muted)
            .on_mouse_down(MouseButton::Left, cx.listener(|view, _, window, cx| view.focus_field(window, cx)))
            .child(pin_helper(focused));
        let strip = div()
            .flex()
            .justify_center()
            .pl(pt(5.0))
            .pt(pt(7.0 + ROW))
            .gap(pt(8.0))
            .child(helper)
            .child(self.toggle(pal, window, cx));
        div().child(pin_row().relative().children(boxes).child(hidden)).child(strip)
    }

    fn focus_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        self.model.focus_requested = true;
        cx.notify();
    }

    fn passcode(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ready = !self.model.input.is_empty();
        let unlock = FormButton::primary("lock-open", "Mở khoá", ready)
            .full_width()
            .align_left()
            .height(36.0)
            .on_click(cx.listener(|view, _, window, cx| view.unlock_clicked(window, cx)));
        let unlock = if ready { unlock } else { unlock.tooltip("Nhập mật khẩu để mở khoá") };
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(pt(20.0))
                    .role_text(TextRole::Label)
                    .strong()
                    .text_color(pal.text_primary)
                    .child("Mật khẩu mở khoá"),
            )
            .child(div().pt(pt(4.0 + ROW)).child(
                TextField::new(&self.field, "Mật khẩu mở khoá").height(34.0).suffix(self.toggle(pal, window, cx)),
            ))
            .child(div().pt(pt(10.0 + ROW)).child(unlock))
    }

    /// Wrong passcodes hold the lock for `secs` more seconds.
    fn held(&self, secs: i64, pal: &Palette) -> Div {
        let entry = match self.model.config.mode {
            PasscodeMode::Pin4 => pin_row().children((0..DIGITS).map(|_| {
                pin_box(pal.bg_input.opacity(0.75))
                    .border(pt(1.0))
                    .border_color(pal.border.opacity(0.7))
                    .child(icon("○", 16.0).text_color(pal.text_muted.opacity(0.5)))
            })),
            PasscodeMode::Custom => div()
                .flex()
                .items_center()
                .h(pt(34.0))
                .pl(pt(13.0))
                .pr(pt(9.0))
                .rounded(pt(8.0))
                .border(pt(1.0))
                .border_color(pal.border)
                .bg(pal.bg_input)
                .opacity(0.5)
                .role_text(TextRole::Body)
                .text_color(pal.text_primary.opacity(0.6))
                .child(div().flex_1().child("Đang tạm khoá…"))
                .child(show_button(div(), "Hiện", false, pal)),
        };
        div().w_full().child(alert(lockout_notice(secs), pal)).child(entry.mt(pt(12.0 + ROW)))
    }

    fn forgot(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TEXT: &str = "Quên mã khoá? Đăng xuất";
        let toggle = |view: &mut Self, cx: &mut Context<Self>| {
            view.model.confirm_forgot = !view.model.confirm_forgot;
            cx.notify();
        };
        let link = Press::new("lock-forgot", TEXT)
            .on_click(Some(Rc::new(cx.listener(move |view, _, _, cx| toggle(view, cx)))))
            .render(window, cx)
            .role_text(TextRole::Label)
            .text_color(pal.link_text)
            .child(TEXT);
        let confirm = self.model.confirm_forgot.then(|| {
            let sign_out = FormButton::danger("lock-sign-out", "Xác nhận đăng xuất")
                .role(TextRole::Label)
                .radius(6.0)
                .on_click(cx.listener(|view, _, _, cx| view.sign_out_all(cx)));
            let keep = FormButton::raised("lock-keep", "Huỷ")
                .role(TextRole::Label)
                .on_click(cx.listener(move |view, _, _, cx| toggle(view, cx)));
            div()
                .w_full()
                .mt(pt(8.0 + ROW))
                .px(pt(11.0))
                .py(pt(9.0))
                .rounded(pt(8.0))
                .border(pt(1.0))
                .border_color(pal.border)
                .bg(pal.bg_chat_canvas)
                .role_text(TextRole::Label)
                .text_color(pal.text_secondary)
                .child(div().text_center().child(FORGOT_WARNING))
                .child(div().flex().pt(pt(8.0 + ROW)).gap(pt(8.0)).child(sign_out).child(keep))
        });
        div().flex().flex_col().items_center().w_full().child(link).children(confirm)
    }
}

impl Render for LockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let (width, height) = view_size(window);
        let height = height - title_bar::HEIGHT;
        let keys = if cfg!(target_os = "macos") { "Cmd+L" } else { "Ctrl+L" };
        let held = self.model.config.remaining_lockout_secs(unix_now());
        let body = if self.model.corrupted {
            div().w_full().child(alert(CORRUPTED_NOTICE.to_owned(), &pal))
        } else if held > 0 {
            self.count_down(cx);
            self.held(held, &pal)
        } else {
            let entry = self.entry(&pal, window, cx);
            if std::mem::take(&mut self.model.focus_requested) {
                let field = self.field.clone();
                window.defer(cx, move |window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
            }
            entry
        };
        let badge = div()
            .flex()
            .items_center()
            .justify_center()
            .size(pt(48.0))
            .rounded(pt(24.0))
            .bg(pal.primary.opacity(0.14))
            .text_color(pal.primary)
            .child(icon(lucide::LOCK, 22.0));
        let heading = div().role_text(TextRole::Heading).strong().text_color(pal.text_primary);
        let hint = div().role_text(TextRole::Label).text_color(pal.text_secondary);
        let card = div()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .w(pt((width - 32.0).clamp(240.0, 380.0) + 52.0))
            .px(pt(25.0))
            .py(pt(23.0))
            .mt(pt(((height - 360.0) * 0.42).max(24.0)))
            .mb(pt(24.0))
            .rounded(pt(14.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_elevated)
            .child(badge)
            .child(heading.pt(pt(10.0 + ROW)).child("Ứng dụng đang khoá"))
            .child(hint.pt(pt(4.0 + ROW)).child(format!("Nhập mã khoá để tiếp tục ({keys} để khoá nhanh)")))
            .child(body.mt(pt(16.0 + ROW)).mb(pt(15.0 + ROW)))
            .child(self.forgot(&pal, window, cx));
        div()
            .id("lock-screen")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_y_scroll()
            .bg(pal.bg_chat_canvas)
            .child(card)
    }
}

fn show_button<E: Styled + ParentElement>(button: E, text: &'static str, on: bool, pal: &Palette) -> E {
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

fn pin_row() -> Div {
    div().flex().justify_center().gap(pt(10.0))
}

fn pin_box(fill: gpui::Hsla) -> Div {
    div().flex().flex_none().items_center().justify_center().w(pt(44.0)).h(pt(48.0)).rounded(pt(9.0)).bg(fill)
}

/// Why the passcode cannot be entered now.
fn alert(text: String, pal: &Palette) -> Div {
    div()
        .w_full()
        .px(pt(11.0))
        .py(pt(9.0))
        .rounded(pt(8.0))
        .border(pt(1.0))
        .border_color(pal.danger_text)
        .bg(pal.danger.opacity(0.10))
        .role_text(TextRole::Label)
        .text_center()
        .text_color(pal.danger_text)
        .child(text)
}
