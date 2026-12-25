//! Life of the main window on the desktop: closing, hiding to the tray, coming back, quitting.

use std::sync::Arc;

use gpui::{actions, AnyWindowHandle, App, AsyncApp, Global, KeyBinding, WeakEntity, Window};
use raw_window_handle::RawWindowHandle;
use tokio::sync::Notify;

use super::shell::Shell;
#[cfg(target_os = "linux")]
use crate::app_core::tray;
#[cfg(windows)]
use crate::app_core::windows_tray::{windows_close_action, Action, Tray, WindowsCloseAction};
use crate::app_core::UiWaker;
use crate::single_instance::{self, InstanceGuard};

actions!(main_window, [Quit]);

/// Raised by the tray and by a second launch, from their own threads.
pub(super) type Wake = Arc<Notify>;

struct Desktop {
    wake: Wake,
    quitting: bool,
    /// The close button asked for the tray; [`serve`] does it once GPUI is out of the way.
    #[cfg(windows)]
    park: bool,
    #[cfg(target_os = "linux")]
    tray: Option<tray::TrayHandle>,
}

impl Global for Desktop {}

fn waker(wake: &Wake) -> UiWaker {
    let wake = wake.clone();
    UiWaker::new(move || wake.notify_one())
}

fn show_request(wake: &Wake) -> impl Fn() + Send + Sync + 'static {
    let waker = waker(wake);
    move || {
        single_instance::request_show();
        waker.wake();
    }
}

/// Start taking requests of later launches to show the window.
pub(super) fn listen(instance: Option<&mut InstanceGuard>) -> Wake {
    let wake = Wake::default();
    if let Some(instance) = instance {
        instance.spawn_show_listener(show_request(&wake));
    }
    wake
}

pub(super) fn init(wake: Wake, cx: &mut App) {
    #[cfg(target_os = "linux")]
    let tray = {
        let quit = waker(&wake);
        tray::spawn(show_request(&wake), move || quit.wake())
    };
    cx.set_global(Desktop {
        wake,
        quitting: false,
        #[cfg(windows)]
        park: false,
        #[cfg(target_os = "linux")]
        tray,
    });
    cx.on_action(|_: &Quit, cx| quit(cx));
    cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
}

/// Let the main window close, hide and come back as its settings say.
pub(super) fn attach(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut App) {
    let wake = cx.global::<Desktop>().wake.clone();
    let handle = Window::window_handle(window);
    let id = native_id(window);
    let closing = shell.clone();
    window.on_window_should_close(cx, move |window, cx| {
        let close_to_tray = closing.upgrade().is_some_and(|shell| shell.read(cx).closes_to_tray());
        close_requested(close_to_tray, window, cx)
    });
    cx.spawn(async move |cx| serve(wake, handle, id, shell, cx).await).detach();
}

/// End the app without asking the tray.
fn quit(cx: &mut App) {
    cx.global_mut::<Desktop>().quitting = true;
    cx.quit();
}

/// Maximize the window, or restore it when it already is. GPUI only does the first on Windows.
pub(super) fn toggle_maximized(window: &mut Window, cx: &mut App) {
    #[cfg(windows)]
    if let Some(id) = native_id(window).filter(|_| window.is_maximized()) {
        cx.spawn(async move |_| super::win32::restore(id)).detach();
        return;
    }
    let _ = cx;
    window.zoom_window();
}

/// Do what the close button of the window does.
pub(super) fn close(close_to_tray: bool, window: &mut Window, cx: &mut App) {
    if close_requested(close_to_tray, window, cx) {
        window.remove_window();
    }
}

pub(super) fn is_quitting(cx: &App) -> bool {
    cx.global::<Desktop>().quitting
}

/// Whether closing the window keeps the app running, given the setting for it.
pub(super) fn hides_to_tray(close_to_tray: bool, cx: &App) -> bool {
    #[cfg(target_os = "linux")]
    {
        close_to_tray && cx.global::<Desktop>().tray.is_some() && tray::can_hide_window()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = cx;
        close_to_tray
    }
}

