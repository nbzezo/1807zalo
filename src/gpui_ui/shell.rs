//! Root view of the main window: owns the settings, the event stream and what is on screen.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, AnyElement, App, AppContext, Context, DispatchPhase, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseDownEvent, MouseEvent, MouseMoveEvent, ParentElement, Render, ScrollEvent, Styled,
    Subscription, Task, Window, WindowAppearance,
};

use super::bridge::{self, EventSource};
use super::components::floating_window::FloatingWindow;
use super::components::notice::empty_state;
use super::components::press::ClickHandler;
use super::shortcuts::{Lock, ToggleShortcutSheet};
use super::theme::{self, palette};
use super::title_bar::TitleBar;
use super::toasts::Toasts;
use super::views::lock::{LockEvent, LockView};
use super::views::login::{LoginEvent, LoginView};
use super::{main_window, shortcut_sheet};
use crate::account_bind;
use crate::account_manager::{account_epoch, has_any_saved_credentials};
use crate::app_core::events::{accept_login_attempt_event, GuiEvent};
use crate::app_core::model::lock::LockModel;
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::login::unix_now;
use crate::login_attempt::ATTEMPTS;
use crate::ui_core::lucide;
use crate::ui_core::navigation::CHEAT_SHEET_TITLE;
use crate::ui_core::overlay::{Overlay, OverlayStack};
use crate::ui_core::title_bar::LOCK_NEEDS_LOGIN;
use crate::ui_core::toast::ToastKind;

/// Time a new toast takes to appear at normal animation speed, and the least it may take.
const TOAST_SLIDE: f32 = 0.18;
const TOAST_SLIDE_MIN: f32 = 0.05;

/// How often the lock looks at the clocks.
const LOCK_CLOCK: Duration = Duration::from_secs(5);

/// What the app knows when its window opens.
pub struct Start {
    pub settings: AppSettings,
    /// Id of the account the last session left signed in.
    pub account: Option<String>,
    pub lock: LockModel,
    /// Whether this device keeps an account the lock could protect.
    pub has_accounts: bool,
}

pub struct Shell {
    settings: AppSettings,
    /// Id of the signed-in account.
    account: Option<String>,
    /// Shown while nobody is signed in.
    login: Option<Entity<LoginView>>,
    lock: Entity<LockView>,
    /// Whether this device keeps an account the lock could protect.
    has_accounts: bool,
    /// A saved account is being opened.
    switching: bool,
    /// Notices that came while the app was locked.
    held: Vec<(String, ToastKind)>,
    /// What Esc closes, and the order it is drawn in.
    overlays: OverlayStack,
    toasts: Entity<Toasts>,
    /// Has the focus while no control does, so that shortcuts reach this view.
    focus: FocusHandle,
    _tasks: [Task<()>; 2],
    _subscriptions: [Subscription; 4],
}

