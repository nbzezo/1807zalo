//! Root view of the main window: owns the settings and the event stream.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, App, Context, IntoElement, ParentElement, Render, Styled, Subscription, Task, Window, WindowAppearance,
};

use super::bridge::{self, EventSource};
use super::components::notice::empty_state;
use super::components::toast::ToastCard;
use super::main_window;
use super::theme::{self, palette, pt};
use super::title_bar::TitleBar;
use crate::app_core::events::GuiEvent;
use crate::app_core::settings::AppSettings;
use crate::ui_core::lucide;
use crate::ui_core::toast::ToastKind;

pub(super) struct Shell {
    settings: AppSettings,
    /// Shown until dismissed.
    error: Option<&'static str>,
    _events: Task<()>,
    _appearance: Subscription,
}

impl Shell {
    pub(super) fn new(settings: AppSettings, events: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            apply_theme(&shell.settings, window.appearance(), cx);
        });
        apply_theme(&settings, window.appearance(), cx);
        main_window::attach(cx.weak_entity(), window, cx);
        Self { settings, error: None, _events: bridge::pump(events, Self::on_event, cx), _appearance: appearance }
    }

    /// Each screen takes over its events when it moves here from egui.
    fn on_event(&mut self, _: GuiEvent, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// The setting that keeps the app in the tray when its window closes.
    pub(super) fn closes_to_tray(&self) -> bool {
        self.settings.close_to_tray
    }

    #[cfg(windows)]
    pub(super) fn show_error(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.error = Some(text);
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &Window, cx: &mut Context<Self>) {
        let dark = is_dark(&self.settings, window.appearance());
        self.settings.theme_mode = if dark { "light" } else { "dark" }.to_owned();
        self.settings.save();
        apply_theme(&self.settings, window.appearance(), cx);
    }
}

fn apply_theme(settings: &AppSettings, system: WindowAppearance, cx: &mut App) {
    theme::apply(settings.palette(is_dark(settings, system)).convert(), cx);
}

/// Whether the stored theme choice means the dark palette.
pub(super) fn is_dark(settings: &AppSettings, system: WindowAppearance) -> bool {
    match settings.theme_mode.as_str() {
        "light" => false,
        "system" => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
        _ => true,
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notice = empty_state(
            lucide::INFO,
            "Màn hình này chưa có trên giao diện mới",
            "Mở lại 1807zalo không kèm --gpui để dùng giao diện hiện tại.",
            cx,
        );
        let close_to_tray = self.settings.close_to_tray;
        let bar = TitleBar {
            to_tray: main_window::hides_to_tray(close_to_tray, cx),
            on_theme: Rc::new(cx.listener(|shell, _, window, cx| shell.toggle_theme(window, cx))),
            on_close: Rc::new(move |_, window, cx| main_window::close(close_to_tray, window, cx)),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette(cx).bg_app)
            .child(bar)
            .child(div().flex().flex_col().flex_1().justify_center().child(notice))
            .when_some(self.error, |el, text| {
                let dismiss = cx.listener(|shell, _, _, cx| {
                    shell.error = None;
                    cx.notify();
                });
                let toast = ToastCard::new("shell-error", text, ToastKind::Error, None, dismiss);
                el.child(div().absolute().right(pt(16.0)).bottom(pt(16.0)).child(toast))
            })
    }
}
