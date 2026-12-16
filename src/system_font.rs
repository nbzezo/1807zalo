//! Resolve the operating system's UI font files so the GUI can follow the computer's typography.
//!
//! Windows reads the message font face from `SystemParametersInfoW(SPI_GETNONCLIENTMETRICS)`
//! and maps it to a file through the `Fonts` registry key. macOS uses the San Francisco system
//! font. Linux asks GNOME `gsettings` for the interface font and resolves it with `fc-match`.
//! Every step degrades to `None`, so callers keep their bundled fallback font.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Font files backing the operating system's UI font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFontFiles {
    /// Human-readable family name, e.g. `Segoe UI`.
    pub family: String,
    /// Regular weight file.
    pub regular: PathBuf,
    /// Face index inside a `.ttc` collection for the regular file.
    pub regular_index: u32,
    /// Semibold (or bold) companion file, when one exists.
    pub semibold: Option<PathBuf>,
    /// Face index inside a `.ttc` collection for the semibold file.
    pub semibold_index: u32,
}

/// Well-known Windows UI faces and their regular / semibold files under `%WINDIR%\Fonts`.
const KNOWN_WINDOWS_FACES: &[(&str, &str, Option<&str>)] = &[
    ("segoe ui", "segoeui.ttf", Some("seguisb.ttf")),
    ("segoe ui variable", "SegUIVar.ttf", Some("seguisb.ttf")),
    ("tahoma", "tahoma.ttf", Some("tahomabd.ttf")),
    ("microsoft sans serif", "micross.ttf", None),
    ("arial", "arial.ttf", Some("arialbd.ttf")),
    ("calibri", "calibri.ttf", Some("calibrib.ttf")),
    ("verdana", "verdana.ttf", Some("verdanab.ttf")),
    ("malgun gothic", "malgun.ttf", Some("malgunbd.ttf")),
    ("leelawadee ui", "LeelawUI.ttf", Some("LeelaUIb.ttf")),
    ("nirmala ui", "Nirmala.ttf", Some("NirmalaS.ttf")),
];

/// Look up the bundled Windows file names for a well-known UI face (case-insensitive).
pub fn known_windows_font_files(face: &str) -> Option<(&'static str, Option<&'static str>)> {
    let wanted = face.trim().to_lowercase();
    KNOWN_WINDOWS_FACES
        .iter()
        .find(|(name, _, _)| *name == wanted)
        .map(|(_, regular, semibold)| (*regular, *semibold))
}

/// Match a `Fonts` registry value name such as `Segoe UI (TrueType)` or
/// `Microsoft YaHei & Microsoft YaHei UI (TrueType)` against `face`.
///
/// Returns the face index inside the collection when the value names `face` exactly.
pub fn registry_value_face_index(value_name: &str, face: &str) -> Option<u32> {
    let wanted = face.trim();
    if wanted.is_empty() {
        return None;
    }
    let names = match value_name.rfind(" (") {
        Some(pos) if value_name.ends_with(')') => &value_name[..pos],
        _ => value_name,
    };
    names
        .split(" & ")
        .position(|name| name.trim().eq_ignore_ascii_case(wanted))
        .and_then(|idx| u32::try_from(idx).ok())
}

/// Resolve a registry font value (`segoeui.ttf` or an absolute per-user path) against `fonts_dir`.
pub fn resolve_registry_font_path(value: &str, fonts_dir: &Path) -> PathBuf {
    let candidate = PathBuf::from(value.trim());
    if candidate.is_absolute() {
        candidate
    } else {
        fonts_dir.join(candidate)
    }
}

/// Pick the regular and semibold files for `face` from `(value_name, value_data)` registry pairs.
pub fn pick_registry_font_files(
    face: &str,
    entries: &[(String, String)],
    fonts_dir: &Path,
) -> Option<SystemFontFiles> {
    let find = |wanted: &str| {
        entries.iter().find_map(|(name, data)| {
            registry_value_face_index(name, wanted)
                .map(|idx| (resolve_registry_font_path(data, fonts_dir), idx))
        })
    };
    let (regular, regular_index) = find(face)?;
    let semibold = ["Semibold", "SemiBold", "Bold"]
        .iter()
        .find_map(|suffix| find(&format!("{} {suffix}", face.trim())));
    Some(SystemFontFiles {
        family: face.trim().to_string(),
        regular,
        regular_index,
        semibold_index: semibold.as_ref().map_or(0, |(_, idx)| *idx),
        semibold: semibold.map(|(path, _)| path),
    })
}

/// Parse the family out of a GNOME font setting such as `'Cantarell 11'` or `'Ubuntu Bold 10.5'`.
pub fn parse_gsettings_font_family(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('\'').trim_matches('"').trim();
    let family = match trimmed.rsplit_once(' ') {
        Some((head, tail)) if tail.parse::<f32>().is_ok() => head.trim(),
        _ => trimmed,
    };
    if family.is_empty() {
        None
    } else {
        Some(family.to_string())
    }
}

/// Parse `fc-match -f '%{file}'` output into an existing-looking absolute path.
pub fn parse_fc_match_file(raw: &str) -> Option<PathBuf> {
    let line = raw.lines().next()?.trim();
    let path = PathBuf::from(line);
    if path.is_absolute() || line.starts_with('/') {
        Some(path)
    } else {
        None
    }
}

