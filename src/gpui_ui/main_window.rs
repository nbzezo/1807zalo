//! Life of the main window on the desktop: closing, hiding to the tray, coming back, quitting.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[cfg(any(windows, target_os = "linux"))]
use gpui::AppContext;
use gpui::{AnyWindowHandle, App, AsyncApp, Bounds, Global, Pixels, Size, WeakEntity, Window};
#[cfg(any(windows, target_os = "linux"))]
use raw_window_handle::RawWindowHandle;
use tokio::sync::Notify;

use super::shell::Shell;
use super::shortcuts::Quit;
use super::views::incoming::Alert;
#[cfg(any(windows, target_os = "linux"))]
#[cfg(windows)]
use crate::app_core::app_icon::unread_badge;
#[cfg(target_os = "linux")]
use crate::app_core::app_icon::window_icon;
use crate::app_core::model::delivery::ParkedAlerts;
#[cfg(target_os = "linux")]
use crate::app_core::tray;
#[cfg(windows)]
use crate::app_core::windows_tray::{windows_close_action, Action, Tray, WindowsCloseAction};
use crate::app_core::UiWaker;
#[cfg(windows)]
use crate::login::unix_now;
use crate::single_instance::{self, InstanceGuard};

/// Raised by the tray and by a second launch, from their own threads.
pub(super) type Wake = Arc<Notify>;

/// Set when the app starts again once it ended, with the executable that an update put in place.
pub(super) type Again = Rc<RefCell<Option<Option<PathBuf>>>>;

/// How long the notes may take to be stored before the window comes up.
const STORING: Duration = Duration::from_millis(500);

