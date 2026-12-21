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
    ("GuiEvent::AccountSwitched {\n                uin,", "GuiEvent::MessageSent {", "ResetKind::IdentityChanged"),
    ("fn reset_session_ui_after_logout(&mut self) {", "/// Clear account-scoped state for", "ResetKind::SignedOut"),
    ("pub(crate) fn begin_add_account(&mut self) {", "fn exit_add_account(", "ResetKind::SignedOut"),
];

const LOGOUT_CONFIRM: (&str, &str) = (
    "self.acct.dialogs.logout_confirm_open = false;\n            self.settings_modal_open = false;",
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
/// `(clear as written in a transition, what reset_account_scoped_state runs instead)`: grouped
/// fields are reset by their group's `Default` (P8), the rest by their own call.
const INVENTORIED: [(&str, &str); 14] = [
    ("self.acct.thread_data.threads.clear();", "self.acct.thread_data = account_state::ThreadDataState::default();"),
    ("self.acct.thread_data.unread_counts.clear();", "self.acct.thread_data = account_state::ThreadDataState::default();"),
    ("self.acct.thread_data.notified_msg_ids.clear();", "self.acct.thread_data = account_state::ThreadDataState::default();"),
    ("self.acct.thread_data.history_reached_start.clear();", "self.acct.thread_data = account_state::ThreadDataState::default();"),
    ("self.acct.thread_data.hydrated_threads.clear();", "self.acct.thread_data = account_state::ThreadDataState::default();"),
    ("self.acct.drafts.draft_map.clear();", "self.acct.drafts = account_state::DraftsState::default();"),
    ("self.acct.saved.reminder_items.clear();", "self.acct.saved = account_state::SavedScheduledState::default();"),
    ("self.acct.workspace.group_note_drafts.clear();", "self.acct.workspace = account_state::GroupWorkspaceState::default();"),
    ("self.acct.workspace.group_stats_cache.clear();", "self.acct.workspace = account_state::GroupWorkspaceState::default();"),
    ("self.doc_preview_blobs.clear();", "self.doc_preview_blobs.clear();"),
    ("self.acct.workspace.script_list_cache.clear();", "self.acct.workspace = account_state::GroupWorkspaceState::default();"),
    ("self.acct.saved.saved_items.clear();", "self.acct.saved = account_state::SavedScheduledState::default();"),
    ("self.acct.saved.scheduled_items.clear();", "self.acct.saved = account_state::SavedScheduledState::default();"),
    ("self.acct.composer.input_message.clear();", "self.acct.composer = account_state::ComposerState::default();"),
];

#[test]
fn no_hand_copied_clear_blocks_remain_in_transitions() {
    let gui = read_src("src/gui.rs");
    let modals = read_src("src/gui/modals.rs");
    let mut bodies: Vec<(&str, &str)> =
        TRANSITIONS.iter().map(|(s, e, _)| (*s, section(&gui, s, e))).collect();
    bodies.push((LOGOUT_CONFIRM.0, section(&modals, LOGOUT_CONFIRM.0, LOGOUT_CONFIRM.1)));
    for (name, body) in bodies {
        for (needle, _) in INVENTORIED {
            assert!(!body.contains(needle), "{name}: still clears by hand: {needle}");
        }
    }
    let reset_fn = section(&gui, "fn reset_account_scoped_state(", "\n    }\n");
    for (needle, reset) in INVENTORIED {
        assert!(reset_fn.contains(reset), "reset_account_scoped_state must reset {needle} via {reset}");
    }
}

#[test]
fn reset_closes_account_bound_prompts_toasts_and_search() {
    let gui = read_src("src/gui.rs");
    let reset_fn = section(&gui, "fn reset_account_scoped_state(", "\n    }\n");
    for needle in ["self.clear_toast();", "self.acct.dialogs = account_state::OpenDialogsState::default();"] {
        assert!(reset_fn.contains(needle), "reset_account_scoped_state must run {needle}");
    }
    let state = read_src("src/gui/account_state.rs");
    let dialogs = section(&state, "pub(crate) struct OpenDialogsState {", "\n}");
    for field in ["a11y_live_message:", "wipe_confirm_open:", "logout_confirm_open:", "search_query:"] {
        assert!(dialogs.contains(field), "{field} must be reset with the dialogs group");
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
