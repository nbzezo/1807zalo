//! Operating-system "reduce motion" preference (UI/UX plan, wave 3, PR-9). It only seeds the
//! animation setting on the very first run (no settings file yet); after that the user's own
//! choice in Cài đặt always wins. Windows reads `SPI_GETCLIENTAREAANIMATION`, Linux asks GNOME
//! `gsettings`, macOS reads the Universal Access `reduceMotion` default.

/// Parse `gsettings get org.gnome.desktop.interface enable-animations` output.
/// Returns whether animations are enabled, or `None` for empty or unrecognised output.
pub fn parse_enable_animations(raw: &str) -> Option<bool> {
    match raw.trim().trim_matches('\'').trim_matches('"').trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Parse `defaults read com.apple.universalaccess reduceMotion` output (`1` / `0`).
/// Returns whether the user asked to reduce motion.
pub fn parse_reduce_motion_flag(raw: &str) -> Option<bool> {
    match raw.trim() {
        "1" | "true" | "YES" => Some(true),
        "0" | "false" | "NO" => Some(false),
        _ => None,
    }
}

/// First-run default for the in-app animation toggle: off only when the OS explicitly asks to
/// reduce motion; unknown keeps animations on, as before.
pub fn default_animations_enabled(os_reduce_motion: Option<bool>) -> bool {
    !os_reduce_motion.unwrap_or(false)
}

/// Whether the OS asks apps to reduce motion, or `None` when it cannot be read.
pub fn os_reduce_motion() -> Option<bool> {
    platform::reduce_motion()
}

#[cfg(target_os = "windows")]
mod platform {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };

    pub(super) fn reduce_motion() -> Option<bool> {
        let mut enabled: i32 = 1;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            )
        };
        if ok == 0 {
            None
        } else {
            Some(enabled == 0)
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::parse_reduce_motion_flag;
    use std::process::Command;

    pub(super) fn reduce_motion() -> Option<bool> {
        let out = Command::new("defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_reduce_motion_flag(&String::from_utf8_lossy(&out.stdout))
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::parse_enable_animations;
    use std::process::Command;

    pub(super) fn reduce_motion() -> Option<bool> {
        let out = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        parse_enable_animations(&String::from_utf8_lossy(&out.stdout)).map(|enabled| !enabled)
    }
}
