//! What the app asks of the desktop: opening links, folder dialogs and clipboard images.

/// Open a URL in the user's default system browser. Trả `Err` thân thiện để
/// caller toast cho user thay vì fail im lặng (#107).
pub(crate) fn open_external_url(url: &str) -> Result<(), String> {
    open_external_url_with_monitor(url, true)
}

/// Mở URL; `monitor_exit=true` thì spawn watcher báo lỗi khi opener exit fail
/// (xdg-open start được nhưng không mở được URL vẫn toast, #2311).
pub(crate) fn open_external_url_with_monitor(
    url: &str,
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))] monitor_exit: bool,
) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("Liên kết trống".into());
    }

    let is_local_file = trimmed.starts_with("file://")
        || std::path::Path::new(trimmed).exists()
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[1] == b':'
            && (trimmed.as_bytes()[2] == b'\\' || trimmed.as_bytes()[2] == b'/'))
        || trimmed.starts_with(r"\\")
        || (cfg!(unix) && trimmed.starts_with('/'));

    // Chuẩn hoá link không scheme (www.x, x.com/abc) thay vì bỏ qua im lặng.
    let owned;
    let target = if is_local_file {
        owned = trimmed.strip_prefix("file://").unwrap_or(trimmed).to_string();
        &owned
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed
    } else if trimmed.contains('.') && !trimmed.contains(' ') && !trimmed.contains("://") {
        owned = format!("https://{trimmed}");
        &owned
    } else {
        return Err(format!("Không mở được liên kết: {trimmed}"));
    };
    #[cfg(target_os = "windows")]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                lp_operation: *const u16,
                lp_file: *const u16,
                lp_parameters: *const u16,
                lp_directory: *const u16,
                n_show_cmd: i32,
            ) -> isize;
        }
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let mut file: Vec<u16> = target.encode_utf16().collect();
        file.push(0);
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                5, // SW_SHOW
            )
        };
        // ShellExecuteW trả <= 32 khi lỗi (không có handler, bị chặn AV/policy).
        // Không fallback qua `cmd /C start`: cmd diễn giải `&` trong URL thành
        // toán tử shell (`https://x/?a=1&calc` → chạy `calc`). Trả lỗi để caller
        // hiện toast thay vì thực thi lệnh ngoài ý muốn.
        if rc > 32 {
            return Ok(());
        }
        Err("Không mở được liên kết (hệ thống chặn mở URL)".into())
    }
    #[cfg(target_os = "macos")]
    {
        match std::process::Command::new("open").arg(target).spawn() {
            Ok(_) => Ok(()),
            Err(e) => Err(format!("Không mở được liên kết ({e})")),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match std::process::Command::new("xdg-open").arg(target).spawn() {
            Ok(mut child) => {
                if monitor_exit {
                    // Free function không có GuiTx: watcher log stderr; launch-fail
                    // vẫn trả Err để caller toast ngay (#2311).
                    std::thread::spawn(move || {
                        if let Ok(status) = child.wait() {
                            if !status.success() {
                                eprintln!("xdg-open exit {status}");
                            }
                        }
                    });
                }
                Ok(())
            }
            Err(e) => Err(format!("Không mở được liên kết ({e})")),
        }
    }
}

/// Native OS folder-picker dialog. Dùng cho chọn thư mục (download dir, data
/// dir, migrate cả thư mục) — khác `attachments::pick_single_file` chỉ chọn được file
/// (#106: nút Open xám vì OFN_FILEMUSTEXIST / `choose file` không cho chọn folder).
pub(crate) fn pick_native_folder_dialog(title: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        super::attachments::win::browse_for_folder(title)
    }
    #[cfg(target_os = "macos")]
    {
        let prompt = format!("POSIX path of (choose folder with prompt \"{title}\")");
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", &prompt])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(out) = std::process::Command::new("zenity")
            .args(["--file-selection", "--directory", "--title", title])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        if let Ok(out) = std::process::Command::new("kdialog")
            .args(["--getexistingdirectory", "."])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(std::path::PathBuf::from(s));
                }
            }
        }
        None
    }
}

/// Folder picker outcome distinguishing user cancellation from helper launch failure (#3609).
pub enum FolderPick {
    Picked(std::path::PathBuf),
    Cancelled,
    LaunchFailed(String),
}

