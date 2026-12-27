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

/// Hints of the round buttons in the style of macOS: close, minimize, zoom.
pub fn light_hints(to_tray: bool) -> [&'static str; 3] {
    [if to_tray { "Ẩn cửa sổ" } else { "Đóng ứng dụng" }, MINIMIZE_HINT, "Phóng to / Khôi phục"]
}

/// Whether the window buttons sit on the left as the three lights of macOS, and not on the right as
/// on Windows. `CTDOZLITE_WINDOW_CONTROLS=mac` or `=win` chooses one on any system.
pub fn window_controls_on_left() -> bool {
    let chosen = std::env::var("CTDOZLITE_WINDOW_CONTROLS").ok();
    window_controls_on_left_for(cfg!(target_os = "macos"), chosen.as_deref())
}

pub fn window_controls_on_left_for(is_macos: bool, override_val: Option<&str>) -> bool {
    match override_val.map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "mac" => true,
        Some(v) if v == "win" => false,
        _ => is_macos,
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
