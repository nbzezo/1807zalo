//! Form that sets, changes or takes away the passcode of the app.

use std::rc::Rc;
use std::time::Duration;

use gpui::accesskit::Role;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, App, AppContext, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render, StatefulInteractiveElement,
    Styled, Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::FocusTrapElement;

use super::lock::LockView;
use super::settings_rows::{button, divider, label};
use crate::app_core::model::lock::{LockForm, LockTask};
use crate::app_lock::{AppLockConfig, PasscodeMode, IDLE_PRESETS_SECS};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::passcode::{pin_boxes, show_toggle, PinSize};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::toggle::Toggle;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, transparent, view_size, window_shadow, Palette};
use crate::login::unix_now;
use crate::ui_core::lucide;
use crate::ui_core::passcode::{
    current_field_hint, evaluate_confirm_field_status, evaluate_current_field_status, evaluate_new_field_status,
    idle_timeout_label, new_passcode_texts, quick_defaults_summary, resolve_settings_error_text,
    sanitize_passcode_draft, should_auto_advance_pin4, FieldStatus, ValidationTone, CURRENT_FIELD, DISABLE_NOTICE,
};
use crate::ui_core::type_scale::TextRole;

/// Between two rows, on top of the gap named at each place.
const ROW: f32 = 6.0;
/// How often the wait after wrong passcodes is counted down.
const COUNTDOWN: Duration = Duration::from_millis(500);

