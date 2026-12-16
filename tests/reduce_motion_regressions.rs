//! OS "reduce motion" parsing and first-run default (UI/UX plan, wave 3, PR-9). Parsers only;
//! no `gsettings`/`defaults` process and no registry call is made here.

use zalo_rust::system_motion::{
    default_animations_enabled, parse_enable_animations, parse_reduce_motion_flag,
};

#[test]
fn gsettings_booleans_parse_with_or_without_quotes() {
    assert_eq!(parse_enable_animations("true"), Some(true));
    assert_eq!(parse_enable_animations("false\n"), Some(false));
    assert_eq!(parse_enable_animations("'true'"), Some(true));
    assert_eq!(parse_enable_animations("  'false'  "), Some(false));
}

#[test]
fn empty_or_garbage_gsettings_output_is_unknown() {
    assert_eq!(parse_enable_animations(""), None);
    assert_eq!(parse_enable_animations("   \n"), None);
    assert_eq!(parse_enable_animations("No such key “enable-animations”"), None);
    assert_eq!(parse_enable_animations("TRUE-ish"), None);
}

#[test]
fn macos_reduce_motion_flag_parses() {
    assert_eq!(parse_reduce_motion_flag("1\n"), Some(true));
    assert_eq!(parse_reduce_motion_flag("0"), Some(false));
    assert_eq!(parse_reduce_motion_flag(""), None);
    assert_eq!(parse_reduce_motion_flag("The domain/default pair does not exist"), None);
}

#[test]
fn first_run_default_follows_the_os_and_keeps_animations_when_unknown() {
    assert!(!default_animations_enabled(Some(true)));
    assert!(default_animations_enabled(Some(false)));
    assert!(default_animations_enabled(None));
}
