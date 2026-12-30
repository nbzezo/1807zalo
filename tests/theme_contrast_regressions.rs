//! Regression suite for the built-in color tokens (UI/UX plan, wave 1, PR-1): every text/surface
//! pair the palette promises must stay at WCAG 2.1 AA, and the contrast math must be exact.

use zalo_rust::ui_core::appearance::ThemeStyle;
use zalo_rust::ui_core::tokens::{
    contrast_ratio, fixed, palette, styled, PaletteTokens, Rgb, DARK, DEPTH_DARK, DEPTH_LIGHT, LIGHT,
};

const AA_TEXT: f32 = 4.5;
const AA_NON_TEXT: f32 = 3.0;

/// Every built-in palette by its name.
const PALETTES: [(&str, &PaletteTokens); 4] =
    [("dark", &DARK), ("light", &LIGHT), ("depth_dark", &DEPTH_DARK), ("depth_light", &DEPTH_LIGHT)];

fn assert_pairs(palette: &str, min: f32, pairs: &[(&str, Rgb, &str, Rgb)]) {
    for (fg_name, fg, bg_name, bg) in pairs {
        let ratio = contrast_ratio(*fg, *bg);
        assert!(
            ratio >= min,
            "{}: {fg_name} on {bg_name} is {ratio:.2}:1, needs >= {min}:1",
            palette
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
    let of = |style| [styled(true, style), styled(false, style)];
    assert_eq!(of(ThemeStyle::Classic), [&DARK, &LIGHT]);
    assert_eq!(of(ThemeStyle::Depth), [&DEPTH_DARK, &DEPTH_LIGHT]);
}

/// The backdrop runs behind the navigation and the conversation list.
#[test]
fn text_reads_everywhere_on_the_backdrop_of_the_depth_style() {
    let backdrops = [
        ("depth_dark", &DEPTH_DARK, fixed::DEPTH_DARK_BACKDROP),
        ("depth_light", &DEPTH_LIGHT, fixed::DEPTH_LIGHT_BACKDROP),
    ];
    for (name, t, stops) in backdrops {
        assert_eq!(stops[1], t.bg_app, "{name}: bg_app stands in for the backdrop");
        for stop in stops {
            let inks = [
                ("text_primary", t.text_primary),
                ("text_secondary", t.text_secondary),
                ("text_muted", t.text_muted),
                ("primary_text", t.primary_text),
                ("link_text", t.link_text),
                ("danger_text", t.danger_text),
                ("accent_online", t.accent_online),
                ("warning", t.warning),
            ];
            assert_pairs(name, AA_TEXT, &inks.map(|(ink, color)| (ink, color, "backdrop", stop)));
        }
    }
}

#[test]
fn accent_text_reads_on_every_surface_in_both_modes() {
    for (name, t) in PALETTES {
        assert_pairs(name, AA_TEXT, &accent_text_pairs(t));
    }
}

#[test]
fn secondary_text_on_selected_and_hovered_rows_meets_aa() {
    for (name, t) in PALETTES {
        assert_pairs(name, AA_TEXT, &highlighted_row_pairs(t));
    }
}

#[test]
fn muted_text_meets_aa_on_resting_surfaces() {
    for (name, t) in PALETTES {
        assert_pairs(
            name,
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
    for (name, t) in PALETTES {
        assert_pairs(
            name,
            AA_NON_TEXT,
            &[("primary_hover", t.primary_hover, "bg_input", t.bg_input)],
        );
    }
}

/// The fill alone sets an incoming bubble apart from the conversation behind it.
#[test]
fn incoming_bubbles_have_no_border_and_differ_from_the_canvas() {
    for (name, t) in PALETTES {
        assert_eq!(t.bubble_in_border, t.bubble_in_bg, "{name}");
        assert_ne!(t.bubble_in_bg, t.bg_chat_canvas, "{name}");
    }
}

#[test]
fn what_an_outgoing_bubble_holds_reads_on_it() {
    use zalo_rust::ui_core::palette::ThemePalette;
    let custom = [None, Some("#E8EBFA"), Some("#005FE8")];
    for dark in [true, false] {
        for style in ThemeStyle::ALL {
            for fill in custom {
                let mut pal = ThemePalette::<[u8; 4]>::built_in_styled(dark, style);
                pal.apply_custom_colors(None, None, fill, None);
                let inside = pal.on_outgoing_bubble();
                let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
                let inks = [
                    ("text_primary", inside.text_primary),
                    ("primary_hover", inside.primary_hover),
                    ("link_text", inside.link_text),
                ];
                for (ink, color) in inks {
                    let ratio = contrast_ratio(rgb(color), rgb(pal.bubble_out_bg));
                    assert!(ratio >= AA_TEXT, "{ink}, dark = {dark}, {style:?}, {fill:?}: {ratio:.2}:1");
                }
            }
        }
    }
}

/// The open conversation and the open page are marked in the user's accent, not in the built-in one.
#[test]
fn a_custom_accent_tints_the_selection() {
    use zalo_rust::ui_core::palette::ThemePalette;
    for dark in [true, false] {
        let built_in = ThemePalette::<[u8; 4]>::built_in(dark);
        let mut pal = built_in;
        pal.apply_custom_colors(Some("#D97706"), None, None, None);
        assert_ne!(pal.bg_selected, built_in.bg_selected);
        let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
        for ink in [pal.text_primary, pal.primary_text, pal.text_on_selected_muted] {
            assert!(contrast_ratio(rgb(ink), rgb(pal.bg_selected)) >= AA_TEXT, "dark = {dark}: {ink:?}");
        }
    }
}

/// The user stores one color for both modes; a pale one must not glare in the dark mode.
#[test]
fn a_pale_bubble_color_turns_dark_in_the_dark_mode() {
    use zalo_rust::ui_core::palette::ThemePalette;
    let rgb = |[r, g, b, _]: [u8; 4]| [r, g, b];
    let shown = |dark: bool, style, color| {
        let mut pal = ThemePalette::<[u8; 4]>::built_in_styled(dark, style);
        pal.apply_custom_colors(None, None, Some(color), Some(color));
        pal
    };
    for style in ThemeStyle::ALL {
        let built_in = ThemePalette::<[u8; 4]>::built_in_styled(true, style);
        for grey in ["#FFFFFF", "#E5E7EB"] {
            let pal = shown(true, style, grey);
            assert_eq!((pal.bubble_out_bg, pal.bubble_in_bg), (built_in.bubble_out_bg, built_in.bubble_in_bg), "{grey}");
            assert!(pal.is_out_dark);
        }
        for pale in ["#FFFFFF", "#E5E7EB", "#FFD6E0", "#C8F7DC", "#FFE066", "#B3E5FC"] {
            let pal = shown(true, style, pale);
            for ink in [pal.bubble_in_text, pal.bubble_in_meta, pal.link_text] {
                let ratio = contrast_ratio(rgb(ink), rgb(pal.bubble_in_bg));
                assert!(ratio >= AA_TEXT, "{style:?} {pale} {ink:?}: {ratio:.2}:1");
            }
        }
        let [r, g, b, _] = shown(true, style, "#FFD6E0").bubble_in_bg;
        assert!(r > g && r > b && r < 128, "it keeps its hue");
        assert_eq!(shown(true, style, "#005FE8").bubble_out_bg, [0, 0x5F, 0xE8, 255], "a dark one stays");
        assert_eq!(shown(false, style, "#FFD6E0").bubble_in_bg, [0xFF, 0xD6, 0xE0, 255], "so does the light mode");
    }
}

#[test]
fn accent_fill_is_not_reused_as_text_color() {
    for (name, t) in PALETTES {
        assert_ne!(t.primary_text, t.primary, "{}: primary_text must differ from primary", name);
    }
}

#[test]
fn wave4_status_tokens_meet_aa() {
    for (name, t) in PALETTES {
        assert_pairs(
            name,
            AA_TEXT,
            &[
                ("warning_fg", t.warning_fg, "warning_bg", t.warning_bg),
                ("white", [0xFF, 0xFF, 0xFF], "success", t.success),
                ("text_primary", t.text_primary, "bg_popover", t.bg_popover),
                ("text_muted", t.text_muted, "bg_popover", t.bg_popover),
            ],
        );
        assert_pairs(
            name,
            AA_NON_TEXT,
            &[("warning_border", t.warning_border, "warning_bg", t.warning_bg)],
        );
        assert!(t.scrim[3] > 0x60, "{}: scrim must actually dim the app", name);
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
    for mode in ["dark", "light", "depth_dark", "depth_light"] {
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

/// A `theme.json` made for the classic style must not recolor the depth style.
#[test]
fn a_theme_file_changes_only_the_style_it_names() {
    use zalo_rust::ui_core::palette::ThemePalette;
    let read = |json: &str, dark: bool, style: ThemeStyle| {
        let mut pal = ThemePalette::<[u8; 4]>::built_in_styled(dark, style);
        pal.apply_json_overrides(json, style);
        pal.bg_app
    };
    let built_in = |dark, style| ThemePalette::<[u8; 4]>::built_in_styled(dark, style).bg_app;
    let red = [255, 0, 0, 255];
    let older = r##"{"dark": {"bg_app": "#FF0000"}}"##;
    assert_eq!(read(older, true, ThemeStyle::Classic), red);
    assert_eq!(read(older, false, ThemeStyle::Classic), built_in(false, ThemeStyle::Classic));
    assert_eq!(read(older, true, ThemeStyle::Depth), built_in(true, ThemeStyle::Depth));
    let flat = r##"{"bg_app": "#FF0000"}"##;
    assert_eq!(read(flat, false, ThemeStyle::Classic), red);
    assert_eq!(read(flat, false, ThemeStyle::Depth), built_in(false, ThemeStyle::Depth));
    let depth = r##"{"depth_light": {"bg_app": "#FF0000"}}"##;
    assert_eq!(read(depth, false, ThemeStyle::Depth), red);
    assert_eq!(read(depth, true, ThemeStyle::Depth), built_in(true, ThemeStyle::Depth));
    assert_eq!(read(depth, false, ThemeStyle::Classic), built_in(false, ThemeStyle::Classic));
}
