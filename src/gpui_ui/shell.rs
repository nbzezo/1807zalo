//! Root view of the main window: owns the settings and the event stream.

use gpui::{div, App, Context, IntoElement, ParentElement, Render, Styled, Subscription, Task, Window, WindowAppearance};

use super::bridge::{self, EventSource};
use super::components::notice::empty_state;
use super::theme::{self, palette};
use crate::app_core::events::GuiEvent;
use crate::app_core::settings::AppSettings;
use crate::ui_core::lucide;

pub(super) struct Shell {
    settings: AppSettings,
    _events: Task<()>,
    _appearance: Subscription,
}

impl Shell {
    pub(super) fn new(settings: AppSettings, events: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            apply_theme(&shell.settings, window.appearance(), cx);
        });
        apply_theme(&settings, window.appearance(), cx);
        Self { settings, _events: bridge::pump(events, Self::on_event, cx), _appearance: appearance }
    }

    /// Each screen takes over its events when it moves here from egui.
    fn on_event(&mut self, _: GuiEvent, cx: &mut Context<Self>) {
        cx.notify();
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
        div().flex().flex_col().size_full().justify_center().bg(palette(cx).bg_app).child(notice)
    }
}
