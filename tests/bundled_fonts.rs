//! The fonts that come with the app work with the text system of every desktop.

const FONTS: [(&str, &[u8]); 5] = [
    ("Be Vietnam Pro", include_bytes!("../src/assets/fonts/BeVietnamPro-Regular.ttf")),
    ("Be Vietnam Pro SemiBold", include_bytes!("../src/assets/fonts/BeVietnamPro-SemiBold.ttf")),
    ("Open Sans", include_bytes!("../src/assets/fonts/OpenSans-Regular.ttf")),
    ("Open Sans SemiBold", include_bytes!("../src/assets/fonts/OpenSans-SemiBold.ttf")),
    ("lucide", include_bytes!("../src/assets/fonts/lucide.ttf")),
];

/// On Windows, GPUI derives the tab stops of a line from the space of its first font, or from the
/// missing glyph when there is no space. DirectWrite turns down a width of zero, and the whole line
/// stays empty: that is how every icon was invisible there.
#[test]
fn every_font_has_a_width_for_the_space() {
    for (name, file) in FONTS {
        let face = ttf_parser::Face::parse(file, 0).unwrap();
        let space = face.glyph_index(' ').unwrap_or(ttf_parser::GlyphId(0));
        assert!(face.glyph_hor_advance(space).is_some_and(|width| width > 0), "{name}");
    }
}

/// The same with the real text system of Windows; the window tests use one that draws nothing.
#[cfg(all(windows, feature = "ui-gpui"))]
#[test]
fn windows_lays_out_the_icons() {
    use gpui::{font, px, FontRun, Platform};
    use zalo_rust::ui_core::lucide;

    let platform = gpui_platform_windows::WindowsPlatform::new(false).unwrap();
    let text = platform.text_system();
    text.add_fonts(FONTS.map(|(_, file)| file.into()).into()).unwrap();
    let id = text.font_id(&font("lucide")).unwrap();
    for icon in [lucide::SEARCH, lucide::SETTINGS, lucide::CLOUD, lucide::USERS, lucide::SEND, lucide::PACKAGE_CHECK, lucide::HANDSHAKE] {
        let line = text.layout_line(icon, px(16.0), &[FontRun { len: icon.len(), font_id: id }]);
        assert_eq!(line.runs.len(), 1, "{icon:?}");
        assert_eq!(line.runs[0].font_id, id, "{icon:?} comes from another font");
        assert_ne!(line.runs[0].glyphs[0].id, gpui::GlyphId(0), "{icon:?} has no glyph");
        assert!(line.width > px(0.0), "{icon:?}");
    }
}