pub enum PasscodeFormEvent {
    Closed,
    /// The lock changed. Carries what the user is told.
    Done(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Current,
    New,
    Confirm,
}

impl Step {
    const ALL: [Self; 3] = [Self::Current, Self::New, Self::Confirm];
}

pub struct PasscodeForm {
    form: LockForm,
    lock: Entity<LockView>,
    fields: [Entity<InputState>; 3],
    /// Whether what was typed is readable.
    shown: bool,
    /// The field used last, which has the focus again after a press elsewhere in the form.
    step: Step,
    /// When the lock closes and what it hides, once it is on.
    options: AppLockConfig,
    options_open: bool,
    countdown: Option<Task<()>>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PasscodeFormEvent> for PasscodeForm {}

impl PasscodeForm {
    /// Takes the focus.
    pub fn new(task: LockTask, lock: Entity<LockView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let options = lock.read(cx).model().config.clone();
        let mode = if task == LockTask::Enable { PasscodeMode::Pin4 } else { options.mode };
        let fields = Step::ALL.map(|_| cx.new(|cx| InputState::new(window, cx).masked(true)));
        let mut subscriptions = vec![cx.observe(&lock, |_, _, cx| cx.notify())];
        for step in Step::ALL {
            subscriptions.push(cx.subscribe_in(&fields[step as usize], window, move |view, _, event, window, cx| {
                match event {
                    InputEvent::Change => view.typed(step, window, cx),
                    InputEvent::PressEnter { .. } => view.entered(step, window, cx),
                    InputEvent::Focus => {
                        view.step = step;
                        cx.notify();
                    }
                    InputEvent::Blur => cx.notify(),
                }
            }));
        }
        let mut view = Self {
            form: LockForm::new(task, mode),
            lock,
            fields,
            shown: false,
            step: if task == LockTask::Enable { Step::New } else { Step::Current },
            options,
            options_open: false,
            countdown: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.show_hints(window, cx);
        view.focus_step(view.step, window, cx);
        view
    }

    pub fn task(&self) -> LockTask {
        self.form.task
    }

    pub fn error(&self) -> Option<&str> {
        self.form.error.as_deref()
    }

    /// Kind of passcode that goes into the field of `step`.
    fn mode_of(&self, step: Step, cx: &App) -> PasscodeMode {
        match step {
            Step::Current => self.lock.read(cx).model().config.mode,
            _ => self.form.mode,
        }
    }

    fn text_of(&mut self, step: Step) -> &mut String {
        match step {
            Step::Current => &mut self.form.current,
            Step::New => &mut self.form.new,
            Step::Confirm => &mut self.form.confirm,
        }
    }

    fn typed(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.fields[step as usize].read(cx).value();
        let mode = self.mode_of(step, cx);
        let text = sanitize_passcode_draft(mode, &raw);
        if text != raw.as_ref() {
            self.fields[step as usize].update(cx, |field, cx| field.set_value(text.clone(), window, cx));
        }
        let stored = self.text_of(step);
        // Enter reaches the field as text too, without changing it.
        if *stored == text {
            return;
        }
        let before = stored.chars().count();
        *stored = text;
        self.form.error = None;
        if step == Step::New && should_auto_advance_pin4(mode, before, &self.form.new) {
            self.focus_step(Step::Confirm, window, cx);
        }
        cx.notify();
    }

    fn entered(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        match (step, self.form.task) {
            (Step::Current, LockTask::Change) => self.focus_step(Step::New, window, cx),
            (Step::New, _) => self.focus_step(Step::Confirm, window, cx),
            _ => self.submit(window, cx),
        }
    }

    /// Put the focus on the field of `step` once the frame that asked for it is over.
    fn focus_step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        let field = self.fields[step as usize].clone();
        window.defer(cx, move |window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
        cx.notify();
    }

    /// Text still being composed is not reported as typed.
    fn take_marked(&mut self, cx: &App) {
        for step in Step::ALL {
            let field = self.fields[step as usize].read(cx);
            if field.is_composing() {
                let text = sanitize_passcode_draft(self.mode_of(step, cx), &field.value());
                *self.text_of(step) = text;
            }
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_marked(cx);
        let (form, options) = (&mut self.form, &self.options);
        match self.lock.update(cx, |lock, cx| lock.send_form(form, options, cx)) {
            Ok(told) => cx.emit(PasscodeFormEvent::Done(told)),
            Err(step) => {
                let first = if self.form.task == LockTask::Enable { 1 } else { 0 };
                let step = step.and_then(|step| Step::ALL.get(usize::from(step) + first)).copied();
                self.show_typed(window, cx);
                self.focus_step(step.unwrap_or(self.step), window, cx);
            }
        }
    }

    fn pick_mode(&mut self, mode: PasscodeMode, window: &mut Window, cx: &mut Context<Self>) {
        self.take_marked(cx);
        self.form.set_mode(mode);
        self.show_typed(window, cx);
        self.show_hints(window, cx);
        self.focus_step(Step::New, window, cx);
    }

    /// Fields as the form has them, after something other than typing changed it.
    fn show_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for step in Step::ALL {
            let text = self.text_of(step).clone();
            self.fields[step as usize].update(cx, |field, cx| {
                if field.value() != text.as_str() {
                    field.set_value(text, window, cx);
                }
            });
        }
    }

    fn show_hints(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (_, new, _, confirm) = new_passcode_texts(self.form.mode);
        let hints = [current_field_hint(self.mode_of(Step::Current, cx)), new, confirm];
        for (field, hint) in self.fields.iter().zip(hints) {
            field.update(cx, |field, cx| field.set_placeholder(hint, window, cx));
        }
    }

    fn toggle_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = !self.shown;
        let masked = !self.shown;
        for field in &self.fields {
            field.update(cx, |field, cx| field.set_masked(masked, window, cx));
        }
        self.focus_step(self.step, window, cx);
    }

    fn change_options(&mut self, change: impl FnOnce(&mut AppLockConfig), cx: &mut Context<Self>) {
        change(&mut self.options);
        cx.notify();
    }

    fn field(&mut self, step: Step, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mode = self.mode_of(step, cx);
        let form = &self.form;
        let (new_name, _, confirm_name, _) = new_passcode_texts(form.mode);
        let (name, typed, status) = match step {
            Step::Current => (CURRENT_FIELD, &form.current, evaluate_current_field_status(mode, &form.current)),
            Step::New => (new_name, &form.new, evaluate_new_field_status(mode, &form.new)),
            Step::Confirm => {
                (confirm_name, &form.confirm, evaluate_confirm_field_status(mode, &form.new, &form.confirm))
            }
        };
        let field = &self.fields[step as usize];
        let click = Rc::new(cx.listener(|view, _: &ClickEvent, window, cx| view.toggle_shown(window, cx)));
        let toggle = show_toggle(("passcode-show", step as usize), self.shown, click, pal, window, cx);
        let entry = match mode {
            PasscodeMode::Pin4 => {
                let focused = field.focus_handle(cx).is_focused(window);
                let id = ["passcode-current", "passcode-new", "passcode-confirm"][step as usize];
                let view = cx.entity();
                let press = move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                    window.prevent_default();
                    view.update(cx, |view, cx| view.focus_step(step, window, cx));
                };
                let boxes = pin_boxes(id, typed, (PinSize::SMALL, focused, self.shown), field, press, pal);
                div().flex().items_center().justify_between().child(boxes).child(toggle)
            }
            PasscodeMode::Custom => div().child(TextField::new(field, name).height(39.0).suffix(toggle)),
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .min_h(pt(20.0))
            .child(label(name).strong())
            .child(status_pill(status, pal));
        div().child(header).child(entry.pt(pt(4.0 + ROW)))
    }

