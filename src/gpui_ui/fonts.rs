//! Typefaces of the interface: the bundled ones and the one the user chose.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

use gpui::{font, px, App, SharedString};
use gpui_component::Theme;

use crate::system_font::{chosen_font, ChosenFont, FontFace};

/// Bundled interface typeface; covers every Vietnamese diacritic.
const BE_VIETNAM: &str = "Be Vietnam Pro";
const OPEN_SANS: &str = "Open Sans";
/// The regular face of [`BE_VIETNAM`].
const REGULAR: &[u8] = include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf");
/// Icon font behind [`crate::ui_core::lucide`].
pub const ICONS: &str = "lucide";

/// Bits of [`line_ratio`]; starts with the one of [`BE_VIETNAM`].
static LINE: AtomicU32 = AtomicU32::new(1.265_f32.to_bits());

/// Height of a line of interface text relative to its size (ascent plus descent of the typeface),
/// the row height of text without an explicit line height.
pub fn line_ratio() -> f32 {
    f32::from_bits(LINE.load(Ordering::Relaxed))
}

pub fn load(cx: &App) -> anyhow::Result<()> {
    let files: [&'static [u8]; 5] = [
        REGULAR,
        include_bytes!("../assets/fonts/BeVietnamPro-SemiBold.ttf"),
        include_bytes!("../assets/fonts/OpenSans-Regular.ttf"),
        include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf"),
        include_bytes!("../assets/fonts/lucide.ttf"),
    ];
    let emoji = emoji_font().map(|font| font.file.as_slice());
    let files = files.into_iter().chain(emoji).map(Cow::Borrowed);
    cx.text_system().add_fonts(files.chain(last_resort().map(Cow::Owned)).collect())
}

/// The interface font under the name that GPUI asks for first when a font is missing. GPUI knows
/// only fonts of the system there, and ends the app on a Linux machine that has none of them.
fn last_resort() -> Option<Vec<u8>> {
    let needed = !cfg!(any(target_os = "windows", target_os = "macos"));
    needed.then(|| crate::system_font::renamed(REGULAR, 0, "Lilex")).flatten()
}

/// Color emoji font of a Linux desktop, changed so that GPUI takes it.
struct EmojiFont {
    family: SharedString,
    file: Vec<u8>,
}

fn emoji_font() -> Option<&'static EmojiFont> {
    static FONT: OnceLock<Option<EmojiFont>> = OnceLock::new();
    FONT.get_or_init(find_emoji_font).as_ref()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn find_emoji_font() -> Option<EmojiFont> {
    None
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn find_emoji_font() -> Option<EmojiFont> {
    let file = std::fs::read(crate::system_font::emoji_font_file()?).ok()?;
    let file = crate::system_font::emoji_font_by_name(&file, 0)?;
    Some(EmojiFont { family: family_name(&file, 0)?.into(), file })
}

/// Font that emoji are asked from by name. `None` leaves the choice to the text system.
pub fn emoji() -> Option<SharedString> {
    if cfg!(target_os = "windows") {
        Some("Segoe UI Emoji".into())
    } else if cfg!(target_os = "macos") {
        Some("Apple Color Emoji".into())
    } else {
        emoji_font().map(|font| font.family.clone())
    }
}

/// Show the interface in the font behind a stored font choice.
pub fn choose(choice: &str, cx: &mut App) {
    let family = match chosen_font(choice) {
        ChosenFont::BeVietnam => None,
        ChosenFont::OpenSans => Some(OPEN_SANS.into()),
        ChosenFont::Files { regular, semibold } => installed_family(&regular, semibold.as_ref(), cx),
    };
    let family = family.unwrap_or_else(|| BE_VIETNAM.into());
    let text = cx.text_system();
    let id = text.resolve_font(&font(family.clone()));
    let line = (text.ascent(id, px(1.0)) + text.descent(id, px(1.0)).abs()).as_f32();
    if (0.8..=2.5).contains(&line) {
        LINE.store(line.to_bits(), Ordering::Relaxed);
    }
    Theme::global_mut(cx).font_family = family;
    cx.refresh_windows();
}

/// Family name of `regular`, after registering its files if the system does not list it.
fn installed_family(regular: &FontFace, semibold: Option<&FontFace>, cx: &App) -> Option<SharedString> {
    let bytes = std::fs::read(&regular.path).ok()?;
    let family = family_name(&bytes, regular.index)?;
    let text = cx.text_system();
    if !text.all_font_names().contains(&family) {
        let semibold = semibold.and_then(|face| std::fs::read(&face.path).ok());
        let files = std::iter::once(bytes).chain(semibold).map(Cow::Owned).collect();
        if let Err(e) = text.add_fonts(files) {
            crate::logger::log_error("gpui::fonts", &format!("cannot load the chosen font: {e:#}"));
            return None;
        }
    }
    Some(family.into())
}

/// The name a font file lists its family under; the typographic family when it has one.
fn family_name(font: &[u8], index: u32) -> Option<String> {
    let face = ttf_parser::Face::parse(font, index).ok()?;
    let named = |id| {
        let names = face.names().into_iter().filter(move |name| name.name_id == id && name.is_unicode());
        names.filter_map(|name| name.to_string()).next()
    };
    named(ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| named(ttf_parser::name_id::FAMILY))
}
