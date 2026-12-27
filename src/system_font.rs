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

/// One face of a font file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    pub path: PathBuf,
    /// Position inside a `.ttc` collection.
    pub index: u32,
}

/// Typeface behind the font the user chose in the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChosenFont {
    /// Be Vietnam Pro, bundled with the app.
    BeVietnam,
    /// Open Sans, bundled with the app.
    OpenSans,
    Files { regular: FontFace, semibold: Option<FontFace> },
}

/// Files an installed font is looked for in, best first.
fn installed_font_files(choice: &str) -> Option<&'static [&'static str]> {
    match choice {
        "segoe_ui" | "segoe" => Some(&["C:\\Windows\\Fonts\\segoeui.ttf", "/usr/share/fonts/truetype/segoeui.ttf"]),
        "arial" => Some(&[
            "C:\\Windows\\Fonts\\arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]),
        "tahoma" => Some(&["C:\\Windows\\Fonts\\tahoma.ttf", "/System/Library/Fonts/Supplemental/Tahoma.ttf"]),
        _ => None,
    }
}

/// Resolve a stored font choice: a known key, or the path of a font file. A font that is not
/// there falls back to the bundled one.
pub fn chosen_font(choice: &str) -> ChosenFont {
    let key = choice.trim().to_lowercase();
    let face = |path: &Path, index| FontFace { path: path.to_owned(), index };
    let files = match key.as_str() {
        "default" | "" => None,
        "open_sans" => return ChosenFont::OpenSans,
        "system" => system_ui_font().map(|files| ChosenFont::Files {
            regular: face(&files.regular, files.regular_index),
            semibold: files.semibold.as_deref().map(|path| face(path, files.semibold_index)),
        }),
        key => {
            let custom = [choice.trim()];
            let paths = installed_font_files(key).unwrap_or(&custom);
            let found = paths.iter().map(Path::new).find(|path| std::fs::File::open(path).is_ok_and(|file| file.metadata().is_ok_and(|m| m.is_file())));
            found.map(|path| ChosenFont::Files { regular: face(path, 0), semibold: None })
        }
    };
    files.unwrap_or(ChosenFont::BeVietnam)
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

/// Unicode Private Use Area (BMP), where the bundled Lucide icon font lives.
const PRIVATE_USE_AREA: std::ops::RangeInclusive<u32> = 0xE000..=0xF8FF;

/// Rebuild a font face without its Private Use Area mappings.
///
/// Fonts are tried in order and the system UI font comes before the icon font, so a face
/// that ships its own PUA glyphs (Inter's `seven.squared` at U+E145, for example) hides the
/// Lucide icons behind it. Returns a standalone single-face font whose `cmap` keeps every
/// other mapping, or `None` when the face has no PUA mappings (use the original bytes) or
/// cannot be parsed.
pub fn without_private_use_glyphs(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let mut mapping = unicode_mapping(data, index)?;
    let all = mapping.len();
    mapping.retain(|cp, _| !PRIVATE_USE_AREA.contains(cp));
    if mapping.len() == all || mapping.is_empty() {
        return None;
    }
    rebuild_with_cmap(data, index, &mapping)
}

/// Glyph of every code point the face can show.
fn unicode_mapping(data: &[u8], index: u32) -> Option<std::collections::BTreeMap<u32, u16>> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let mut mapping = std::collections::BTreeMap::<u32, u16>::new();
    for subtable in face.tables().cmap?.subtables {
        if !subtable.is_unicode() {
            continue;
        }
        subtable.codepoints(|cp| {
            if let Some(glyph) = subtable.glyph_index(cp).filter(|glyph| glyph.0 != 0) {
                mapping.entry(cp).or_insert(glyph.0);
            }
        });
    }
    Some(mapping)
}

/// The color emoji font in `data`, able to be asked for by name.
///
/// The Linux text system of GPUI turns down a font without the letter "m", which emoji fonts
/// lack. The copy maps "m" to a glyph it has; no text with that letter is given to the font.
/// `None` for a font GPUI cannot draw in color: it knows bitmap glyphs and version 0 of `COLR`.
pub fn emoji_font_by_name(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let face = ttf_parser::RawFace::parse(data, index).ok()?;
    let table = |tag: &[u8; 4]| face.table(ttf_parser::Tag::from_bytes(tag));
    let layers = table(b"COLR").is_some_and(|colr| colr.starts_with(&[0, 0]));
    if !layers && table(b"CBDT").is_none() && table(b"sbix").is_none() {
        return None;
    }
    let mut mapping = unicode_mapping(data, index)?;
    let stand_in = *mapping.values().next()?;
    mapping.entry(u32::from('m')).or_insert(stand_in);
    rebuild_with_cmap(data, index, &mapping)
}

/// File of the color emoji font of a Linux desktop.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn emoji_font_file() -> Option<PathBuf> {
    platform::fc_match("emoji")
}

/// Copy face `index` of `data` into a standalone font whose `cmap` is exactly `mapping`
/// (code point to glyph id). Every other table is copied byte for byte.
pub fn rebuild_with_cmap(
    data: &[u8],
    index: u32,
    mapping: &std::collections::BTreeMap<u32, u16>,
) -> Option<Vec<u8>> {
    with_table(data, index, b"cmap", &build_cmap_format12(mapping))
}

/// Copy face `index` of `data` into a standalone font that is found under the name `family`: its
/// family, full and PostScript name, in Windows Unicode, American English.
pub fn renamed(data: &[u8], index: u32, family: &str) -> Option<Vec<u8>> {
    let text: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let length = u16::try_from(text.len()).ok()?;
    let ids = [1_u16, 4, 6];
    let mut name: Vec<u8> = [0_u16, 3, 6 + 12 * 3].into_iter().flat_map(u16::to_be_bytes).collect();
    for id in ids {
        name.extend([3, 1, 0x409, id, length, 0].into_iter().flat_map(u16::to_be_bytes));
    }
    name.extend(text);
    with_table(data, index, b"name", &name)
}

/// Copy face `index` of `data` with the table `tag` replaced.
fn with_table(data: &[u8], index: u32, tag: &[u8; 4], new: &[u8]) -> Option<Vec<u8>> {
    let raw = ttf_parser::RawFace::parse(data, index).ok()?;
    let replaced = ttf_parser::Tag::from_bytes(tag);
    let cff_tag = ttf_parser::Tag::from_bytes(b"CFF ");
    let mut tables: Vec<(ttf_parser::Tag, &[u8])> = Vec::new();
    let mut is_cff = false;
    for record in raw.table_records {
        if record.tag == cff_tag {
            is_cff = true;
        }
        if record.tag == replaced {
            tables.push((record.tag, new));
            continue;
        }
        let start = record.offset as usize;
        let end = start.checked_add(record.length as usize)?;
        tables.push((record.tag, data.get(start..end)?));
    }
    tables.sort_by_key(|(tag, _)| tag.0);
    Some(write_sfnt(if is_cff { 0x4F54_544F } else { 0x0001_0000 }, &tables))
}

/// `cmap` with a single (3, 10) format-12 subtable covering `mapping`.
fn build_cmap_format12(mapping: &std::collections::BTreeMap<u32, u16>) -> Vec<u8> {
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    for (&cp, &glyph) in mapping {
        let glyph = u32::from(glyph);
        match groups.last_mut() {
            Some((start, end, start_glyph))
                if *end + 1 == cp && *start_glyph + (cp - *start) == glyph =>
            {
                *end = cp;
            }
            _ => groups.push((cp, cp, glyph)),
        }
    }
    let sub_len = 16 + 12 * groups.len();
    let mut out = Vec::with_capacity(12 + sub_len);
    out.extend_from_slice(&0u16.to_be_bytes()); // version
    out.extend_from_slice(&1u16.to_be_bytes()); // numTables
    out.extend_from_slice(&3u16.to_be_bytes()); // platformID: Windows
    out.extend_from_slice(&10u16.to_be_bytes()); // encodingID: Unicode full repertoire
    out.extend_from_slice(&12u32.to_be_bytes()); // subtable offset
    out.extend_from_slice(&12u16.to_be_bytes()); // format
    out.extend_from_slice(&0u16.to_be_bytes()); // reserved
    out.extend_from_slice(&(sub_len as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // language
    out.extend_from_slice(&(groups.len() as u32).to_be_bytes());
    for (start, end, start_glyph) in groups {
        out.extend_from_slice(&start.to_be_bytes());
        out.extend_from_slice(&end.to_be_bytes());
        out.extend_from_slice(&start_glyph.to_be_bytes());
    }
    out
}

/// Serialize an sfnt (offset table, sorted table records, 4-byte aligned table data).
fn write_sfnt(version: u32, tables: &[(ttf_parser::Tag, &[u8])]) -> Vec<u8> {
    let num_tables = tables.len() as u16;
    let mut entry_selector = 0u16;
    while (1u32 << (entry_selector + 1)) <= u32::from(num_tables) {
        entry_selector += 1;
    }
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables * 16 - search_range;
    let header_len = 12 + 16 * tables.len();
    let body_len: usize = tables.iter().map(|(_, d)| (d.len() + 3) & !3).sum();
    let mut out = Vec::with_capacity(header_len + body_len);
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    let mut offset = header_len;
    for (tag, data) in tables {
        out.extend_from_slice(&tag.0.to_be_bytes());
        out.extend_from_slice(&table_checksum(data).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        offset += (data.len() + 3) & !3;
    }
    for (_, data) in tables {
        out.extend_from_slice(data);
        out.resize((out.len() + 3) & !3, 0);
    }
    out
}

fn table_checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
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

    pub(super) fn fc_match(pattern: &str) -> Option<PathBuf> {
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
