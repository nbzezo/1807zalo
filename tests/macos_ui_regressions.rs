//! Regression suite for the macOS-style UI refresh: palette contrast, bubble cluster
//! corners, navigation breakpoints and window-control placement. Pure functions only.

use zalo_rust::gui::bubble_cluster_rounding;
use zalo_rust::ui_core::title_bar::window_controls_on_left_for;
use zalo_rust::ui_core::navigation::{animated_left_nav_width, left_nav_width};

#[test]
fn macos_palettes_keep_aa_text_contrast_in_both_modes() {
    for dark in [false, true] {
        for (pair, ratio) in zalo_rust::ui_core::palette::ThemePalette::built_in_text_contrasts(dark) {
            assert!(
                ratio >= 4.5,
                "{pair} contrast {ratio:.2}:1 below 4.5:1 (dark={dark})"
            );
        }
    }
}

#[test]
fn bubble_corners_tighten_on_the_sender_side_inside_a_cluster() {
    let first_out = bubble_cluster_rounding(true, false);
    assert_eq!((first_out.nw, first_out.ne, first_out.sw, first_out.se), (18, 18, 18, 6));
    let cont_out = bubble_cluster_rounding(true, true);
    assert_eq!((cont_out.ne, cont_out.se), (6, 6));
    assert_eq!((cont_out.nw, cont_out.sw), (18, 18));

    let first_in = bubble_cluster_rounding(false, false);
    assert_eq!((first_in.nw, first_in.ne, first_in.sw, first_in.se), (18, 18, 6, 18));
    let cont_in = bubble_cluster_rounding(false, true);
    assert_eq!((cont_in.nw, cont_in.sw), (6, 6));
}

#[test]
fn labeled_source_list_only_on_wide_windows() {
    assert_eq!(left_nav_width(true, false), 212.0);
    assert_eq!(left_nav_width(false, false), 62.0);
    assert_eq!(left_nav_width(false, true), 52.0);
    // At the 880px breakpoint the wide nav still leaves room for list + chat.
    assert!(880.0 - left_nav_width(true, false) - 200.0 >= 320.0);
}

#[test]
fn collapsible_nav_slides_between_rail_and_source_list() {
    assert_eq!(animated_left_nav_width(0.0, false), 62.0);
    assert_eq!(animated_left_nav_width(1.0, false), 212.0);
    assert_eq!(animated_left_nav_width(0.5, false), 137.0);
    // Out-of-range or non-finite animation values never produce a broken width.
    assert_eq!(animated_left_nav_width(-3.0, false), 62.0);
    assert_eq!(animated_left_nav_width(7.0, false), 212.0);
    assert_eq!(animated_left_nav_width(f32::NAN, false), 212.0);
    let mut prev = 0.0;
    for i in 0..=20 {
        let w = animated_left_nav_width(i as f32 / 20.0, false);
        assert!(w >= prev, "width must grow monotonically during the slide");
        prev = w;
    }
}

#[test]
fn window_controls_follow_platform_with_env_override() {
    assert!(window_controls_on_left_for(true, None));
    assert!(!window_controls_on_left_for(false, None));
    assert!(window_controls_on_left_for(false, Some("mac")));
    assert!(window_controls_on_left_for(false, Some(" MAC ")));
    assert!(!window_controls_on_left_for(true, Some("win")));
    assert!(window_controls_on_left_for(true, Some("other")));
}
