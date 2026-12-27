//! What GPUI does not offer about the windows and the menu of macOS.

use gpui::{actions, App, KeyBinding, Menu, MenuItem, SystemMenuType, Window};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSNormalWindowLevel, NSView, NSWindow};
use raw_window_handle::RawWindowHandle;

use super::shortcuts::Quit;

actions!(mac, [About, Hide, HideOthers, ShowAll]);

pub(super) type NativeWindow = Retained<NSWindow>;

/// The window as AppKit knows it.
///
/// SAFETY: the handle holds a view that lives as long as `window`, which is borrowed here, and GPUI
/// runs on the main thread.
pub(super) fn window_of(window: &Window) -> Option<NativeWindow> {
    let RawWindowHandle::AppKit(handle) = raw_window_handle::HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
}

/// Whether the window is in the Dock.
pub(super) fn is_minimized(window: &Window) -> bool {
    window_of(window).is_some_and(|window| window.isMiniaturized())
}

/// Keep a window above those of other apps, or no longer. It happens after the current update, for
/// AppKit may tell GPUI about it.
pub(super) fn set_on_top(on_top: bool, window: &Window, cx: &App) {
    let Some(window) = window_of(window) else { return };
    let level = if on_top { NSFloatingWindowLevel } else { NSNormalWindowLevel };
    cx.spawn(async move |_| window.setLevel(level)).detach();
}

/// The menu that every app has at the top of the screen, with the usual keys.
pub(super) fn set_menu(cx: &mut App) {
    cx.on_action(|_: &About, cx| {
        cx.spawn(async move |_| {
            if let Some(main) = MainThreadMarker::new() {
                NSApplication::sharedApplication(main).orderFrontStandardAboutPanel(None);
            }
        })
        .detach();
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.bind_keys([KeyBinding::new("cmd-h", Hide, None), KeyBinding::new("alt-cmd-h", HideOthers, None)]);
    let items = vec![
        MenuItem::action("Giới thiệu về 1807zalo", About),
        MenuItem::separator(),
        MenuItem::os_submenu("Dịch vụ", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action("Ẩn 1807zalo", Hide),
        MenuItem::action("Ẩn ứng dụng khác", HideOthers),
        MenuItem::action("Hiện tất cả", ShowAll),
        MenuItem::separator(),
        MenuItem::action("Thoát 1807zalo", Quit),
    ];
    cx.set_menus([Menu::new("1807zalo").items(items)]);
}
