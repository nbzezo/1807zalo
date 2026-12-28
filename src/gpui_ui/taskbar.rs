//! The number of unread messages on the button of the main window on the Windows taskbar. Windows
//! chooses the corner. Run it outside GPUI updates, like [`super::win32`].
//!
//! # Safety
//! Everything runs on the thread of the main window, where GPUI starts COM before it opens a window.
//! Texts and icons live through the calls that take them, and a handle that is no longer a window makes
//! those calls fail without effect. Only this module owns the icon of the badge: it is destroyed once
//! the button shows another one.

use std::cell::RefCell;

use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::Foundation::{HWND as RawWindow, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, RegisterWindowMessageW};

use super::win32::make_icon;
use crate::app_core::app_icon::WindowIcon;

const WATCH: usize = 1;

#[derive(Default)]
struct Badge {
    taskbar: Option<ITaskbarList3>,
    icon: HICON,
    text: HSTRING,
}

thread_local! {
    static BADGE: RefCell<Badge> = RefCell::default();
}

/// Put the badge back whenever Windows makes a new button: after the tray and after Explorer restarts.
pub(super) fn watch(window: usize) {
    unsafe {
        let made = RegisterWindowMessageW(windows_sys::core::w!("TaskbarButtonCreated"));
        if made == 0 || SetWindowSubclass(window as RawWindow, Some(on_message), WATCH, made as usize) == 0 {
            crate::logger::log_error("gpui::taskbar", "cannot watch the taskbar button");
        }
    }
}

unsafe extern "system" fn on_message(
    window: RawWindow,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    made: usize,
) -> LRESULT {
    if message as usize == made {
        apply(window as usize);
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// Show `badge` on the button, told to screen readers as `text`, or take it away.
pub(super) fn set_badge(window: usize, badge: Option<&WindowIcon>, text: &str) {
    let icon = HICON(badge.map_or(std::ptr::null_mut(), make_icon));
    let old = BADGE.with_borrow_mut(|kept| {
        kept.text = text.into();
        std::mem::replace(&mut kept.icon, icon)
    });
    apply(window);
    if !old.is_invalid() {
        unsafe {
            DestroyIcon(old.0);
        }
    }
}

/// A window that is away in the tray has no button: the call fails, and [`watch`] repeats it later.
fn apply(window: usize) {
    let (taskbar, icon, text) = BADGE.with_borrow(|badge| (badge.taskbar.clone(), badge.icon, badge.text.clone()));
    let Some(taskbar) = taskbar.or_else(connect) else { return };
    let _ = unsafe { taskbar.SetOverlayIcon(HWND(window as *mut _), icon, &text) };
}

fn connect() -> Option<ITaskbarList3> {
    let made = unsafe {
        CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            .and_then(|taskbar| taskbar.HrInit().map(|()| taskbar))
    };
    match made {
        Ok(taskbar) => {
            BADGE.with_borrow_mut(|badge| badge.taskbar = Some(taskbar.clone()));
            Some(taskbar)
        }
        Err(e) => {
            crate::logger::log_error("gpui::taskbar", &format!("cannot reach the taskbar: {e}"));
            None
        }
    }
}