/// Answer to the close button. Returns whether the window may close, which ends the app.
#[cfg(windows)]
fn close_requested(close_to_tray: bool, window: &mut Window, cx: &mut App) -> bool {
    let desktop = cx.global_mut::<Desktop>();
    match windows_close_action(desktop.quitting, close_to_tray, false) {
        WindowsCloseAction::Quit => {
            desktop.quitting = true;
            return true;
        }
        WindowsCloseAction::Minimize => window.minimize_window(),
        WindowsCloseAction::Park => {
            desktop.park = true;
            desktop.wake.notify_one();
        }
    }
    false
}

/// Answer to the close button. Returns whether the window may close, which ends the app.
#[cfg(not(windows))]
fn close_requested(close_to_tray: bool, window: &mut Window, cx: &mut App) -> bool {
    if !is_quitting(cx) && hides_to_tray(close_to_tray, cx) && set_visible(native_id(window), false) {
        return false;
    }
    cx.global_mut::<Desktop>().quitting = true;
    true
}

/// The window's id in the window system.
fn native_id(window: &Window) -> Option<usize> {
    match raw_window_handle::HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => usize::try_from(handle.hwnd.get()).ok(),
        RawWindowHandle::Xcb(handle) => usize::try_from(handle.window.get()).ok(),
        _ => None,
    }
}

/// Returns whether it worked.
#[cfg(not(windows))]
fn set_visible(window: Option<usize>, visible: bool) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(window) = window.and_then(|id| u32::try_from(id).ok()) {
        return match super::x11::set_visible(window, visible) {
            Ok(()) => true,
            Err(e) => {
                crate::logger::log_error("gpui::main_window", &format!("cannot show or hide the window: {e:#}"));
                false
            }
        };
    }
    let _ = (window, visible);
    false
}

/// Follow the tray and other launches until the app quits.
#[cfg(not(windows))]
async fn serve(wake: Wake, window: AnyWindowHandle, id: Option<usize>, _: WeakEntity<Shell>, cx: &mut AsyncApp) {
    loop {
        wake.notified().await;
        #[cfg(target_os = "linux")]
        if tray::take_quit_request() {
            return cx.update(quit);
        }
        if single_instance::take_show_request() {
            set_visible(id, true);
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    }
}

/// Follow the tray and other launches until the app quits.
///
/// Win32 calls stay outside GPUI updates: they call the window procedure, which updates GPUI.
#[cfg(windows)]
async fn serve(wake: Wake, window: AnyWindowHandle, id: Option<usize>, shell: WeakEntity<Shell>, cx: &mut AsyncApp) {
    let mut tray: Option<Tray> = None;
    let complain = |text: &'static str, cx: &mut AsyncApp| {
        let _ = shell.update(cx, |shell, cx| shell.show_error(text, cx));
    };
    loop {
        wake.notified().await;
        let action = tray.as_ref().and_then(Tray::take_action);
        if action == Some(Action::Quit) {
            drop(tray);
            return cx.update(quit);
        }
        let icon_lost = action == Some(Action::ExplorerRestarted) && !tray.as_ref().is_some_and(Tray::register);
        let park = cx.update(|cx| std::mem::take(&mut cx.global_mut::<Desktop>().park));
        let show = single_instance::take_show_request() || icon_lost || action == Some(Action::Open);
        if show {
            if let Some(tray) = tray.take() {
                tray.restore_window();
            }
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
        if icon_lost {
            complain("Không thể khôi phục biểu tượng khay hệ thống.", cx);
        }
        let Some(id) = id.filter(|_| park && !show && tray.is_none()) else {
            continue;
        };
        if super::win32::is_minimized(id) {
            super::win32::restore(id);
        }
        match Tray::new(waker(&wake), id) {
            Ok(parked) => tray = Some(parked),
            Err(e) => {
                crate::logger::log_error("gpui::main_window", &format!("cannot create the tray icon: {e}"));
                complain("Không thể tạo biểu tượng khay hệ thống.", cx);
            }
        }
    }
}
