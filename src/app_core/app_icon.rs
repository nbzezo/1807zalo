//! The application icon as embedded PNG files.

pub const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app_icon.png");
/// Single-letter "Z" glyph of the icon for sizes where the "Zalo" wordmark would be unreadable (title bar, tray).
pub const APP_ICON_SMALL_PNG: &[u8] = include_bytes!("../assets/app_icon_small.png");