    /// Picks the kind of the new passcode.
    fn modes(&self, title: &'static str, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let kinds = [(PasscodeMode::Pin4, "PIN 4 số"), (PasscodeMode::Custom, "Mật khẩu tuỳ chỉnh")];
        let kinds = kinds.map(|(mode, name)| {
            let chosen = self.form.mode == mode;
            let pick = cx.listener(move |view, _: &ClickEvent, window, cx| {
                if view.form.mode != mode {
                    view.pick_mode(mode, window, cx);
                }
            });
            Press::new(name, name)
                .toggle(Role::RadioButton, chosen)
                .radius(7.0)
                .on_click(Some(Rc::new(pick)))
                .render(window, cx)
                .justify_center()
                .flex_1()
                .h(pt(30.0))
                .role_text(TextRole::Label)
                .map(|el| {
                    if chosen {
                        el.strong().bg(pal.primary).text_color(pal.primary_fg)
                    } else {
                        el.text_color(pal.text_secondary)
                            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
                    }
                })
                .child(name)
        });
        let track = div()
            .flex()
            .gap(pt(4.0))
            .p(pt(2.0))
            .rounded(pt(10.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_input)
            .children(kinds);
        div().child(label(title).strong()).child(div().pt(pt(4.0 + ROW)).child(track))
    }

    /// Why the form was refused. Counts the wait after wrong passcodes down.
    fn refusal(&mut self, pal: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let config = &self.lock.read(cx).model().config;
        let (text, waiting) = resolve_settings_error_text(config, &mut self.form.error, unix_now())?;
        if waiting && self.countdown.is_none() {
            self.countdown = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(COUNTDOWN).await;
                let _ = view.update(cx, |view, cx| {
                    view.countdown = None;
                    cx.notify();
                });
            }));
        }
        Some(label(text).text_color(pal.danger_text))
    }

    /// Main button. It answers a click before the form is ready, by saying what is missing.
    fn submit_button(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let missing = self.form.missing(&self.lock.read(cx).model().config);
        let (name, danger) = match self.form.task {
            LockTask::Enable => ("Lưu & Bật", false),
            LockTask::Change => ("Xác nhận đổi mã", false),
            LockTask::Disable => ("Xác nhận tắt", true),
        };
        let (fill, ink, border): (Hsla, Hsla, Hsla) = match (missing, danger) {
            (None, true) => (pal.danger, pal.primary_fg, transparent()),
            (None, false) => (pal.primary, pal.primary_fg, transparent()),
            (Some(_), true) => (pal.danger.opacity(0.24), pal.text_secondary, pal.border),
            (Some(_), false) => (pal.bg_hover, pal.text_secondary, pal.border),
        };
        Press::new("passcode-submit", name)
            .tooltip(missing.map(Into::into))
            .radius(6.0)
            .on_click(Some(Rc::new(cx.listener(|view, _: &ClickEvent, window, cx| view.submit(window, cx)))))
            .render(window, cx)
            .justify_center()
            .h(pt(27.0))
            .px(pt(7.0))
            .border(pt(1.0))
            .border_color(border)
            .bg(fill)
            .text_color(ink)
            .child(label(name).strong())
    }

