//! The GPUI frontend's colors and sizes against the shared tokens.
#![cfg(feature = "ui-gpui")]

use gpui::{Hsla, Rgba};
use zalo_rust::gpui_ui::theme::{pt, Palette};
use zalo_rust::ui_core::palette::{PaletteColor, ThemePalette};

#[derive(Clone, Copy)]
struct Plain([u8; 4]);

impl PaletteColor for Plain {
    fn from_rgba(color: [u8; 4]) -> Self {
        Self(color)
    }
}

fn bytes(color: Hsla) -> [u8; 4] {
    let Rgba { r, g, b, a } = color.into();
    [r, g, b, a].map(|v| (v * 255.0).round() as u8)
}

#[test]
fn palette_colors_survive_the_conversion() {
    for dark in [true, false] {
        let (gpui, plain) = (Palette::built_in(dark), ThemePalette::<Plain>::built_in(dark));
        for (name, converted, expected) in [
            ("bg_app", gpui.bg_app, plain.bg_app),
            ("bg_elevated", gpui.bg_elevated, plain.bg_elevated),
            ("primary", gpui.primary, plain.primary),
            ("danger", gpui.danger, plain.danger),
            ("border", gpui.border, plain.border),
            ("text_primary", gpui.text_primary, plain.text_primary),
            ("bubble_out_bg", gpui.bubble_out_bg, plain.bubble_out_bg),
            ("scrim", gpui.scrim, plain.scrim),
        ] {
            assert_eq!(bytes(converted), expected.0, "{name}, dark = {dark}");
        }
    }
}

#[test]
fn a_point_is_a_pixel_at_the_default_zoom() {
    assert_eq!(pt(30.0).to_pixels(gpui::px(16.0)), gpui::px(30.0));
    assert_eq!(pt(30.0).to_pixels(gpui::px(32.0)), gpui::px(60.0));
}
