//! Sizes and wording of the window's own title bar, in points before the user's zoom factor.

pub const HEIGHT: f32 = 32.0;
/// Width of the minimize, maximize and close buttons.
pub const CAPTION_WIDTH: f32 = 46.0;
/// Width of the other buttons on the bar.
pub const TOOL_WIDTH: f32 = 36.0;
/// A narrower window drops the version and the user's name.
pub const COMPACT_BELOW: f32 = 560.0;

pub const MINIMIZE_HINT: &str = "Thu nhỏ";
pub const THEME_HINT: &str = "Chuyển đổi giao diện Sáng / Tối";

pub fn close_hint(to_tray: bool) -> &'static str {
    if to_tray {
        "Ẩn xuống khay hệ thống (thoát: menu icon khay hoặc Ctrl+Q)"
    } else {
        "Đóng ứng dụng (Ctrl+Q)"
    }
}

pub fn maximize_hint(maximized: bool) -> &'static str {
    if maximized {
        "Khôi phục kích thước"
    } else {
        "Phóng to toàn màn hình"
    }
}

pub const LOCK_NEEDS_LOGIN: &str = "Đăng nhập để thiết lập Khoá ứng dụng";

/// `ready` when a passcode is set up, so that the button locks.
pub fn lock_hint(ready: bool) -> &'static str {
    match (ready, cfg!(target_os = "macos")) {
        (true, true) => "Khoá ứng dụng (Cmd+L)",
        (true, false) => "Khoá ứng dụng (Ctrl+L)",
        (false, _) => "Thiết lập khoá ứng dụng (App Lock)",
    }
}
