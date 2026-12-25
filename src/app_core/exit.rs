//! Last steps before the process ends, once the window is gone.

use std::time::Duration;

use crate::{persist_queue, store_jobs};

/// Wait for queued writes to reach the disk, and tell the user when some did not.
pub fn settle_writes() {
    let threads_settled = persist_queue::wait_settled(Duration::from_secs(3));
    let jobs_flushed = store_jobs::shared().flush(Duration::from_secs(5));
    if let Some(line) = store_jobs::exit_report(threads_settled, jobs_flushed) {
        crate::logger::log_error("gui::exit", line);
        warn(store_jobs::EXIT_UNSAVED_TITLE, store_jobs::EXIT_UNSAVED_TEXT);
    }
}

/// Show `text` after the window is gone. On Windows a modal message box (both UTF-16 buffers
/// are NUL terminated and outlive the call); elsewhere a line on stderr.
pub fn warn(title: &str, text: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (message, title) = (wide(text), wide(title));
        unsafe {
            MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), MB_ICONWARNING);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("{title}");
        eprintln!("{text}");
    }
}
