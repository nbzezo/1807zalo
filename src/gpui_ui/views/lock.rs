//! Lock screen: the passcode entry that opens the app again.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, App, AppContext, Context, Div, Entity, EventEmitter, Focusable, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::calls::Calls;
use crate::app_core::model::calls;
use crate::app_core::model::lock::{self, LockForm, LockModel};
use crate::app_core::worker::{set_idle_lock_timeout_secs, WorkerCmd, WORKER_TX};
use crate::app_lock::{classify_sleep_jump, AppLockConfig, PasscodeMode};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::passcode::{pin_boxes, show_button, show_toggle, PinSize, DIGITS};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, view_size, Palette};
use crate::login::unix_now;
use crate::ui_core::passcode::{
    classify_pin4_submit, lockout_notice, pin_helper, sanitize_passcode_draft, Pin4SubmitAction, CORRUPTED_NOTICE,
    FORGOT_WARNING, PIN_INCOMPLETE,
};
use crate::ui_core::type_scale::TextRole;
use crate::ui_core::{lucide, title_bar};

/// Space between two rows, on top of the gap named at each place.
const ROW: f32 = 6.0;
/// How often the wait after wrong passcodes is counted down.
const COUNTDOWN: Duration = Duration::from_millis(500);
const SIZE: PinSize = PinSize::LARGE;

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
    calls: Entity<Calls>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<LockEvent> for LockView {}

impl LockView {
    pub fn new(model: LockModel, calls: Entity<Calls>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Nhập mật khẩu mở khoá").masked(true));
        let typed = cx.subscribe_in(&field, window, |view, _, event, window, cx| match event {
            InputEvent::Change => view.typed(window, cx),
            InputEvent::PressEnter { .. } => view.enter(window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        });
        let followed = cx.observe(&calls, |_, _, cx| cx.notify());
        let epoch = cx.background_executor().now();
        Self {
            model,
            field,
            shown: false,
            epoch,
            last_wall: unix_now(),
            countdown: None,
            calls,
            _subscriptions: [typed, followed],
        }
    }

    pub fn model(&self) -> &LockModel {
        &self.model
    }

    /// Set, change or take away the passcode. Fails like [`LockForm::submit`].
    pub fn send_form(
        &mut self,
        form: &mut LockForm,
        options: &AppLockConfig,
        cx: &mut Context<Self>,
    ) -> Result<&'static str, Option<u8>> {
        let sent = form.submit(&mut self.model, options, unix_now());
        self.follow_config(cx);
        sent
    }

    /// Change when the lock closes and what it hides.
    pub fn change_options(&mut self, change: impl FnOnce(&mut AppLockConfig), cx: &mut Context<Self>) {
        change(&mut self.model.config);
        let _ = lock::persist(&self.model.config);
        self.follow_config(cx);
    }

    fn follow_config(&mut self, cx: &mut Context<Self>) {
        let config = &self.model.config;
        set_idle_lock_timeout_secs(if config.enabled { config.idle_timeout_secs } else { 0 });
        cx.notify();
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

    /// Follow the clocks. Returns whether the lock is due. Nobody touches the app during a call.
    pub fn tick(&mut self, in_call: bool, cx: &App) -> bool {
        let now = self.now(cx);
        let slept = self.slept(unix_now());
        self.model.tick(now, unix_now(), in_call) || slept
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

    fn toggle(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let click = Rc::new(cx.listener(|view, _: &gpui::ClickEvent, window, cx| view.toggle_shown(window, cx)));
        show_toggle("lock-show", self.shown, click, pal, window, cx)
    }

    fn pin(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let focused = self.field.focus_handle(cx).is_focused(window) || self.model.focus_requested;
        let view = cx.entity();
        let press = move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| view.focus_field(window, cx));
        };
        let boxes = pin_boxes("lock-pin", &self.model.input, (SIZE, focused, self.shown), &self.field, press, pal);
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
        div().child(boxes.justify_center()).child(strip)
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
            PasscodeMode::Pin4 => SIZE.row().justify_center().children((0..DIGITS).map(|_| {
                SIZE.empty_box()
                    .bg(pal.bg_input.opacity(0.75))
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

    /// The call that rings or goes on, with a button that ends it.
    fn call_strip(&self, pal: &Palette, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let rings = self.calls.read(cx).active()?.is_incoming_ringing;
        let (text, action) = calls::lock_strip(rings);
        let calls = self.calls.clone();
        let button = FormButton::danger("lock-call", action)
            .role(TextRole::Label)
            .radius(6.0)
            .on_click(move |_, _, cx| calls.update(cx, |calls, cx| calls.stop(cx)));
        let button = div().flex().flex_none().child(button);
        let text = div().min_w_0().role_text(TextRole::Label).text_color(pal.text_primary).child(written(text));
        let strip = div()
            .flex()
            .w_full()
            .mb(pt(12.0 + ROW))
            .px(pt(11.0))
            .py(pt(8.0))
            .rounded(pt(8.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_chat_canvas);
        let inside = (width - 32.0).clamp(240.0, 380.0) - 24.0;
        Some(if inside < 320.0 {
            strip.flex_col().gap(pt(6.0 + ROW)).child(text).child(button)
        } else {
            strip.items_center().gap(pt(8.0)).child(text.flex_1()).child(button)
        })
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
            .children(self.call_strip(&pal, width, cx))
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