struct Desktop {
    wake: Wake,
    again: Again,
    quitting: bool,
    /// A window other than the main one, or the menu of macOS, asked to quit; [`serve`] does it.
    quit_asked: bool,
    /// Unread messages the icon of the window tells about.
    #[cfg(any(windows, target_os = "linux"))]
    on_icon: Option<usize>,
    /// The close button asked for the tray; [`serve`] does it once GPUI is out of the way.
    #[cfg(windows)]
    park: bool,
    /// Something came while the user was elsewhere: what the tray icon says, if anything.
    #[cfg(windows)]
    news: Option<Alert>,
    /// The window is in the tray, and what was announced since.
    #[cfg(windows)]
    parked: Option<ParkedAlerts>,
    /// The window is hidden until another launch or the tray shows it.
    #[cfg(target_os = "linux")]
    hidden: bool,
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

pub(super) fn init(wake: Wake, again: Again, cx: &mut App) {
    #[cfg(target_os = "linux")]
    let tray = {
        let quit = waker(&wake);
        tray::spawn(show_request(&wake), move || quit.wake())
    };
    cx.set_global(Desktop {
        wake,
        again,
        quitting: false,
        quit_asked: false,
        #[cfg(any(windows, target_os = "linux"))]
        on_icon: None,
        #[cfg(windows)]
        park: false,
        #[cfg(windows)]
        news: None,
        #[cfg(windows)]
        parked: None,
        #[cfg(target_os = "linux")]
        hidden: false,
        #[cfg(target_os = "linux")]
        tray,
    });
    cx.on_action(|_: &Quit, cx| {
        let desktop = cx.global_mut::<Desktop>();
        desktop.quit_asked = true;
        desktop.wake.notify_one();
    });
}

/// Let the main window close, hide and come back as its settings say.
pub(super) fn attach(shell: WeakEntity<Shell>, window: &mut Window, cx: &mut App) {
    let wake = cx.global::<Desktop>().wake.clone();
    let handle = Window::window_handle(window);
    #[cfg(any(windows, target_os = "linux"))]
    let id = native_id(window);
    #[cfg(target_os = "macos")]
    let id = super::appkit::window_of(window);
    #[cfg(windows)]
    if let Some(id) = id {
        cx.spawn(async move |_| super::taskbar::watch(id)).detach();
    }
    show_unread(0, window, cx);
    let closing = shell.clone();
    window.on_window_should_close(cx, move |window, cx| {
        if !is_quitting(cx) && !closing.update(cx, |shell, cx| shell.closes_now(window, cx)).unwrap_or(true) {
            return false;
        }
        let how = closing.update(cx, |shell, cx| shell.lock_before_hiding(window, cx)).unwrap_or_default();
        close_requested(how, window, cx)
    });
    cx.spawn(async move |cx| serve(wake, handle, id, shell, cx).await).detach();
}

/// What was announced since the window went to the tray, if it did. [`put_parked`] gives it back.
pub(super) fn take_parked(cx: &mut App) -> Option<ParkedAlerts> {
    #[cfg(windows)]
    if cx.has_global::<Desktop>() {
        return cx.global_mut::<Desktop>().parked.take();
    }
    let _ = cx;
    None
}

pub(super) fn put_parked(parked: Option<ParkedAlerts>, cx: &mut App) {
    #[cfg(windows)]
    if cx.has_global::<Desktop>() {
        cx.global_mut::<Desktop>().parked = parked;
        return;
    }
    let _ = (parked, cx);
}

/// Whether the window is away in the tray of Windows, whose icon tells what comes.
pub(super) fn is_parked(cx: &App) -> bool {
    #[cfg(windows)]
    return cx.try_global::<Desktop>().is_some_and(|desktop| desktop.parked.is_some());
    #[cfg(not(windows))]
    {
        let _ = cx;
        false
    }
}

/// Show that `count` messages are unread: as a number on the icon of the window and as a mark at
/// the tray icon. The tray icon of Windows shows no such mark.
pub(super) fn show_unread(count: usize, window: &Window, cx: &mut App) {
    #[cfg(any(windows, target_os = "linux"))]
    show_on_icon(count, window, cx);
    #[cfg(target_os = "linux")]
    if cx.has_global::<Desktop>() {
        if let Some(tray) = &mut cx.global_mut::<Desktop>().tray {
            tray.set_unread(count);
        }
    }
    let _ = (count, window, cx);
}

#[cfg(any(windows, target_os = "linux"))]
fn show_on_icon(count: usize, window: &Window, cx: &mut App) {
    let Some(id) = native_id(window).filter(|_| cx.has_global::<Desktop>()) else { return };
    if cx.global_mut::<Desktop>().on_icon.replace(count) == Some(count) {
        return;
    }
    #[cfg(windows)]
    let size = (16.0 * window.scale_factor()).round() as u32;
    #[cfg(windows)]
    let picture = cx.background_spawn(async move { unread_badge(count, size) });
    #[cfg(target_os = "linux")]
    let picture = cx.background_spawn(async move { window_icon(count) });
    cx.spawn(async move |cx| {
        let picture = picture.await;
        if cx.update(|cx| cx.global::<Desktop>().on_icon != Some(count)) {
            return;
        }
        #[cfg(windows)]
        super::taskbar::set_badge(id, picture.as_ref(), &format!("{count} tin chưa đọc"));
        #[cfg(target_os = "linux")]
        if let Some(Err(e)) = picture.map(|picture| super::x11::set_icon(id, &picture)) {
            crate::logger::log_error("gpui::main_window", &format!("cannot set the window icon: {e:#}"));
        }
    })
    .detach();
}

/// Move and resize a small window on a screen of this `scale` without giving it the focus, which GPUI's own resizing does on
/// Windows.
pub(super) fn place(bounds: Bounds<Pixels>, scale: f32, window: &mut Window, cx: &mut App) {
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(id) = native_id(window) {
        let area = bounds.to_device_pixels(scale);
        let [x, y, width, height] =
            [area.origin.x, area.origin.y, area.size.width, area.size.height].map(|side| side.0);
        cx.spawn(async move |_| {
            #[cfg(windows)]
            super::win32::place(id, [x, y, width, height]);
            #[cfg(target_os = "linux")]
            if let Err(e) = super::x11::place(id, [x, y, width, height]) {
                crate::logger::log_error("gpui::main_window", &format!("cannot move the window: {e:#}"));
            }
        })
        .detach();
        return;
    }
    let _ = (scale, cx);
    window.resize(bounds.size);
}

/// Hide a window that goes to the tray with the main one, or show it again without the focus. Only on
/// Windows: elsewhere it stays.
pub(super) fn show_beside(visible: bool, window: &Window, cx: &mut App) {
    #[cfg(windows)]
    if let Some(id) = native_id(window) {
        cx.spawn(async move |_| super::win32::set_visible(id, visible)).detach();
    }
    let _ = (visible, window, cx);
}

/// Make the window larger. On Windows it moves when it would go over the edge of the screen; other
/// systems place it themselves. GPUI resizes in a task of this thread, which runs before this one.
pub(super) fn grow(size: Size<Pixels>, window: &mut Window, cx: &mut App) {
    window.resize(size);
    #[cfg(windows)]
    if let Some(id) = native_id(window) {
        cx.spawn(async move |_| super::win32::pull_onto_screen(id)).detach();
    }
    let _ = cx;
}

/// Whether the window is on the taskbar or in the Dock only. Windows moves it far off the screen for
/// that.
pub(super) fn is_minimized(window: &Window) -> bool {
    #[cfg(windows)]
    return native_id(window).is_some_and(super::win32::is_minimized);
    #[cfg(target_os = "macos")]
    return super::appkit::is_minimized(window);
    #[cfg(target_os = "linux")]
    {
        let _ = window;
        false
    }
}

/// Keep a window above those of other apps, or no longer.
pub(super) fn set_on_top(on_top: bool, window: &Window, cx: &App) {
    #[cfg(target_os = "macos")]
    super::appkit::set_on_top(on_top, window, cx);
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(id) = native_id(window) {
        cx.spawn(async move |_| {
            #[cfg(windows)]
            super::win32::set_on_top(id, on_top);
            #[cfg(target_os = "linux")]
            if let Err(e) = super::x11::set_on_top(id, on_top) {
                crate::logger::log_error("gpui::main_window", &format!("cannot keep the window on top: {e:#}"));
            }
        })
        .detach();
    }
    let _ = (on_top, window, cx);
}

/// Give a window without a frame the round corners of the system.
pub(super) fn round_corners(window: &Window, cx: &App) {
    #[cfg(windows)]
    if let Some(id) = native_id(window) {
        cx.spawn(async move |_| super::win32::round_corners(id)).detach();
    }
    let _ = (window, cx);
}

/// Radius for the edge of a small window that has [`round_corners`]: that of the system where it cuts
/// the corners, else the one the window was designed with.
pub(super) fn corner_radius(designed: Pixels) -> Pixels {
    #[cfg(windows)]
    let designed = gpui::px(super::win32::corner_radius()).min(designed);
    designed
}

/// Whether the window is minimized or hidden, so that nobody sees what it draws.
#[cfg(windows)]
pub(super) fn is_out_of_sight(window: &Window, cx: &App) -> bool {
    let parked = cx.try_global::<Desktop>().is_some_and(|desktop| desktop.parked.is_some());
    parked || native_id(window).is_some_and(super::win32::is_minimized)
}

/// Whether the window is hidden, so that nobody sees what it draws.
#[cfg(target_os = "linux")]
pub(super) fn is_out_of_sight(_: &Window, cx: &App) -> bool {
    cx.try_global::<Desktop>().is_some_and(|desktop| desktop.hidden)
}

/// Whether the window is in the Dock, so that nobody sees what it draws.
#[cfg(target_os = "macos")]
pub(super) fn is_out_of_sight(window: &Window, _: &App) -> bool {
    is_minimized(window)
}

/// Play the sound and tell the desktop, unless there is none.
pub(super) fn alert(alert: &Alert, has_focus: bool, cx: &mut App) {
    if !cx.has_global::<Desktop>() {
        return;
    }
    if alert.sound {
        crate::media::play_notification_chime();
    }
    #[cfg(windows)]
    if !has_focus {
        let desktop = cx.global_mut::<Desktop>();
        desktop.news = Some(alert.clone());
        desktop.wake.notify_one();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = has_focus;
        crate::os_notify::notify_chat_batch(&alert.banners);
    }
}

/// Play the sound of something new, unless there is no desktop.
pub(super) fn chime(cx: &App) {
    if cx.has_global::<Desktop>() {
        crate::media::play_notification_chime();
    }
}

/// Bring the main window to the front, also out of the tray.
pub(super) fn come_forward(cx: &App) {
    if let Some(desktop) = cx.try_global::<Desktop>() {
        single_instance::request_show();
        desktop.wake.notify_one();
    }
}

/// Somebody calls: bring the window out of the tray of Windows, or have its button there flash.
pub(super) fn ring(cx: &mut App) {
    #[cfg(windows)]
    if cx.has_global::<Desktop>() {
        if cx.global::<Desktop>().parked.is_some() {
            return come_forward(cx);
        }
        let desktop = cx.global_mut::<Desktop>();
        desktop.news = Some(Alert { sound: false, flash: true, banners: Vec::new(), tray: None });
        desktop.wake.notify_one();
    }
    let _ = cx;
}

/// End the app without asking the tray.
pub(super) fn quit(cx: &mut App) {
    if cx.has_global::<Desktop>() {
        cx.global_mut::<Desktop>().quitting = true;
    }
    cx.quit();
}

/// End the app and start it again, as `program` if an update put that in place.
pub(super) fn start_again(program: Option<PathBuf>, cx: &mut App) {
    if let Some(desktop) = cx.try_global::<Desktop>() {
        *desktop.again.borrow_mut() = Some(program);
    }
    quit(cx);
}

/// Whether there is a desktop to tell about news, which tests do not have.
pub(super) fn has_desktop(cx: &App) -> bool {
    cx.has_global::<Desktop>()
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

/// What closing the window depends on.
#[derive(Clone, Copy, Default)]
pub(super) struct Closing {
    /// The setting that keeps the app running.
    pub to_tray: bool,
    /// During a call Windows minimizes the window instead of hiding it.
    #[cfg(windows)]
    pub in_call: bool,
}

/// Do what the close button of the window does.
pub(super) fn close(how: Closing, window: &mut Window, cx: &mut App) {
    if close_requested(how, window, cx) {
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
        close_to_tray
            && cx.try_global::<Desktop>().is_some_and(|desktop| desktop.tray.is_some())
            && tray::can_hide_window()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = cx;
        close_to_tray
    }
}

/// Answer to the close button. Returns whether the window may close, which ends the app.
#[cfg(windows)]
fn close_requested(how: Closing, window: &mut Window, cx: &mut App) -> bool {
    let desktop = cx.global_mut::<Desktop>();
    match windows_close_action(desktop.quitting, how.to_tray, how.in_call) {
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
#[cfg(target_os = "linux")]
fn close_requested(how: Closing, window: &mut Window, cx: &mut App) -> bool {
    if !is_quitting(cx) && hides_to_tray(how.to_tray, cx) && set_visible(native_id(window), false) {
        cx.global_mut::<Desktop>().hidden = true;
        return false;
    }
    cx.global_mut::<Desktop>().quitting = true;
    true
}

/// Answer to the close button, which puts the window into the Dock while the app keeps running.
/// Returns whether the window may close, which ends the app.
#[cfg(target_os = "macos")]
fn close_requested(how: Closing, window: &mut Window, cx: &mut App) -> bool {
    if !is_quitting(cx) && how.to_tray {
        window.minimize_window();
        return false;
    }
    cx.global_mut::<Desktop>().quitting = true;
    true
}

/// The window's id in the window system.
#[cfg(any(windows, target_os = "linux"))]
fn native_id(window: &Window) -> Option<usize> {
    match raw_window_handle::HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => usize::try_from(handle.hwnd.get()).ok(),
        RawWindowHandle::Xcb(handle) => usize::try_from(handle.window.get()).ok(),
        _ => None,
    }
}

/// Returns whether it worked.
#[cfg(target_os = "linux")]
fn set_visible(window: Option<usize>, visible: bool) -> bool {
    if let Some(window) = window.and_then(|id| u32::try_from(id).ok()) {
        return match super::x11::set_visible(window, visible) {
            Ok(()) => true,
            Err(e) => {
                crate::logger::log_error("gpui::main_window", &format!("cannot show or hide the window: {e:#}"));
                false
            }
        };
    }
    false
}

/// The app is quit from its main window. Only the menu of macOS belongs to every window.
pub(super) fn quit_elsewhere(_: &Quit, _: &mut Window, cx: &mut App) {
    if cfg!(target_os = "macos") {
        cx.propagate();
    }
}

fn take_quit_asked(cx: &mut AsyncApp) -> bool {
    cx.update(|cx| std::mem::take(&mut cx.global_mut::<Desktop>().quit_asked))
}

/// Whether the app can end at once. Otherwise it does when the notes are stored, or its window
/// comes up to say what is missing.
async fn quits_from_tray(window: AnyWindowHandle, shell: &WeakEntity<Shell>, cx: &mut AsyncApp) -> bool {
    let ask = |_, window: &mut Window, cx: &mut App| shell.update(cx, |shell, cx| shell.quits_now(window, cx));
    if !matches!(window.update(cx, ask), Ok(Ok(false))) {
        return true;
    }
    cx.background_executor().timer(STORING).await;
    cx.update(|cx| come_forward(cx));
    false
}

/// Follow the tray and other launches until the app quits.
#[cfg(target_os = "linux")]
async fn serve(wake: Wake, window: AnyWindowHandle, id: Option<usize>, shell: WeakEntity<Shell>, cx: &mut AsyncApp) {
    loop {
        wake.notified().await;
        let quit_asked = tray::take_quit_request() | take_quit_asked(cx);
        if quit_asked && quits_from_tray(window, &shell, cx).await {
            return cx.update(quit);
        }
        if single_instance::take_show_request() {
            set_visible(id, true);
            cx.update(|cx| cx.global_mut::<Desktop>().hidden = false);
            let _ = shell.update(cx, |shell, cx| shell.came_back(cx));
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    }
}

/// Follow other launches until the app quits. AppKit is called outside GPUI updates, for it tells GPUI
/// about its windows.
#[cfg(target_os = "macos")]
async fn serve(
    wake: Wake,
    window: AnyWindowHandle,
    native: Option<super::appkit::NativeWindow>,
    shell: WeakEntity<Shell>,
    cx: &mut AsyncApp,
) {
    loop {
        wake.notified().await;
        if take_quit_asked(cx) && quits_from_tray(window, &shell, cx).await {
            return cx.update(quit);
        }
        if !single_instance::take_show_request() {
            continue;
        }
        if let Some(native) = &native {
            native.deminiaturize(None);
        }
        let _ = shell.update(cx, |shell, cx| shell.came_back(cx));
        cx.update(|cx| cx.activate(true));
        let _ = window.update(cx, |_, window, _| window.activate_window());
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
        let quit_asked = take_quit_asked(cx) || action == Some(Action::Quit);
        if quit_asked && quits_from_tray(window, &shell, cx).await {
            drop(tray);
            return cx.update(quit);
        }
        let icon_lost = action == Some(Action::ExplorerRestarted) && !tray.as_ref().is_some_and(Tray::register);
        match (cx.update(|cx| cx.global_mut::<Desktop>().news.take()), &tray, id) {
            (Some(news), Some(tray), _) => {
                if let Some(text) = news.tray {
                    tray.notify(&text);
                }
            }
            (Some(news), None, Some(id)) if news.flash => super::win32::flash(id),
            _ => {}
        }
        let park = cx.update(|cx| std::mem::take(&mut cx.global_mut::<Desktop>().park));
        let show = single_instance::take_show_request() || icon_lost || action == Some(Action::Open);
        if show {
            if let Some(tray) = tray.take() {
                tray.restore_window();
                cx.update(|cx| cx.global_mut::<Desktop>().parked = None);
            }
            let _ = shell.update(cx, |shell, cx| shell.came_back(cx));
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
            Ok(parked) => {
                tray = Some(parked);
                cx.update(|cx| cx.global_mut::<Desktop>().parked = Some(ParkedAlerts::since(unix_now())));
            }
            Err(e) => {
                crate::logger::log_error("gpui::main_window", &format!("cannot create the tray icon: {e}"));
                complain("Không thể tạo biểu tượng khay hệ thống.", cx);
                let _ = shell.update(cx, |shell, cx| shell.came_back(cx));
            }
        }
    }
}