/// Which Settings action a background picker result belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickPurpose {
    DownloadDir,
    StorageRoot,
    MigrateDir,
    MigrateFile,
}

/// What the user is told while a folder is being chosen or files are being moved.
pub(crate) const PICK_BUSY: &str = "Đang chọn thư mục hoặc chuyển dữ liệu, vui lòng đợi xong đã.";

/// Ask for another folder for pictures, files and the cache, and copy them there. This takes long,
/// so it never runs on the thread of the interface. Call `storage_manager::clear_old_storage` once
/// the new folder is stored in the settings.
pub(crate) fn move_storage() -> FolderPick {
    match pick_native_folder_dialog_result("Chọn vị trí lưu trữ dữ liệu Zalo (Media & Bộ nhớ đệm)") {
        FolderPick::Picked(dir) => match crate::storage_manager::relocate_storage_root(&dir) {
            Ok(()) => FolderPick::Picked(dir),
            Err(error) => FolderPick::LaunchFailed(error),
        },
        other => other,
    }
}

/// Start the app once more with the profile named in the settings. Returns what the user is told.
pub(crate) fn open_second_window(
    frontend: &str,
    settings: &crate::app_core::settings::AppSettings,
) -> Result<String, String> {
    let (profile, proxy) = (settings.multi_profile_name.trim(), settings.proxy_url.trim());
    if profile.is_empty() {
        return Err("⚠️ Vui lòng nhập tên Profile (ví dụ: acc2)".into());
    }
    let failed = |error: std::io::Error| format!("⚠️ Không mở được cửa sổ mới: {error}");
    let mut command = std::process::Command::new(std::env::current_exe().map_err(failed)?);
    command.args([frontend, "--profile", profile]);
    if !proxy.is_empty() {
        command.args(["--proxy", proxy]);
    }
    command.spawn().map_err(failed)?;
    Ok(format!("🚀 Đã mở cửa sổ Zalo mới (Profile: {profile})"))
}

pub(crate) fn pick_native_folder_dialog_result(title: &str) -> FolderPick {
    match pick_native_folder_dialog(title) {
        Some(p) => FolderPick::Picked(p),
        None => {
            // Missing helper yields a launch-failure hint; explicit user cancellation stays Cancelled.
            #[cfg(target_os = "windows")]
            let missing = false;
            #[cfg(target_os = "macos")]
            let missing = std::process::Command::new("osascript")
                .args(["-e", "return 1"])
                .output()
                .is_err();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let missing = std::process::Command::new("zenity")
                .arg("--version")
                .output()
                .is_err()
                && std::process::Command::new("kdialog")
                    .arg("--version")
                    .output()
                    .is_err();
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            let hint = "Không mở được hộp chọn thư mục (thiếu zenity/kdialog) — hãy cài một trong hai rồi thử lại";
            #[cfg(target_os = "macos")]
            let hint = "Không mở được hộp chọn thư mục (osascript lỗi)";
            #[cfg(target_os = "windows")]
            let hint = "Không mở được hộp chọn thư mục";
            if missing {
                return FolderPick::LaunchFailed(hint.into());
            }
            FolderPick::Cancelled
        }
    }
}

/// Probe formats only; decoding and clipboard I/O remain on the worker.
pub(crate) fn clipboard_has_image() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
            fn RegisterClipboardFormatA(name: *const u8) -> u32;
        }
        [8, 17, RegisterClipboardFormatA(c"PNG".as_ptr().cast()), RegisterClipboardFormatA(c"image/png".as_ptr().cast())]
            .into_iter().any(|format| format != 0 && IsClipboardFormatAvailable(format) != 0)
    }
    #[cfg(not(target_os = "windows"))]
    { false }
}

