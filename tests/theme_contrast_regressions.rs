//! Regression suite for the built-in color tokens (UI/UX plan, wave 1, PR-1): every text/surface
//! pair the palette promises must stay at WCAG 2.1 AA, and the contrast math must be exact.

use zalo_rust::gui::tokens::{contrast_ratio, palette, PaletteTokens, Rgb, DARK, LIGHT};

const AA_TEXT: f32 = 4.5;
const AA_NON_TEXT: f32 = 3.0;

fn mode_name(dark: bool) -> &'static str {
    if dark {
        "dark"
    } else {
        "light"
    }
}

fn assert_pairs(dark: bool, min: f32, pairs: &[(&str, Rgb, &str, Rgb)]) {
    for (fg_name, fg, bg_name, bg) in pairs {
        let ratio = contrast_ratio(*fg, *bg);
        assert!(
            ratio >= min,
            "{}: {fg_name} on {bg_name} is {ratio:.2}:1, needs >= {min}:1",
            mode_name(dark)
        );
    }
}

fn accent_text_pairs(t: &PaletteTokens) -> Vec<(&'static str, Rgb, &'static str, Rgb)> {
    vec![
        ("primary_text", t.primary_text, "bg_app", t.bg_app),
        ("primary_text", t.primary_text, "bg_sidebar", t.bg_sidebar),
        ("primary_text", t.primary_text, "bg_chat_canvas", t.bg_chat_canvas),
        ("primary_text", t.primary_text, "bg_elevated", t.bg_elevated),
        ("primary_text", t.primary_text, "bg_hover", t.bg_hover),
        ("primary_text", t.primary_text, "bg_selected", t.bg_selected),
        ("primary_text", t.primary_text, "bg_input", t.bg_input),
    ]
}

fn highlighted_row_pairs(t: &PaletteTokens) -> Vec<(&'static str, Rgb, &'static str, Rgb)> {
    vec![
        ("text_on_selected_muted", t.text_on_selected_muted, "bg_selected", t.bg_selected),
        ("text_on_selected_muted", t.text_on_selected_muted, "bg_hover", t.bg_hover),
        ("text_primary", t.text_primary, "bg_selected", t.bg_selected),
        ("text_primary", t.text_primary, "bg_hover", t.bg_hover),
    ]
}

#[test]
fn contrast_ratio_matches_wcag_reference_values() {
    let white = [0xFF, 0xFF, 0xFF];
    let black = [0x00, 0x00, 0x00];
    assert!((contrast_ratio(white, black) - 21.0).abs() < 0.01);
    assert!((contrast_ratio(black, white) - 21.0).abs() < 0.01);
    assert!((contrast_ratio(white, white) - 1.0).abs() < 1e-6);
    assert!((contrast_ratio([0x25, 0x63, 0xEB], [0x25, 0x63, 0xEB]) - 1.0).abs() < 1e-6);
    assert!((contrast_ratio([0x76, 0x76, 0x76], white) - 4.54).abs() < 0.01);
}

#[test]
fn palette_selector_returns_matching_tables() {
    assert_eq!(palette(true), &DARK);
    assert_eq!(palette(false), &LIGHT);
}

#[test]
fn accent_text_reads_on_every_surface_in_both_modes() {
    for dark in [true, false] {
        assert_pairs(dark, AA_TEXT, &accent_text_pairs(palette(dark)));
    }
}

#[test]
fn secondary_text_on_selected_and_hovered_rows_meets_aa() {
    for dark in [true, false] {
        assert_pairs(dark, AA_TEXT, &highlighted_row_pairs(palette(dark)));
    }
}

#[test]
fn muted_text_meets_aa_on_resting_surfaces() {
    for dark in [true, false] {
        let t = palette(dark);
        assert_pairs(
            dark,
            AA_TEXT,
            &[
                ("text_muted", t.text_muted, "bg_app", t.bg_app),
                ("text_muted", t.text_muted, "bg_sidebar", t.bg_sidebar),
                ("text_muted", t.text_muted, "bg_chat_canvas", t.bg_chat_canvas),
                ("bubble_in_meta", t.bubble_in_meta, "bubble_in_bg", t.bubble_in_bg),
                ("bubble_out_meta", t.bubble_out_meta, "bubble_out_bg", t.bubble_out_bg),
                ("primary_fg", t.primary_fg, "primary", t.primary),
            ],
        );
    }
}

#[test]
fn focus_ring_is_visible_on_inputs() {
    for dark in [true, false] {
        let t = palette(dark);
        assert_pairs(
            dark,
            AA_NON_TEXT,
            &[("primary_hover", t.primary_hover, "bg_input", t.bg_input)],
        );
    }
}

#[test]
fn light_incoming_bubble_has_a_visible_edge_on_the_canvas() {
    let t = &LIGHT;
    assert_ne!(t.bubble_in_border, t.bubble_in_bg);
    let ratio = contrast_ratio(t.bubble_in_border, t.bg_chat_canvas);
    assert!(ratio >= 1.5, "light bubble_in_border on canvas is {ratio:.2}:1, needs >= 1.5:1");
}

#[test]
fn accent_fill_is_not_reused_as_text_color() {
    for dark in [true, false] {
        let t = palette(dark);
        assert_ne!(t.primary_text, t.primary, "{}: primary_text must differ from primary", mode_name(dark));
    }
}
