//! Window changes on Windows that GPUI does not offer. They call the window procedure at once, so
//! run them outside GPUI updates.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::app_core::app_icon::WindowIcon;
use crate::ui_core::window_place::{with_borders, Area};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, FlashWindowEx, GetClientRect, GetWindowRect, IsIconic, SendMessageW, SetWindowPos,
    ShowWindow, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY, HICON, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL,
    SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_RESTORE, SW_SHOWNA, WM_SETICON,
};

/// Bring a maximized or minimized window back to what it was before.
pub(super) fn restore(window: usize) {
    show(window, SW_RESTORE);
}

/// Hide a window, also from the taskbar, or show it as it was without activating it.
pub(super) fn set_visible(window: usize, visible: bool) {
    show(window, if visible { SW_SHOWNA } else { SW_HIDE });
}

fn show(window: usize, how: SHOW_WINDOW_CMD) {
    // SAFETY: A handle that is no longer a window makes the call fail without effect.
    unsafe {
        ShowWindow(window as HWND, how);
    }
}

/// Move and resize a window without activating it. `area`: left, top, width and height in pixels of
/// the part that GPUI draws, inside the borders of the system.
pub(super) fn place(window: usize, area: [i32; 4]) {
    let (mut outer, mut inner) = (RECT::default(), RECT::default());
    // SAFETY: Both rectangles live through the calls, and a stale handle makes them fail.
    let known = unsafe {
        GetWindowRect(window as HWND, &raw mut outer) != 0 && GetClientRect(window as HWND, &raw mut inner) != 0
    };
    let side = |outer: (i32, i32), inner: (i32, i32)| (outer.1 - outer.0) - (inner.1 - inner.0);
    let borders = if known {
        (
            side((outer.left, outer.right), (inner.left, inner.right)),
            side((outer.top, outer.bottom), (inner.top, inner.bottom)),
        )
    } else {
        (0, 0)
    };
    let [x, y, width, height] = with_borders(area, borders);
    let how = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
    put(window, std::ptr::null_mut(), [x, y, width.max(1), height.max(1)], how);
}

fn put(window: usize, after: HWND, [x, y, width, height]: [i32; 4], how: SET_WINDOW_POS_FLAGS) {
    // SAFETY: A handle that is no longer a window makes the call fail without effect.
    unsafe {
        SetWindowPos(window as HWND, after, x, y, width, height, how);
    }
}

/// Move a window that goes over the edge of its screen back onto it, beside the taskbar.
pub(super) fn pull_onto_screen(window: usize) {
    let hwnd = window as HWND;
    let mut now = RECT::default();
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: Both structs live through the calls, and a stale handle makes them fail.
    let known = unsafe {
        GetWindowRect(hwnd, &raw mut now) != 0
            && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &raw mut screen) != 0
    };
    if !known {
        return;
    }
    let room = screen.rcWork;
    let side = |from: i32, to: i32| (to - from) as f32;
    let area = Area {
        x: side(room.left, now.left),
        y: side(room.top, now.top),
        width: side(now.left, now.right),
        height: side(now.top, now.bottom),
    };
    let to = area.inside((side(room.left, room.right), side(room.top, room.bottom)));
    let (x, y) = (room.left + to.x as i32, room.top + to.y as i32);
    if (x, y) != (now.left, now.top) {
        let how = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER;
        put(window, std::ptr::null_mut(), [x, y, 0, 0], how);
    }
}

/// Keep a window above those of other apps, or no longer, without activating it.
pub(super) fn set_on_top(window: usize, on_top: bool) {
    let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    put(window, after, [0; 4], SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
}

/// Whether the system rounds the corners of small windows, as far as it was asked.
static ROUNDS: AtomicBool = AtomicBool::new(true);

/// Radius that Windows gives such a corner, in pixels at 100%.
pub(super) fn corner_radius() -> f32 {
    if ROUNDS.load(Ordering::Relaxed) {
        8.0
    } else {
        0.0
    }
}

/// Round the corners of a window on Windows 11. Windows 10 leaves them square.
pub(super) fn round_corners(window: usize) {
    let how = DWMWCP_ROUND;
    // SAFETY: The value lives through the call and has the size that is given; a stale handle fails.
    let result = unsafe {
        DwmSetWindowAttribute(
            window as HWND,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const how).cast(),
            size_of_val(&how) as u32,
        )
    };
    ROUNDS.store(result >= 0, Ordering::Relaxed);
}

/// Icon of the window in its title, on the taskbar and between windows; `None` is that of the program.
/// The window gives back the one it had, which nothing uses once both sizes were replaced.
pub(super) fn set_icon(window: usize, icon: Option<&WindowIcon>) {
    let made = icon.map_or(std::ptr::null_mut(), make_icon);
    if icon.is_some() && made.is_null() {
        return;
    }
    // SAFETY: Only this function gives the window icons, so it owns the old one; a stale handle gives back none.
    unsafe {
        let old =
            [ICON_SMALL, ICON_BIG].map(|size| SendMessageW(window as HWND, WM_SETICON, size as usize, made as isize));
        if old[0] != 0 && old[0] != made as isize {
            DestroyIcon(old[0] as HICON);
        }
    }
}

/// The bitmaps have one bit a pixel in rows of whole words, and four bytes a pixel.
fn make_icon(icon: &WindowIcon) -> HICON {
    let pixels = icon.rgba.as_chunks::<4>().0;
    let color: Vec<u8> = pixels.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]).collect();
    let row = (icon.width as usize).div_ceil(16) * 2;
    let mask = vec![0_u8; row * icon.height as usize];
    // SAFETY: Both buffers hold a bitmap of the given size and live through the call.
    unsafe {
        let (width, height) = (icon.width as i32, icon.height as i32);
        CreateIcon(std::ptr::null_mut(), width, height, 1, 32, mask.as_ptr(), color.as_ptr())
    }
}

/// Flash the button of the window on the taskbar until the user comes back to it.
pub(super) fn flash(window: usize) {
    let how = FLASHWINFO {
        cbSize: size_of::<FLASHWINFO>() as u32,
        hwnd: window as HWND,
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: u32::MAX,
        dwTimeout: 0,
    };
    // SAFETY: The struct lives through the call, and a stale handle makes it fail without effect.
    unsafe {
        FlashWindowEx(&how);
    }
}

/// Such a window must be restored before the tray minimizes it: when GPUI is told twice, it stops
/// painting for good.
pub(super) fn is_minimized(window: usize) -> bool {
    // SAFETY: Only reads the state of the window behind the handle.
    unsafe { IsIconic(window as HWND) != 0 }
}
