//! Card of the settings about the passcode of the app.

use gpui::prelude::FluentBuilder;
use gpui::{div, AppContext, ClickEvent, Context, Div, Hsla, ParentElement, Styled, Window};

use super::passcode_form::{PasscodeForm, PasscodeFormEvent};
use super::settings::{SettingsEvent, SettingsWindow};
use super::settings_rows::{act, body, card, divider, label, line, main_button, LINE};
use crate::app_core::model::lock::LockTask;
use crate::app_lock::{AppLockConfig, PasscodeMode, IDLE_PRESETS_SECS};
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::select::Select;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, soft_stroke, soft_tint};
use crate::ui_core::lucide;
use crate::ui_core::passcode::idle_timeout_label;

const IDLE: &str = "Tự khoá khi không thao tác";

impl SettingsWindow {
    /// Open the form that changes or takes away the passcode, below the buttons.
    fn open_lock_form(&mut self, task: LockTask, window: &mut Window, cx: &mut Context<Self>) {
        let lock = self.lock.clone();
        let form = cx.new(|cx| PasscodeForm::new(task, lock, window, cx));
        cx.subscribe_in(&form, window, |view, _, event, window, cx| {
            view.lock_form = None;
            view.focus_handle().focus(window, cx);
            if let PasscodeFormEvent::Done(told) = event {
                view.told(*told, cx);
            }
            cx.notify();
        })
        .detach();
        self.lock_form = Some(form);
        cx.notify();
    }

    pub(super) fn app_lock(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let config = &self.lock.read(cx).model().config;
        if !config.enabled {
            let about = "Bảo vệ ứng dụng bằng mã PIN 4 số hoặc mật khẩu khi khởi động, máy ngủ hoặc không thao tác.";
            let set_up = main_button("lock-set-up", "Bật khoá bảo mật")
                .width(136.0)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::SetUpLock)));
            return card(cx).child(line(label(about).text_color(pal.text_secondary), set_up));
        }
        let state = match config.mode {
            PasscodeMode::Pin4 => "Đang bật · PIN 4 số",
            PasscodeMode::Custom => "Đang bật · Mật khẩu tuỳ chỉnh",
        };
        let (sleep, idle, hide) =
            (config.lock_on_sleep, config.idle_timeout_secs, config.hide_notifications_when_locked);
        let state = div()
            .flex()
            .items_center()
            .gap(pt(8.0))
            .text_color(pal.accent_online)
            .child(div().flex().justify_center().w(pt(16.0)).child(icon(lucide::SHIELD_CHECK, 14.0)))
            .child(label(state).strong());
        let shortcut = if cfg!(target_os = "macos") { "Cmd+L" } else { "Ctrl+L" };
        let now = main_button("lock-now", format!("Khoá ngay ({shortcut})"))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::LockNow)));
        let open = self.lock_form.as_ref().map(|form| form.read(cx).task());
        let changes = [(LockTask::Change, "Đổi mã khoá"), (LockTask::Disable, "Tắt khoá bảo mật")];
        let changes = changes.map(|(task, name)| {
            let plain = if pal.is_dark { pal.bg_hover } else { pal.bg_input_track };
            let (fill, border, ink): (Hsla, Hsla, Hsla) = match (open == Some(task), task) {
                (false, _) => (plain, pal.border, pal.text_primary),
                (true, LockTask::Disable) => {
                    (soft_tint(&pal, pal.danger), soft_stroke(&pal, pal.danger), pal.danger_text)
                }
                (true, _) => (pal.bg_selected, pal.primary, pal.primary_hover),
            };
            let click = cx.listener(move |view, _: &ClickEvent, window, cx| view.open_lock_form(task, window, cx));
            Press::new(name, name)
                .expanded(open == Some(task))
                .radius(8.0)
                .on_click(Some(std::rc::Rc::new(click)))
                .render(window, cx)
                .h(pt(LINE))
                .px(pt(9.0))
                .bg(fill)
                .border(pt(1.0))
                .border_color(border)
                .text_color(ink)
                .child(label(name))
        });
        let options = |change: fn(&mut AppLockConfig, bool)| {
            move |view: &mut Self, on: bool, _: &mut Window, cx: &mut Context<Self>| {
                view.lock.update(cx, |lock, cx| lock.change_options(|config| change(config, on), cx));
            }
        };
        let on_sleep = options(|config, on| config.lock_on_sleep = on);
        let on_hide = options(|config, on| config.hide_notifications_when_locked = on);
        let chosen = IDLE_PRESETS_SECS.iter().position(|secs| *secs == idle).unwrap_or(usize::MAX);
        let pick = act(cx, |view: &mut Self, option: usize, _, cx| {
            let Some(secs) = IDLE_PRESETS_SECS.get(option).copied() else { return };
            view.lock.update(cx, |lock, cx| lock.change_options(|config| config.idle_timeout_secs = secs, cx));
        });
        let names = IDLE_PRESETS_SECS.map(idle_timeout_label).to_vec();
        let times = Select::new(IDLE, IDLE, names, chosen, 136.0, pick).filled();
        let rows = div()
            .flex()
            .flex_col()
            .gap(pt(8.0))
            .child(self.toggle_row("Tự khoá khi máy ở chế độ ngủ", None, sleep, on_sleep, cx))
            .child(line(body(IDLE), times).relative().child(self.anchor(IDLE)))
            .child(self.toggle_row("Ẩn nội dung thông báo khi đang khoá", None, hide, on_hide, cx));
        card(cx)
            .child(state)
            .child(div().flex().flex_wrap().gap(pt(8.0)).pt(pt(12.0)).child(now).children(changes))
            .when_some(self.lock_form.clone(), |el, form| el.child(form))
            .child(divider(cx))
            .child(rows)
    }
}