/// Save a pasted or captured image as a PNG in the cache of `owner_uin`, the account that started
/// the paste or screenshot (captured before any background work, so a switch meanwhile cannot
/// move the file into another account's cache). `None` when that uin is empty or unsafe as a
/// folder name: nothing is written.
pub(crate) fn finalize_clipboard_rgba_image(
    owner_uin: &str,
    rgba: image::RgbaImage,
) -> Option<(std::path::PathBuf, u32, u32, image::RgbaImage)> {
    static CLIPBOARD_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = CLIPBOARD_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = crate::account_manager::ensure_media_cache_dir_for(owner_uin)?
        .join(format!("clipboard_{now_ms}_{seq}.png"));
    crate::clipboard_image_file::write_new_png(&path, &rgba).ok()?;

    let thumb = if width > 240 || height > 240 {
        image::imageops::thumbnail(&rgba, 240, 240)
    } else {
        rgba
    };
    Some((path, width, height, thumb))
}

/// Read an image from the Windows Clipboard supporting:
/// 1. Registered `"PNG"` / `"image/png"` streams (Snipping Tool, ShareX, Chrome/Edge, Discord)
/// 2. `CF_DIB` (`8`) / `CF_DIBV5` (`17`) 24-bit & 32-bit bitmaps (`BI_RGB` & `BI_BITFIELDS`)
///
/// Copied files (`CF_HDROP`) are handled by [`super::attachments::read_clipboard_file_list`].
///
/// The PNG is written to the cache of `owner_uin` (see [`finalize_clipboard_rgba_image`]).
pub(crate) fn read_clipboard_image_to_png(
    owner_uin: &str,
) -> Option<(std::path::PathBuf, u32, u32, image::RgbaImage)> {
    #[cfg(target_os = "windows")]
    {
        const CF_DIB: u32 = 8;
        const CF_DIBV5: u32 = 17;
        #[link(name = "user32")]
        extern "system" {
            fn IsClipboardFormatAvailable(format: u32) -> i32;
            fn RegisterClipboardFormatA(lpsz_format: *const u8) -> u32;
            fn CloseClipboard() -> i32;
            fn GetClipboardData(u_format: u32) -> *mut std::ffi::c_void;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(h_mem: *mut std::ffi::c_void) -> *const u8;
            fn GlobalUnlock(h_mem: *mut std::ffi::c_void) -> i32;
            fn GlobalSize(h_mem: *mut std::ffi::c_void) -> usize;
        }

        // SAFETY: clipboard handles are inspected and released on this thread; locked data is copied before release.
        unsafe {
            let cf_png = RegisterClipboardFormatA(c"PNG".as_ptr().cast());
            let cf_mime_png = RegisterClipboardFormatA(c"image/png".as_ptr().cast());
            let has_png = cf_png != 0 && IsClipboardFormatAvailable(cf_png) != 0;
            let has_mime_png = cf_mime_png != 0 && IsClipboardFormatAvailable(cf_mime_png) != 0;
            let has_dib = IsClipboardFormatAvailable(CF_DIB) != 0
                || IsClipboardFormatAvailable(CF_DIBV5) != 0;

            if !has_png && !has_mime_png && !has_dib {
                return None;
            }

            if !super::attachments::win::try_open_clipboard() {
                return None;
            }

            // 1. Try raw PNG stream first (preserves exact RGBA and avoids DIB header quirks)
            for fmt in [cf_png, cf_mime_png] {
                if fmt != 0 && IsClipboardFormatAvailable(fmt) != 0 {
                    let hmem = GetClipboardData(fmt);
                    if !hmem.is_null() {
                        let ptr = GlobalLock(hmem);
                        let len = GlobalSize(hmem);
                        if !ptr.is_null() && len > 8 {
                            let bytes = std::slice::from_raw_parts(ptr, len).to_vec();
                            GlobalUnlock(hmem);
                            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                CloseClipboard();
                                return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                            }
                        } else if !ptr.is_null() {
                            GlobalUnlock(hmem);
                        }
                    }
                }
            }

            // Validate while borrowed, then release handles before pixel decoding.
            for format in [CF_DIBV5, CF_DIB] {
                if IsClipboardFormatAvailable(format) == 0 {
                    continue;
                }
                let handle = GetClipboardData(format);
                if handle.is_null() {
                    continue;
                }
                let len = GlobalSize(handle);
                if !(40..=crate::clipboard_dib::MAX_RAW).contains(&len) {
                    continue;
                }
                let ptr = GlobalLock(handle);
                if ptr.is_null() {
                    continue;
                }
                // SAFETY: GlobalSize bounds this locked allocation; no borrowed data escapes.
                let borrowed = std::slice::from_raw_parts(ptr, len);
                let owned = crate::clipboard_dib::validate_dib(borrowed)
                    .ok()
                    .map(|_| borrowed.to_vec());
                GlobalUnlock(handle);
                if let Some(bytes) = owned {
                    CloseClipboard();
                    return crate::clipboard_dib::decode_dib(&bytes)
                        .ok()
                        .and_then(|rgba| finalize_clipboard_rgba_image(owner_uin, rgba));
                }
            }

            CloseClipboard();
            None
        }
    }
    #[cfg(target_os = "macos")]
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let tmp = std::env::temp_dir().join(format!("zalo_mac_clip_{now}.png"));
        let tmp_str = tmp.to_str().unwrap_or("/tmp/zalo_mac_clip.png");
        let script = format!(
            "ObjC.import('AppKit');\
            var pb = $.NSPasteboard.generalPasteboard;\
            var img = $.NSImage.alloc.initWithPasteboard(pb);\
            if (!img || img.isNil()) {{ 'none'; }} else {{\
                var tiff = img.TIFFRepresentation;\
                var rep = tiff && !tiff.isNil() ? $.NSBitmapImageRep.imageRepWithData(tiff) : null;\
                var png = rep && !rep.isNil() ? rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()) : null;\
                if (png && !png.isNil() && png.writeToFileAtomically($( {tmp_str:?} ), true)) {{ 'ok'; }} else {{ 'none'; }}\
            }}"
        );
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if s.trim() == "ok" && tmp.exists() {
                if let Ok(bytes) = std::fs::read(&tmp) {
                    let _ = std::fs::remove_file(&tmp);
                    if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                        return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                    }
                }
                let _ = std::fs::remove_file(&tmp);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Wayland (`wl-paste --type image/png`) or X11 (`xclip -selection clipboard -t image/png -o`)
        for (prog, args) in [
            ("wl-paste", &["--no-newline", "--type", "image/png"][..]),
            (
                "xclip",
                &["-selection", "clipboard", "-t", "image/png", "-o"][..],
            ),
        ] {
            if let Ok(out) = std::process::Command::new(prog).args(args).output() {
                if out.status.success() && out.stdout.len() > 8 {
                    if let Ok(dyn_img) = image::load_from_memory(&out.stdout) {
                        return finalize_clipboard_rgba_image(owner_uin, dyn_img.to_rgba8());
                    }
                }
            }
        }
        None
    }
}

