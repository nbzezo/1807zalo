//! Window changes on Windows that GPUI does not offer. They call the window procedure at once, so
//! run them outside GPUI updates.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_RESTORE};

/// Bring a maximized or minimized window back to what it was before.
pub(super) fn restore(window: usize) {
    // SAFETY: A handle that is no longer a window makes the call fail without effect.
    unsafe {
        ShowWindow(window as HWND, SW_RESTORE);
    }
}

/// Such a window must be restored before the tray minimizes it: when GPUI is told twice, it stops
/// painting for good.
pub(super) fn is_minimized(window: usize) -> bool {
    // SAFETY: Only reads the state of the window behind the handle.
    unsafe { IsIconic(window as HWND) != 0 }
}
