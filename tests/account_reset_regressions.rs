//! Regression tests for T8: one table decides what each account transition clears, and the GUI
//! transitions go through `reset_account_scoped_state` instead of hand-copied clear blocks.

use zalo_rust::account_reset::{clears, ResetGroup, ResetKind, ALL_GROUPS};

#[test]
fn same_account_refresh_keeps_drafts_composer_and_everything_else() {
    for group in ALL_GROUPS {
        assert!(!clears(ResetKind::SameAccountRefresh, group), "{group:?}");
    }
}

#[test]
fn identity_change_and_sign_out_clear_every_group() {
    for kind in [ResetKind::IdentityChanged, ResetKind::SignedOut] {
        for group in ALL_GROUPS {
            assert!(clears(kind, group), "{kind:?} must clear {group:?}");
        }
    }
}

#[test]
fn local_wipe_clears_local_data_but_keeps_the_signed_in_profile() {
    for group in ALL_GROUPS {
        let want = group != ResetGroup::AccountProfile;
        assert_eq!(clears(ResetKind::LocalDataWiped, group), want, "{group:?}");
    }
}

#[test]
fn drafts_composer_and_dialogs_are_cleared_by_the_three_resetting_kinds() {
    for kind in [ResetKind::IdentityChanged, ResetKind::SignedOut, ResetKind::LocalDataWiped] {
        for group in [ResetGroup::Drafts, ResetGroup::Composer, ResetGroup::OpenDialogs] {
            assert!(clears(kind, group), "{kind:?} must clear {group:?}");
        }
    }
}