    fn inline(&mut self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let change = self.form.task == LockTask::Change;
        let mut rows = div().flex().flex_col().child(divider(cx).mt(pt(10.0 + ROW)).mb(pt(10.0 + ROW)));
        if !change {
            rows = rows.child(label(DISABLE_NOTICE).text_color(pal.text_secondary).pb(pt(8.0 + ROW)));
        }
        rows = rows.child(self.field(Step::Current, pal, window, cx));
        if change {
            rows = rows
                .child(div().pt(pt(10.0 + ROW)).child(self.modes("Loại mã khoá mới", pal, window, cx)))
                .child(div().pt(pt(10.0 + ROW)).child(self.field(Step::New, pal, window, cx)))
                .child(div().pt(pt(9.0 + ROW)).child(self.field(Step::Confirm, pal, window, cx)));
        }
        let give_up = button("passcode-cancel", "Huỷ");
        let give_up = give_up.on_click(cx.listener(|_, _, _, cx| cx.emit(PasscodeFormEvent::Closed)));
        let submit = self.submit_button(pal, window, cx).into_any_element();
        rows.children(self.refusal(pal, cx).map(|text| text.pt(pt(6.0 + ROW))))
            .child(div().flex().items_center().gap(pt(8.0)).pt(pt(10.0 + ROW)).child(submit).child(give_up))
            .into_any_element()
    }

