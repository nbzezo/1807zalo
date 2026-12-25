//! Typefaces of the interface: the bundled ones and the one the user chose.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU32, Ordering};

use gpui::{font, px, App, SharedString};
use gpui_component::Theme;

use crate::system_font::{chosen_font, ChosenFont, FontFace};

/// Bundled interface typeface; covers every Vietnamese diacritic.
const BE_VIETNAM: &str = "Be Vietnam Pro";
const OPEN_SANS: &str = "Open Sans";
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
        include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf"),
        include_bytes!("../assets/fonts/BeVietnamPro-SemiBold.ttf"),
        include_bytes!("../assets/fonts/OpenSans-Regular.ttf"),
        include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf"),
        include_bytes!("../assets/fonts/lucide.ttf"),
    ];
    cx.text_system().add_fonts(files.into_iter().map(Cow::Borrowed).collect())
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
