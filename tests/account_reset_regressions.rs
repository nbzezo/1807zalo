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

fn read_src(rel: &str) -> String {
    // Normalize line endings: checkouts may use CRLF (Windows) or LF (CI).
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|e| panic!("read {rel}: {e}"))
        .replace("\r\n", "\n")
}

/// Source text from `start` up to the first `end` after it.
fn section<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
    let at = src.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &src[at..];
    let stop = rest[start.len()..].find(end).map(|p| p + start.len()).unwrap_or(rest.len());
    &rest[..stop]
}

const TRANSITIONS: [(&str, &str, &str); 5] = [
    ("GuiEvent::LoginSuccess { name, uin, avatar } => {", "GuiEvent::LoginFailed(", "ResetKind::IdentityChanged"),
    ("GuiEvent::LocalDataWiped => {", "GuiEvent::BackgroundAccountActivity(", "ResetKind::LocalDataWiped"),
    ("GuiEvent::AccountSwitched {\n                    uin,", "GuiEvent::MessageSent {", "ResetKind::IdentityChanged"),
    ("fn reset_session_ui_after_logout(&mut self) {", "/// Clear account-scoped state for", "ResetKind::SignedOut"),
    ("pub(crate) fn begin_add_account(&mut self) {", "fn exit_add_account(", "ResetKind::SignedOut"),
];

const LOGOUT_CONFIRM: (&str, &str) = (
    "self.logout_confirm_open = false;\n            self.settings_modal_open = false;",
    "} else if cancel || !open {",
);

#[test]
fn transitions_call_the_shared_reset() {
    let gui = read_src("src/gui.rs");
    for (start, end, kind) in TRANSITIONS {
        let body = section(&gui, start, end);
        assert!(body.contains("self.reset_account_scoped_state("), "{start} must call the reset");
        assert!(body.contains(kind), "{start} must pass {kind}");
    }
    let modals = read_src("src/gui/modals.rs");
    let confirm = section(&modals, LOGOUT_CONFIRM.0, LOGOUT_CONFIRM.1);
    assert!(confirm.contains("ResetKind::SignedOut"), "logout confirm must call the reset");
}

/// Clears that belong to the inventoried groups; transitions must not repeat them by hand.
const INVENTORIED: [&str; 14] = [
    "self.threads.clear();",
    "self.unread_counts.clear();",
    "self.notified_msg_ids.clear();",
    "self.history_reached_start.clear();",
    "self.hydrated_threads.clear();",
    "self.draft_map.clear();",
    "self.reminder_items.clear();",
    "self.group_note_drafts.clear();",
    "self.group_stats_cache.clear();",
    "self.doc_preview_blobs.clear();",
    "self.script_list_cache.clear();",
    "self.saved_items.clear();",
    "self.scheduled_items.clear();",
    "self.input_message.clear();",
];

#[test]
fn no_hand_copied_clear_blocks_remain_in_transitions() {
    let gui = read_src("src/gui.rs");
    let modals = read_src("src/gui/modals.rs");
    let mut bodies: Vec<(&str, &str)> =
        TRANSITIONS.iter().map(|(s, e, _)| (*s, section(&gui, s, e))).collect();
    bodies.push((LOGOUT_CONFIRM.0, section(&modals, LOGOUT_CONFIRM.0, LOGOUT_CONFIRM.1)));
    for (name, body) in bodies {
        for needle in INVENTORIED {
            assert!(!body.contains(needle), "{name}: still clears by hand: {needle}");
        }
    }
    let reset_fn = section(&gui, "fn reset_account_scoped_state(", "\n    }\n");
    for needle in INVENTORIED {
        assert!(reset_fn.contains(needle), "reset_account_scoped_state must clear {needle}");
    }
}

#[test]
fn reset_closes_account_bound_prompts_toasts_and_search() {
    let gui = read_src("src/gui.rs");
    let reset_fn = section(&gui, "fn reset_account_scoped_state(", "\n    }\n");
    for needle in [
        "self.clear_toast();",
        "self.a11y_live_message = None;",
        "self.wipe_confirm_open = false;",
        "self.logout_confirm_open = false;",
        "self.search_query.clear();",
    ] {
        assert!(reset_fn.contains(needle), "reset_account_scoped_state must run {needle}");
    }
}

#[test]
fn same_account_sign_in_saves_group_notes_before_the_reset() {
    let gui = read_src("src/gui.rs");
    let login = section(&gui, TRANSITIONS[0].0, TRANSITIONS[0].1);
    let branch = section(login, "} else if !self.is_logged_in {", "} else if");
    assert!(branch.contains("self.flush_group_note_pending();"), "{branch}");
    let flush = login.find("} else if !self.is_logged_in {").unwrap_or(0);
    let reset = login.find("self.reset_account_scoped_state(").unwrap_or(0);
    assert!(flush < reset);
}