    /// When the lock closes by itself, one line until it is opened.
    fn quick_options(&self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        const TITLE: &str = "Tuỳ chọn tự khoá nhanh";
        let options = &self.options;
        let chevron = if self.options_open { lucide::CHEVRON_DOWN } else { lucide::CHEVRON_RIGHT };
        let toggle = cx.listener(|view, _: &ClickEvent, _, cx| {
            view.options_open = !view.options_open;
            cx.notify();
        });
        let header = Press::new("passcode-options", TITLE)
            .expanded(self.options_open)
            .radius(6.0)
            .on_click(Some(Rc::new(toggle)))
            .render(window, cx)
            .justify_between()
            .w_full()
            .h(pt(22.0))
            .px(pt(2.0))
            .hover(|style| style.bg(pal.bg_hover.opacity(0.55)))
            .child(label(TITLE).strong())
            .child(icon(chevron, 13.0).text_color(pal.text_secondary));
        let card = div()
            .px(pt(9.0))
            .py(pt(7.0))
            .rounded(pt(8.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_chat_canvas)
            .child(header);
        let (sleep, idle, hide) =
            (options.lock_on_sleep, options.idle_timeout_secs, options.hide_notifications_when_locked);
        if !self.options_open {
            let summary = quick_defaults_summary(sleep, idle, hide);
            let summary = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(summary);
            return card.child(summary.pt(pt(2.0 + ROW)));
        }
        let view = cx.entity();
        let switch = |name: &'static str, on: bool, change: fn(&mut AppLockConfig, bool)| {
            let view = view.clone();
            let flip = move |on: bool, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| view.change_options(|options| change(options, on), cx));
            };
            div().flex().items_center().justify_between().child(label(name)).child(Toggle::switch(name, name, on, flip))
        };
        let times = IDLE_PRESETS_SECS.map(|secs| {
            let (name, chosen) = (idle_timeout_label(secs), idle == secs);
            let pick = cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.change_options(|options| options.idle_timeout_secs = secs, cx);
            });
            Press::new(name, name)
                .toggle(Role::RadioButton, chosen)
                .radius(6.0)
                .on_click(Some(Rc::new(pick)))
                .render(window, cx)
                .h(pt(27.0))
                .px(pt(7.0))
                .border(pt(1.0))
                .border_color(if chosen { pal.primary } else { pal.border })
                .bg(if chosen { pal.primary } else { pal.bg_input })
                .text_color(if chosen { pal.primary_fg } else { pal.text_secondary })
                .child(label(name).strong())
        });
        card.flex()
            .flex_col()
            .child(switch("Tự khoá khi máy ngủ", sleep, |all, on| all.lock_on_sleep = on).pt(pt(8.0 + ROW)))
            .child(label("Tự khoá khi không thao tác").pt(pt(8.0 + ROW)))
            .child(div().flex().flex_wrap().gap(pt(6.0)).pt(pt(4.0 + ROW)).children(times))
            .child(
                switch("Ẩn nội dung thông báo khi khoá", hide, |all, on| {
                    all.hide_notifications_when_locked = on
                })
                .pt(pt(8.0 + ROW)),
            )
    }

    fn dialog(&mut self, pal: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        const TITLE: &str = "Thiết lập khoá bảo mật";
        let (width, height) = view_size(window);
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(30.0))
            .rounded(pt(15.0))
            .bg(pal.primary.opacity(0.14))
            .text_color(pal.primary)
            .child(icon(lucide::SHIELD_CHECK, 15.5));
        let texts = div().flex_1().min_w_0().child(div().role_text(TextRole::Title).strong().child(TITLE)).child(
            label("Bảo vệ ứng dụng bằng PIN 4 số hoặc mật khẩu riêng.").pt(pt(ROW)).text_color(pal.text_secondary),
        );
        let close = Press::new("passcode-close", "Đóng (Esc)")
            .tooltip(Some("Đóng (Esc)".into()))
            .radius(6.0)
            .on_click(Some(Rc::new(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(PasscodeFormEvent::Closed)))))
            .render(window, cx)
            .justify_center()
            .size(pt(26.0))
            .text_color(pal.text_secondary)
            .hover(|style| style.bg(pal.bg_hover).text_color(pal.text_primary))
            .child(icon(lucide::X, 14.0));
        let give_up = Press::new("passcode-cancel", "Huỷ")
            .on_click(Some(Rc::new(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(PasscodeFormEvent::Closed)))))
            .render(window, cx)
            .h(pt(27.0))
            .px(pt(8.0))
            .border(pt(1.0))
            .border_color(pal.border)
            .bg(pal.bg_elevated)
            .hover(|style| style.bg(pal.bg_hover).border_color(pal.primary))
            .child(div().role_text(TextRole::Body).child("Huỷ"));
        let submit = self.submit_button(pal, window, cx).into_any_element();
        let card = div()
            .id("passcode-card")
            .w(pt((width - 32.0).clamp(260.0, 392.0)))
            .max_h(pt((height - 48.0).max(240.0) + 36.0))
            .overflow_y_scroll()
            .px(pt(18.8))
            .py(pt(16.8))
            .rounded(pt(14.0))
            .border(pt(1.2))
            .border_color(pal.border)
            .bg(pal.bg_elevated)
            .shadow(window_shadow(pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().items_start().gap(pt(12.0)).child(badge).child(texts).child(close))
            .child(div().pt(pt(12.0 + ROW)).child(self.modes("Loại mã khoá", pal, window, cx)))
            .child(div().pt(pt(12.0 + ROW)).child(self.field(Step::New, pal, window, cx)))
            .child(div().pt(pt(9.0 + ROW)).child(self.field(Step::Confirm, pal, window, cx)))
            .child(div().pt(pt(12.0 + ROW)).child(self.quick_options(pal, window, cx)))
            .children(self.refusal(pal, cx).map(|text| text.pt(pt(8.0 + ROW))))
            .child(div().flex().justify_end().gap(pt(8.0)).pt(pt(14.0 + ROW)).child(give_up).child(submit));
        div()
            .id("passcode-setup")
            .role(Role::Dialog)
            .aria_label(TITLE)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(pal.scrim)
            .occlude()
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(PasscodeFormEvent::Closed)))
            .child(card)
            .focus_trap("passcode-focus", &self.focus)
            .into_any_element()
    }
}

impl Render for PasscodeForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        match self.form.task {
            LockTask::Enable => self.dialog(&pal, window, cx),
            LockTask::Change | LockTask::Disable => self.inline(&pal, window, cx),
        }
    }
}

/// How far what was typed is from a passcode that can be used.
fn status_pill(status: FieldStatus, pal: &Palette) -> Div {
    let accent = if pal.is_dark { pal.primary_hover } else { pal.primary };
    let (ink, fill) = match status.tone {
        ValidationTone::Muted => return label(status.text).text_color(pal.text_muted),
        ValidationTone::Ok => (pal.accent_online, pal.accent_online.opacity(0.14)),
        ValidationTone::Pending => (accent, pal.primary.opacity(0.12)),
        ValidationTone::Warn => (pal.danger_text, pal.danger.opacity(0.14)),
    };
    label(status.text).strong().px(pt(7.0)).py(pt(2.0)).rounded(pt(6.0)).bg(fill).text_color(ink)
}