impl Shell {
    pub fn new(start: Start, source: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Start { settings, account, lock, has_accounts } = start;
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            apply_theme(&shell.settings, window.appearance(), cx);
        });
        apply_theme(&settings, window.appearance(), cx);
        let slide =
            animation_speed(&settings).map(|speed| Duration::from_secs_f32((TOAST_SLIDE / speed).max(TOAST_SLIDE_MIN)));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| shell.focus.focus(window, cx));
        let lock = cx.new(|cx| LockView::new(lock, window, cx));
        let unlocked = cx.subscribe_in(&lock, window, |shell, _, event, window, cx| match event {
            LockEvent::Opened => shell.unlocked(window, cx),
            LockEvent::Due => shell.close_lock(window, cx),
        });
        let lock_changed = cx.observe(&lock, |_, _, cx| cx.notify());
        let clock = cx.spawn_in(window, async move |shell, cx| loop {
            cx.background_executor().timer(LOCK_CLOCK).await;
            if shell.update_in(cx, Self::follow_clock).is_err() {
                break;
            }
        });
        let mut shell = Self {
            settings,
            account,
            login: None,
            lock,
            has_accounts,
            switching: false,
            held: Vec::new(),
            overlays: OverlayStack::default(),
            toasts: cx.new(|cx| Toasts::new(slide, cx)),
            focus,
            _tasks: [bridge::pump(source, Self::on_event, window, cx), clock],
            _subscriptions: [appearance, focus_lost, unlocked, lock_changed],
        };
        if shell.account.is_none() {
            shell.show_login(window, cx);
        }
        shell
    }

    pub fn login(&self) -> Option<&Entity<LoginView>> {
        self.login.as_ref()
    }

    pub fn lock(&self) -> &Entity<LockView> {
        &self.lock
    }

    pub fn toasts(&self) -> &Entity<Toasts> {
        &self.toasts
    }

    pub fn account(&self) -> Option<&str> {
        self.account.as_deref()
    }

    fn is_locked(&self, cx: &App) -> bool {
        self.lock.read(cx).model().locked
    }

    fn show_login(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<LoginView> {
        let speed = animation_speed(&self.settings);
        let login = cx.new(|cx| LoginView::new(speed, window, cx));
        cx.subscribe_in(&login, window, |shell, _, event, _, cx| match event {
            LoginEvent::Toast(text, kind) => shell.toast(text.clone(), *kind, cx),
            LoginEvent::OpenAccount(uin) => shell.open_account(uin.clone(), cx),
            LoginEvent::AccountDeleted => shell.has_accounts = has_any_saved_credentials(),
        })
        .detach();
        self.login = Some(login.clone());
        login
    }

    fn toast(&mut self, text: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        if self.is_locked(cx) {
            self.held.push((text.into(), kind));
        } else {
            self.toasts.update(cx, |toasts, cx| toasts.push(text, kind, cx));
        }
    }

    fn show_held_toasts(&mut self, cx: &mut Context<Self>) {
        for (text, kind) in std::mem::take(&mut self.held) {
            self.toast(text, kind, cx);
        }
    }

    fn open_account(&mut self, uin: String, cx: &mut Context<Self>) {
        if self.switching {
            return;
        }
        let seq = account_bind::raise_switch();
        let command = WorkerCmd::SwitchAccount { target_uin: uin, seq };
        self.switching = WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok());
        if !self.switching {
            account_bind::finish_switch(seq);
            self.toast("Không gửi được yêu cầu chuyển tài khoản. Vui lòng thử lại.", ToastKind::Error, cx);
        }
    }

    fn signed_in(&mut self, uin: String, window: &mut Window, cx: &mut Context<Self>) {
        self.switching = false;
        self.has_accounts = true;
        self.login = None;
        self.settings.switch_account_preferences(self.account.as_deref(), &uin, unix_now());
        self.settings.save();
        self.account = Some(uin);
        if !self.is_locked(cx) {
            self.lock.update(cx, |lock, cx| lock.note_activity(cx));
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Show the login screen again and ask for a new code.
    fn signed_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switching = false;
        if let Some(uin) = self.account.take() {
            self.settings.switch_account_preferences(Some(&uin), "", unix_now());
            self.settings.save();
        }
        let login = self.show_login(window, cx);
        login.update(cx, |login, cx| login.restart(window, cx));
        cx.notify();
    }

    /// The overlay Esc closes now.
    pub fn top_overlay(&self) -> Option<Overlay> {
        self.overlays.top()
    }

    /// Each screen takes over its events when it moves here from egui.
    pub fn on_event(&mut self, event: GuiEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(event) = accept_login_attempt_event(&ATTEMPTS, event) else {
            return;
        };
        match event {
            GuiEvent::LoginSuccess { .. } if self.switching => {}
            GuiEvent::LoginSuccess { uin, .. } => self.signed_in(uin, window, cx),
            GuiEvent::AccountSwitched { uin, epoch, seq, .. } => {
                account_bind::finish_switch(seq);
                if epoch == account_epoch() {
                    self.signed_in(uin, window, cx);
                } else {
                    self.switching = false;
                }
            }
            GuiEvent::AccountSwitchFailed { message, current } => {
                self.toast(message, ToastKind::Info, cx);
                if current.uin.is_empty() {
                    self.switching = false;
                    self.on_login(cx, |login, cx| {
                        login.switch_failed(window, cx);
                        login.restart(window, cx);
                    });
                } else {
                    // A login finished while the account was being opened.
                    self.signed_in(current.uin, window, cx);
                }
            }
            GuiEvent::ForgotLockSignedOut => {
                self.has_accounts = false;
                self.lock.update(cx, |lock, cx| lock.forget(window, cx));
                self.signed_out(window, cx);
                self.show_held_toasts(cx);
            }
            GuiEvent::QrReady { qr_login, qr_image } => {
                self.on_login(cx, |login, cx| login.qr_ready(qr_login.qr_timeout, qr_image, window, cx));
            }
            GuiEvent::QrScanned { name } => self.on_login(cx, |login, cx| login.qr_scanned(name, cx)),
            GuiEvent::QrFailed(error) => self.on_login(cx, |login, cx| login.qr_failed(error, cx)),
            GuiEvent::LoginFailed(failure) => self.on_login(cx, |login, cx| login.failed(failure, cx)),
            GuiEvent::ProxyUpdated(Err(e)) => {
                self.toast(format!("⚠️ Lỗi cấu hình Proxy: {e}"), ToastKind::Warning, cx);
            }
            #[cfg(windows)]
            GuiEvent::SettingsSaveFailed => self.show_error("Không thể lưu cài đặt.", cx),
            _ => {}
        }
    }

    fn on_login(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut LoginView, &mut Context<LoginView>)) {
        if let Some(login) = &self.login {
            login.update(cx, change);
        }
    }

    /// Lock after sleep, or when nobody used the app for the time set.
    fn follow_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.update(cx, |lock, cx| lock.tick(cx)) {
            self.close_lock(window, cx);
        }
    }

    /// Lock when closing the window only hides it. Returns the setting for that.
    pub(super) fn lock_before_hiding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let close_to_tray = self.closes_to_tray();
        if !main_window::is_quitting(cx) && main_window::hides_to_tray(close_to_tray, cx) {
            self.close_lock(window, cx);
        }
        close_to_tray
    }

    fn on_lock(&mut self, _: &Lock, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lock(window, cx);
    }

    fn close_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lock = self.lock.read(cx).model();
        if lock.locked || !lock.config.enabled {
            return;
        }
        self.has_accounts = has_any_saved_credentials();
        if !self.lock.read(cx).model().may_close(self.has_accounts) {
            return;
        }
        while let Some(overlay) = self.overlays.top() {
            self.overlays.close(overlay);
        }
        self.toasts.update(cx, |toasts, cx| toasts.clear(cx));
        self.lock.update(cx, |lock, cx| lock.close(window, cx));
        cx.notify();
    }

    /// The passcode field had the focus.
    fn unlocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.show_held_toasts(cx);
        cx.notify();
    }

    fn lock_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.read(cx).model().config.enabled {
            self.close_lock(window, cx);
        } else if self.account.is_some() {
            self.toast("Màn hình này chưa có trên giao diện mới", ToastKind::Info, cx);
        } else {
            self.toast(LOCK_NEEDS_LOGIN, ToastKind::Info, cx);
        }
    }

    /// The setting that keeps the app in the tray when its window closes.
    pub(super) fn closes_to_tray(&self) -> bool {
        self.settings.close_to_tray
    }

    #[cfg(windows)]
    pub(super) fn show_error(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.toast(text, ToastKind::Error, cx);
    }

    fn toggle_shortcut_sheet(&mut self, _: &ToggleShortcutSheet, _: &mut Window, cx: &mut Context<Self>) {
        if self.account.is_none() || self.is_locked(cx) {
            return;
        }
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

/// `None` when animations are off.
fn animation_speed(settings: &AppSettings) -> Option<f32> {
    settings.animations_enabled.then(|| settings.normalized_animation_speed())
}

/// Tell the lock that somebody uses the mouse, wherever in the window.
fn watch_pointer(lock: Entity<LockView>) -> impl IntoElement {
    let listen = move |_, (), window: &mut Window, _: &mut App| {
        fn watch<E: MouseEvent>(lock: Entity<LockView>, window: &mut Window) {
            window.on_mouse_event(move |_: &E, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    lock.update(cx, |lock, cx| lock.note_activity(cx));
                }
            });
        }
        watch::<MouseMoveEvent>(lock.clone(), window);
        watch::<MouseDownEvent>(lock.clone(), window);
        watch::<ScrollEvent>(lock.clone(), window);
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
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
        let locked = self.is_locked(cx);
        let screen = match &self.login {
            _ if locked => self.lock.clone().into_any_element(),
            Some(login) => login.clone().into_any_element(),
            None => {
                let notice = empty_state(
                    lucide::INFO,
                    "Màn hình này chưa có trên giao diện mới",
                    "Mở lại 1807zalo không kèm --gpui để dùng giao diện hiện tại.",
                    cx,
                );
                div().flex().flex_col().size_full().justify_center().child(notice).into_any_element()
            }
        };
        let lock_button = (!locked && (self.account.is_some() || self.has_accounts)).then(|| {
            let click: ClickHandler = Rc::new(cx.listener(|shell, _, window, cx| shell.lock_clicked(window, cx)));
            (self.lock.read(cx).model().config.enabled, click)
        });
        let close_to_tray = self.settings.close_to_tray;
        let bar = TitleBar {
            to_tray: main_window::hides_to_tray(close_to_tray, cx),
            on_theme: Rc::new(cx.listener(|shell, _, window, cx| shell.toggle_theme(window, cx))),
            lock: lock_button,
            on_close: Rc::new(cx.listener(|shell, _, window, cx| {
                let close_to_tray = shell.lock_before_hiding(window, cx);
                main_window::close(close_to_tray, window, cx);
            })),
        };
        let overlays = self.overlays.order().iter().filter_map(|overlay| Self::overlay(*overlay, cx));
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::toggle_shortcut_sheet))
            .on_action(cx.listener(Self::on_lock))
            .capture_key_down(cx.listener(|shell, _, _, cx| shell.lock.update(cx, |lock, cx| lock.note_activity(cx))))
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette(cx).bg_app)
            .child(bar)
            .child(div().flex_1().min_h_0().child(screen))
            .children(overlays)
            .when(!locked, |el| el.child(self.toasts.clone()))
            .child(watch_pointer(self.lock.clone()))
    }
}