/// Cached system UI font lookup; the probe runs at most once per process.
pub fn system_ui_font() -> Option<&'static SystemFontFiles> {
    static CACHE: OnceLock<Option<SystemFontFiles>> = OnceLock::new();
    CACHE.get_or_init(detect_system_ui_font).as_ref()
}

fn detect_system_ui_font() -> Option<SystemFontFiles> {
    platform::detect().filter(|files| files.regular.is_file())
}

#[cfg(target_os = "windows")]
mod platform {
    use super::{known_windows_font_files, pick_registry_font_files, SystemFontFiles};
    use std::path::PathBuf;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, REG_EXPAND_SZ, REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS,
    };

    fn fonts_dir() -> PathBuf {
        std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
            .join("Fonts")
    }

    fn message_font_face() -> Option<String> {
        let mut metrics: NONCLIENTMETRICSW = unsafe { std::mem::zeroed() };
        let size = u32::try_from(std::mem::size_of::<NONCLIENTMETRICSW>()).ok()?;
        metrics.cbSize = size;
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETNONCLIENTMETRICS,
                size,
                (&mut metrics as *mut NONCLIENTMETRICSW).cast(),
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        let raw = &metrics.lfMessageFont.lfFaceName;
        let len = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
        let face = String::from_utf16_lossy(&raw[..len]).trim().to_string();
        if face.is_empty() {
            None
        } else {
            Some(face)
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_font_registry(root: HKEY, out: &mut Vec<(String, String)>) {
        let sub = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");
        let mut key: HKEY = std::ptr::null_mut();
        if unsafe { RegOpenKeyExW(root, sub.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
            return;
        }
        let mut index = 0u32;
        loop {
            let mut name = [0u16; 512];
            let mut name_len = 512u32;
            let mut data = [0u16; 1024];
            let mut data_len = 2048u32;
            let mut kind = 0u32;
            let status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut kind,
                    data.as_mut_ptr().cast(),
                    &mut data_len,
                )
            };
            if status != 0 {
                break;
            }
            index += 1;
            if kind != REG_SZ && kind != REG_EXPAND_SZ {
                continue;
            }
            let name_end = (name_len as usize).min(name.len());
            let data_units = ((data_len as usize) / 2).min(data.len());
            let data_end = data[..data_units]
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(data_units);
            out.push((
                String::from_utf16_lossy(&name[..name_end]),
                String::from_utf16_lossy(&data[..data_end]),
            ));
        }
        unsafe {
            RegCloseKey(key);
        }
    }

    pub(super) fn detect() -> Option<SystemFontFiles> {
        let face = message_font_face().unwrap_or_else(|| "Segoe UI".to_string());
        let dir = fonts_dir();
        let mut entries = Vec::new();
        read_font_registry(HKEY_CURRENT_USER, &mut entries);
        read_font_registry(HKEY_LOCAL_MACHINE, &mut entries);
        if let Some(files) = pick_registry_font_files(&face, &entries, &dir) {
            if files.regular.is_file() {
                return Some(files);
            }
        }
        let (regular, semibold) = known_windows_font_files(&face)
            .or_else(|| known_windows_font_files("Segoe UI"))?;
        Some(SystemFontFiles {
            family: face,
            regular: dir.join(regular),
            regular_index: 0,
            semibold: semibold.map(|f| dir.join(f)).filter(|p| p.is_file()),
            semibold_index: 0,
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::SystemFontFiles;
    use std::path::PathBuf;

    pub(super) fn detect() -> Option<SystemFontFiles> {
        let candidates = [
            ("SF Pro", "/System/Library/Fonts/SFNS.ttf"),
            ("SF Pro Text", "/System/Library/Fonts/SFNSText.ttf"),
            ("Helvetica Neue", "/System/Library/Fonts/HelveticaNeue.ttc"),
            ("Helvetica", "/System/Library/Fonts/Helvetica.ttc"),
        ];
        candidates
            .iter()
            .map(|(family, path)| (family, PathBuf::from(path)))
            .find(|(_, path)| path.is_file())
            .map(|(family, regular)| SystemFontFiles {
                family: (*family).to_string(),
                regular,
                regular_index: 0,
                semibold: None,
                semibold_index: 0,
            })
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::{parse_fc_match_file, parse_gsettings_font_family, SystemFontFiles};
    use std::path::PathBuf;
    use std::process::Command;

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(cmd).args(args).output().ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8(out.stdout).ok()
    }

    fn fc_match(pattern: &str) -> Option<PathBuf> {
        run("fc-match", &["-f", "%{file}", pattern]).and_then(|raw| parse_fc_match_file(&raw))
    }

    pub(super) fn detect() -> Option<SystemFontFiles> {
        let family = run(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "font-name"],
        )
        .and_then(|raw| parse_gsettings_font_family(&raw))
        .unwrap_or_else(|| "sans-serif".to_string());
        let regular = fc_match(&family)?;
        let semibold = fc_match(&format!("{family}:weight=semibold"))
            .or_else(|| fc_match(&format!("{family}:weight=bold")))
            .filter(|path| *path != regular);
        Some(SystemFontFiles {
            family,
            regular,
            regular_index: 0,
            semibold,
            semibold_index: 0,
        })
    }
}
