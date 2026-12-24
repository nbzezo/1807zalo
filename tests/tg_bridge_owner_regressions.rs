//! The Telegram bridge never runs open to everyone: a missing or mistyped owner is an error.

use zalo_rust::tg_bridge::{owner_allows, parse_owner};

#[test]
fn a_real_run_needs_a_valid_owner() {
    assert_eq!(parse_owner(Some(" 42 "), false).unwrap(), 42);
    for raw in [None, Some(""), Some("0"), Some("-5"), Some("42x"), Some("--media")] {
        assert!(parse_owner(raw, false).is_err(), "{raw:?}");
    }
}

#[test]
fn a_dry_run_may_omit_the_owner_but_not_mistype_it() {
    assert_eq!(parse_owner(None, true).unwrap(), 0);
    assert!(parse_owner(Some("42x"), true).is_err());
}

#[test]
fn only_the_owner_is_obeyed() {
    assert!(owner_allows(42, Some(42), false));
    assert!(!owner_allows(42, Some(7), false));
    assert!(!owner_allows(42, None, false));
    assert!(!owner_allows(42, Some(7), true));
    assert!(!owner_allows(0, Some(7), false));
    assert!(!owner_allows(0, None, false));
    assert!(owner_allows(0, Some(7), true));
}
