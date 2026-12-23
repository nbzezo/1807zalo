//! Regression: glyph coverage curves the two themes hand to the font atlas.

use eframe::egui;
use egui::epaint::FontColorTransferFunction;
use egui::{Color32, Visuals};

fn alpha_from_coverage(visuals: &Visuals, coverage: u8) -> u8 {
    visuals
        .text_options
        .color_transfer_function
        .to_atlas_color(Color32::from_white_alpha(coverage))
        .a()
}

#[test]
fn light_mode_is_linear() {
    let light = Visuals::light();
    assert_eq!(light.text_options.color_transfer_function, FontColorTransferFunction::Off);
    for coverage in [0, 26, 128, 255] {
        assert_eq!(alpha_from_coverage(&light, coverage), coverage);
    }
}

#[test]
fn dark_mode_lifts_fringe() {
    // 2c - c^2
    let dark = Visuals::dark();
    for (coverage, alpha) in [(0, 0), (26, 49), (128, 192), (255, 255)] {
        assert_eq!(alpha_from_coverage(&dark, coverage), alpha);
    }
}
