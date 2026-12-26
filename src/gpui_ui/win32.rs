//! Window changes on Windows that GPUI does not offer. They call the window procedure at once, so
//! run them outside GPUI updates.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FlashWindowEx, IsIconic, SetWindowPos, ShowWindow, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_NOZORDER, SW_RESTORE,
};

/// Bring a maximized or minimized window back to what it was before.
pub(super) fn restore(window: usize) {
    // SAFETY: A handle that is no longer a window makes the call fail without effect.
    unsafe {
        ShowWindow(window as HWND, SW_RESTORE);
    }
}

/// Move and resize a window without activating it. `area`: left, top, width and height in pixels.
pub(super) fn place(window: usize, [x, y, width, height]: [i32; 4]) {
    // SAFETY: A handle that is no longer a window makes the call fail without effect.
    unsafe {
        let how = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
        SetWindowPos(window as HWND, std::ptr::null_mut(), x, y, width.max(1), height.max(1), how);
    }
}

/// Round the corners of a window on Windows 11. Windows 10 leaves them square.
pub(super) fn round_corners(window: usize) {
    let how = DWMWCP_ROUND;
    // SAFETY: The value lives through the call and has the size that is given; a stale handle fails.
    unsafe {
        DwmSetWindowAttribute(
            window as HWND,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const how).cast(),
            size_of_val(&how) as u32,
        );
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