/// Show a file in the file manager of the OS (Finder, Explorer, or the opened folder on Linux).
/// Fire and forget: a failure to open is ignored (#102).
pub(crate) fn reveal_in_file_manager(path: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").args(["-R", path]).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        if let Some(raw_select) = crate::storage_manager::windows_explorer_select_arg(path) {
            let _ = std::process::Command::new("explorer")
                .raw_arg(raw_select)
                .spawn();
        } else if let Some(parent) = std::path::Path::new(path).parent() {
            crate::storage_manager::open_in_file_manager(parent);
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // Ask the file manager to open the folder with the file selected
        // (`org.freedesktop.FileManager1`, Nautilus/Dolphin/Nemo); fall back to opening the
        // parent folder. Runs on its own thread because `gdbus` is waited on.
        let path = path.to_string();
        let _ = std::thread::Builder::new()
            .name("reveal-file".into())
            .spawn(move || {
                let uri = file_uri(&path);
                let shown = std::process::Command::new("gdbus")
                    .args([
                        "call",
                        "--session",
                        "--dest",
                        "org.freedesktop.FileManager1",
                        "--object-path",
                        "/org/freedesktop/FileManager1",
                        "--method",
                        "org.freedesktop.FileManager1.ShowItems",
                        &format!("['{uri}']"),
                        "",
                    ])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                if !shown {
                    let parent = std::path::Path::new(&path)
                        .parent()
                        .map(|p| p.as_os_str().to_owned())
                        .unwrap_or_else(|| ".".into());
                    let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
                }
            });
    }
}

/// `file://` URI for an absolute path, percent-encoding everything outside the RFC 3986
/// unreserved set (and `'`, which would break the GVariant string literal).
#[cfg_attr(any(target_os = "windows", target_os = "macos"), allow(dead_code))]
fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
