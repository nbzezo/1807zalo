//! Regression suite for the built-in color tokens (UI/UX plan, wave 1, PR-1): every text/surface
//! pair the palette promises must stay at WCAG 2.1 AA, and the contrast math must be exact.

use zalo_rust::ui_core::tokens::{contrast_ratio, palette, PaletteTokens, Rgb, DARK, LIGHT};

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

#[test]
fn wave4_status_tokens_meet_aa() {
    for dark in [true, false] {
        let t = palette(dark);
        assert_pairs(
            dark,
            AA_TEXT,
            &[
                ("warning_fg", t.warning_fg, "warning_bg", t.warning_bg),
                ("white", [0xFF, 0xFF, 0xFF], "success", t.success),
                ("text_primary", t.text_primary, "bg_popover", t.bg_popover),
                ("text_muted", t.text_muted, "bg_popover", t.bg_popover),
            ],
        );
        assert_pairs(
            dark,
            AA_NON_TEXT,
            &[("warning_border", t.warning_border, "warning_bg", t.warning_bg)],
        );
        assert!(t.scrim[3] > 0x60, "{}: scrim must actually dim the app", mode_name(dark));
    }
}

#[test]
fn label_categories_have_distinct_colors_and_a_fallback() {
    use zalo_rust::ui_core::tokens::fixed::{label_color, LABELS};
    for (i, (_, a)) in LABELS.iter().enumerate() {
        for (_, b) in &LABELS[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert_eq!(label_color("Gia đình"), LABELS[1].1);
    assert_eq!(label_color("nhãn lạ"), LABELS[LABELS.len() - 1].1);
}

#[test]
fn exported_theme_template_lists_every_palette_key() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("theme.json");
    zalo_rust::ui_core::palette::ThemePalette::export_template(path.to_str().expect("utf-8 path")).expect("export");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
    let keys = [
        "bg_app", "bg_sidebar", "bg_chat_canvas", "bg_elevated", "bg_hover", "bg_selected",
        "bg_input", "bg_input_track", "bg_popover", "scrim", "border", "text_primary",
        "text_secondary", "text_muted", "text_on_selected_muted", "primary", "primary_text",
        "primary_hover", "accent_online", "danger", "danger_text", "warning", "warning_bg",
        "warning_border", "warning_fg", "success", "reaction_star", "code_bg", "link_text",
        "bubble_out_bg", "bubble_out_text", "bubble_out_meta", "bubble_out_read", "bubble_in_bg",
        "bubble_in_border", "bubble_in_text", "bubble_in_meta",
    ];
    for mode in ["dark", "light"] {
        let map = doc.get(mode).and_then(|v| v.as_object()).expect("mode map");
        for key in keys {
            let hex = map.get(key).and_then(|v| v.as_str()).unwrap_or_default();
            assert!(
                hex.starts_with('#') && (hex.len() == 7 || hex.len() == 9),
                "{mode}.{key} missing or malformed: {hex:?}"
            );
        }
    }
    assert_eq!(doc["dark"]["scrim"], "#060910B2");
}

/// Text on a custom color is picked by contrast, also when the color is translucent.
#[test]
fn custom_colors_pick_readable_text() {
    use zalo_rust::ui_core::palette::{ThemePalette, WHITE, DARK_INK};
    let mut pal = ThemePalette::light();
    pal.apply_custom_colors(Some("#FFE066"), None, Some("#101820"), Some("#00000010"));
    assert_eq!(pal.primary_fg, DARK_INK);
    assert_eq!(pal.bubble_out_text, [235, 240, 246, 255]);
    assert_eq!(pal.bubble_in_bg, [0, 0, 0, 16]);
    assert_eq!(pal.bubble_in_text, DARK_INK, "judged on the canvas behind the bubble");

    let built_in = ThemePalette::light();
    pal = built_in;
    pal.apply_custom_colors(Some("#0055D4"), Some("đỏ"), Some("#12345600"), Some("#GGGGGG"));
    assert_eq!(pal.primary_fg, WHITE);
    assert_eq!((pal.accent_online, pal.bubble_out_bg, pal.bubble_in_bg), (built_in.accent_online, built_in.bubble_out_bg, built_in.bubble_in_bg), "unreadable and invisible colors are ignored");
}
