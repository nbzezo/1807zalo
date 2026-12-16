//! Regression: glyph coverage curves of the vendored egui_glow painter.

use egui_glow::painter::alpha_from_coverage_for;

#[test]
fn light_mode_is_linear() {
    assert_eq!(alpha_from_coverage_for(0.0, true), 0);
    assert_eq!(alpha_from_coverage_for(0.1, true), 26);
    assert_eq!(alpha_from_coverage_for(0.5, true), 128);
    assert_eq!(alpha_from_coverage_for(1.0, true), 255);
}

#[test]
fn dark_mode_lifts_fringe() {
    // 2c - c^2
    assert_eq!(alpha_from_coverage_for(0.0, false), 0);
    assert_eq!(alpha_from_coverage_for(0.1, false), 48);
    assert_eq!(alpha_from_coverage_for(0.5, false), 191);
    assert_eq!(alpha_from_coverage_for(1.0, false), 255);
}

#[test]
fn out_of_range_coverage_is_clamped() {
    for light in [true, false] {
        assert_eq!(alpha_from_coverage_for(f32::NAN, light), 0);
        assert_eq!(alpha_from_coverage_for(-1.0, light), 0);
        assert_eq!(alpha_from_coverage_for(2.0, light), 255);
    }
}
