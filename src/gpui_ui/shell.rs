//! Root view of the main window: owns the settings and the event stream.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, AnyElement, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Render, Styled, Subscription, Task, Window, WindowAppearance,
};

use super::bridge::{self, EventSource};
use super::components::floating_window::FloatingWindow;
use super::components::notice::empty_state;
use super::shortcuts::ToggleShortcutSheet;
use super::theme::{self, palette};
use super::title_bar::TitleBar;
use super::toasts::Toasts;
use super::{main_window, shortcut_sheet};
use crate::app_core::events::GuiEvent;
use crate::app_core::settings::AppSettings;
use crate::ui_core::lucide;
use crate::ui_core::navigation::CHEAT_SHEET_TITLE;
use crate::ui_core::overlay::{Overlay, OverlayStack};
#[cfg(windows)]
use crate::ui_core::toast::ToastKind;

/// Time a new toast takes to appear at normal animation speed, and the least it may take.
const TOAST_SLIDE: f32 = 0.18;
const TOAST_SLIDE_MIN: f32 = 0.05;

pub struct Shell {
    settings: AppSettings,
    /// What Esc closes, and the order it is drawn in.
    overlays: OverlayStack,
    toasts: Entity<Toasts>,
    /// Has the focus while no control does, so that shortcuts reach this view.
    focus: FocusHandle,
    _events: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl Shell {
    pub fn new(settings: AppSettings, events: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            apply_theme(&shell.settings, window.appearance(), cx);
        });
        apply_theme(&settings, window.appearance(), cx);
        let slide = settings.animations_enabled.then(|| {
            Duration::from_secs_f32((TOAST_SLIDE / settings.normalized_animation_speed()).max(TOAST_SLIDE_MIN))
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| shell.focus.focus(window, cx));
        Self {
            settings,
            overlays: OverlayStack::default(),
            toasts: cx.new(|cx| Toasts::new(slide, cx)),
            focus,
            _events: bridge::pump(events, Self::on_event, cx),
            _subscriptions: [appearance, focus_lost],
        }
    }

    /// The overlay Esc closes now.
    pub fn top_overlay(&self) -> Option<Overlay> {
        self.overlays.top()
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
        self.toasts.update(cx, |toasts, cx| toasts.push(text, ToastKind::Error, cx));
    }

    fn toggle_shortcut_sheet(&mut self, _: &ToggleShortcutSheet, _: &mut Window, cx: &mut Context<Self>) {
        if self.overlays.contains(Overlay::ShortcutSheet) {
            self.overlays.close(Overlay::ShortcutSheet);
        } else {
            self.overlays.open(Overlay::ShortcutSheet);
        }
        cx.notify();
    }

    /// Esc closes the overlay opened last. An open menu or dialog takes the key before this.
    fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let escape = event.keystroke.key == "escape" && !held.control && !held.platform;
        if let Some(top) = self.overlays.top().filter(|_| escape) {
            cx.stop_propagation();
            self.overlays.close(top);
            cx.notify();
        }
    }

    /// Each screen adds its overlays when it moves here from egui.
    fn overlay(overlay: Overlay, cx: &Context<Self>) -> Option<AnyElement> {
        let close = cx.listener(move |shell, _, _, cx| {
            shell.overlays.close(overlay);
            cx.notify();
        });
        match overlay {
            Overlay::ShortcutSheet => {
                let sheet =
                    FloatingWindow::new("shortcut-sheet", CHEAT_SHEET_TITLE, shortcut_sheet::content(cx), close);
                Some(sheet.into_any_element())
            }
            _ => None,
        }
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
        let overlays = self.overlays.order().iter().filter_map(|overlay| Self::overlay(*overlay, cx));
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::toggle_shortcut_sheet))
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette(cx).bg_app)
            .child(bar)
            .child(div().flex().flex_col().flex_1().justify_center().child(notice))
            .children(overlays)
            .child(self.toasts.clone())
    }
}
