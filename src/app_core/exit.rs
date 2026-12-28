//! Last steps before the process ends, once the window is gone.

use std::path::Path;
use std::time::Duration;

use crate::{persist_queue, single_instance, store_jobs, updater};

/// Wait for queued writes to reach the disk, and tell the user when some did not.
pub fn settle_writes() {
    let threads_settled = persist_queue::wait_settled(Duration::from_secs(3)) && !persist_queue::is_failing();
    let jobs_flushed = store_jobs::shared().flush(Duration::from_secs(5));
    crate::db_keeper::release();
    if let Some(line) = store_jobs::exit_report(threads_settled, jobs_flushed) {
        crate::logger::log_error("gui::exit", line);
        warn(store_jobs::EXIT_UNSAVED_TITLE, store_jobs::EXIT_UNSAVED_TEXT);
    }
}

/// Start the app again after [`settle_writes`]. `program`: the executable that an update put in
/// place; when it does not start, the one before comes back.
pub fn relaunch(program: Option<&Path>) {
    let Err(e) = single_instance::relaunch(program) else { return };
    crate::logger::log_error("gui::relaunch", &e.to_string());
    let restored = program.is_some_and(updater::restore_previous_portable);
    if !(restored && single_instance::relaunch(program).is_ok()) {
        warn("Chưa mở lại được", "Chưa tự mở lại được 1807zalo. Hãy mở lại ứng dụng.");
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
