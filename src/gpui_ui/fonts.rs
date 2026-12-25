//! Bundled typefaces, registered with GPUI's text system.

use std::borrow::Cow;

use gpui::App;

/// Interface typeface; covers every Vietnamese diacritic.
pub const SANS: &str = "Be Vietnam Pro";
/// Icon font behind [`crate::ui_core::lucide`].
pub const ICONS: &str = "lucide";

/// Height of a line of [`SANS`] relative to its size (ascent plus descent of the font), the row
/// height of text without an explicit line height.
pub const SANS_LINE: f32 = 1.265;

pub fn load(cx: &App) -> anyhow::Result<()> {
    let files: [&'static [u8]; 3] = [
        include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf"),
        include_bytes!("../assets/fonts/BeVietnamPro-SemiBold.ttf"),
        include_bytes!("../assets/fonts/lucide.ttf"),
    ];
    cx.text_system().add_fonts(files.into_iter().map(Cow::Borrowed).collect())
}
