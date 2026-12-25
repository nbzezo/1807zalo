//! Regression tests for N2: `AccountStamp` identifies one account activation, and
//! `active_stamp` reads uin and epoch as one consistent pair.

use zalo_rust::account_manager::{self, AccountStamp};

#[test]
fn stamp_matches_same_uin_and_epoch() {
    let stamp = AccountStamp::new("1001", 7);
    assert_eq!(stamp.uin, "1001");
    assert_eq!(stamp.epoch, 7);
    assert!(stamp.matches("1001", 7));
}

#[test]
fn stamp_rejects_other_uin() {
    assert!(!AccountStamp::new("1001", 7).matches("2002", 7));
}

#[test]
fn stamp_rejects_other_epoch() {
    assert!(!AccountStamp::new("1001", 7).matches("1001", 8));
    assert!(!AccountStamp::new("1001", 7).matches("1001", 6));
}

#[test]
fn stamp_rejects_empty_uin_on_either_side() {
    assert!(!AccountStamp::new("", 7).matches("", 7));
    assert!(!AccountStamp::new("", 7).matches("1001", 7));
    assert!(!AccountStamp::new("1001", 7).matches("", 7));
}

/// The only test in this binary that touches the process-wide active account.
#[test]
fn switching_a_to_b_to_a_invalidates_old_stamps() {
    account_manager::set_active_uin("1001");
    let first_a = account_manager::active_stamp();
    assert_eq!(first_a.uin, "1001");
    assert_eq!(first_a.epoch, account_manager::account_epoch());
    assert!(first_a.matches(&account_manager::active_uin(), account_manager::account_epoch()));

    account_manager::set_active_uin("2002");
    let b = account_manager::active_stamp();
    assert_eq!(b.uin, "2002");
    assert!(b.epoch > first_a.epoch);
    assert!(!first_a.matches(&b.uin, b.epoch));

    account_manager::set_active_uin("1001");
    let second_a = account_manager::active_stamp();
    assert_eq!(second_a.uin, first_a.uin);
    assert!(second_a.epoch > b.epoch);
    assert!(!first_a.matches(&second_a.uin, second_a.epoch), "stale stamp of the same uin matched");
    assert!(second_a.matches(&second_a.uin, second_a.epoch));

    // Signing in again with the same uin keeps the epoch (accepted by design).
    account_manager::set_active_uin("1001");
    assert_eq!(account_manager::active_stamp(), second_a);

    account_manager::set_active_uin("");
    let signed_out = account_manager::active_stamp();
    assert_eq!(signed_out.uin, "");
    assert!(!second_a.matches(&signed_out.uin, signed_out.epoch));
}

#[test]
fn worker_activation_check_goes_through_the_stamp() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app_core/worker.rs"),
    )
    .unwrap();
    let start = src.find("fn session_matches_stamp(").expect("session_matches_stamp exists");
    let body = &src[start..start + 600];
    assert!(body.contains("stamp: &crate::account_manager::AccountStamp"), "{body}");
    assert!(body.contains("crate::account_manager::active_stamp()"), "{body}");
    let old = src.find("fn session_matches_activation(").expect("wrapper kept");
    let wrapper = &src[old..old + 400];
    assert!(wrapper.contains("session_matches_stamp("), "{wrapper}");
}
