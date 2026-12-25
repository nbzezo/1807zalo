//! P8: account-scoped GUI state lives in `gui::account_state` groups, and
//! `reset_account_scoped_state` resets each group with one `Default` assignment, so a field added
//! to a group is reset without touching the reset function. Fields whose reset must keep a
//! sequence counter or a capacity stay outside the groups and keep their explicit calls.

use std::collections::BTreeSet;

fn read_src(rel: &str) -> String {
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

/// Field names declared in `struct <name> {` … `}` (one field per line).
fn struct_fields(src: &str, name: &str) -> BTreeSet<String> {
    let body = section(src, &format!("struct {name} {{"), "\n}");
    body.lines()
        .skip(1)
        .filter_map(|line| {
            let t = line.trim();
            if t.starts_with("//") || t.starts_with('#') {
                return None;
            }
            let t = t
                .strip_prefix("pub(crate) ")
                .or_else(|| t.strip_prefix("pub(super) "))
                .or_else(|| t.strip_prefix("pub "))
                .unwrap_or(t);
            let (field, _) = t.split_once(':')?;
            field.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_').then(|| field.to_string())
        })
        .collect()
}

/// `(ResetGroup variant, AccountState field, group struct)`.
const GROUPS: [(&str, &str, &str); 7] = [
    ("ThreadData", "thread_data", "ThreadDataState"),
    ("AccountProfile", "profile", "AccountProfileState"),
    ("Drafts", "drafts", "Drafts"),
    ("Composer", "composer", "ComposerState"),
    ("OpenDialogs", "dialogs", "OpenDialogsState"),
    ("Workspace", "workspace", "GroupWorkspaceState"),
    ("SavedAndScheduled", "saved", "SavedScheduledState"),
];

/// Reset keeps state that `Default` would lose: monotonic sequence counters that tell stale
/// replies from new ones, and cache capacities.
const KEPT_OUTSIDE: [(&str, &str); 6] = [
    ("history_jump", "self.history_jump.cancel();"),
    ("pin_tracker", "self.pin_tracker.clear();"),
    ("privacy_flags", "self.privacy_flags.clear();"),
    ("doc_previews", "self.doc_previews.clear();"),
    ("doc_preview_blobs", "self.doc_preview_blobs.clear();"),
    ("doc_preview_thumbs", "self.doc_preview_thumbs.clear();"),
];

/// The files that declare the groups: the conversations and the composer are shared by the
/// frontends. `ComposerState` is the shared composer with egui's previews.
fn group_src() -> String {
    let composer = read_src("src/app_core/model/composer.rs");
    let named = composer.replace("pub struct Composer<T> {", "pub struct ComposerState {");
    assert_ne!(named, composer, "the composer is declared elsewhere");
    read_src("src/gui/account_state.rs") + &read_src("src/app_core/model/threads.rs") + &named
}

fn reset_fn(gui: &str) -> &str {
    section(gui, "pub(super) fn reset_account_scoped_state", "\n    }\n")
}

fn group_block<'a>(reset: &'a str, variant: &str) -> &'a str {
    section(reset, &format!("if clears(why, ResetGroup::{variant}) {{"), "\n        }")
}

#[test]
fn each_group_is_reset_by_one_default_assignment() {
    let gui = read_src("src/gui.rs");
    let state = group_src();
    let reset = reset_fn(&gui);
    for (variant, field, group) in GROUPS {
        let block = group_block(reset, variant);
        assert!(
            block.contains(&format!("self.acct.{field} = {group}::default();"))
                || block.contains(&format!("self.acct.{field} = account_state::{group}::default();")),
            "{variant}: expected `self.acct.{field} = {group}::default();`"
        );
        for name in struct_fields(&state, group) {
            assert!(
                !block.contains(&format!("self.acct.{field}.{name}")),
                "{variant}: `{name}` is reset field by field; the group Default already resets it"
            );
        }
    }
}

#[test]
fn grouped_fields_are_not_also_top_level_fields() {
    let gui = read_src("src/gui.rs");
    let state = group_src();
    let app = struct_fields(&gui, "ZaloGuiApp");
    assert!(app.contains("acct"), "ZaloGuiApp must own the AccountState as `acct`");
    for (_, _, group) in GROUPS {
        let fields = struct_fields(&state, group);
        assert!(!fields.is_empty(), "{group} has no fields");
        for name in fields {
            assert!(!app.contains(&name), "`{name}` is in {group} and still a ZaloGuiApp field");
        }
    }
}

#[test]
fn counter_and_capacity_fields_keep_their_explicit_reset() {
    let gui = read_src("src/gui.rs");
    let state = group_src();
    let reset = reset_fn(&gui);
    let app = struct_fields(&gui, "ZaloGuiApp");
    for (name, call) in KEPT_OUTSIDE {
        assert!(app.contains(name), "`{name}` must stay a ZaloGuiApp field");
        assert!(reset.contains(call), "reset must keep `{call}`");
        for (_, _, group) in GROUPS {
            assert!(!struct_fields(&state, group).contains(name), "`{name}` must not move into {group}");
        }
    }
}

#[test]
fn non_empty_defaults_match_the_old_reset_values() {
    let state = group_src();
    let workspace = section(&state, "impl Default for GroupWorkspaceState", "\n}\n");
    assert!(workspace.contains("script_trigger_draft: crate::script_panel::DEFAULT_TRIGGER.to_string()"));
}

#[test]
fn startup_values_are_assigned_over_the_defaults() {
    let gui = read_src("src/gui.rs");
    let init = section(&gui, "acct: account_state::AccountState {", "\n            },");
    for needle in ["threads,", "selected_thread_index,", "friend_ids,", "send2me_id,", "scheduled_items:"] {
        assert!(init.contains(needle), "startup must keep `{needle}` over the defaults");
    }
    assert!(init.matches("..Default::default()").count() >= 3);
}

/// P2's write ledger is tied to (uin, epoch): every reset kind drops it, before any group, and it
/// keeps its own `reset()`/`forget_thread()` instead of moving into a group.
#[test]
fn p2_persist_ledger_is_reset_first_for_every_kind_and_stays_outside_the_groups() {
    let gui = read_src("src/gui.rs");
    let state = group_src();
    let reset = reset_fn(&gui);
    let ledger = reset.find("self.persist_ledger.reset();").expect("ledger reset");
    let first_group = reset.find("if clears(why,").expect("group blocks");
    assert!(ledger < first_group, "the ledger is reset unconditionally, before the group blocks");
    assert!(struct_fields(&gui, "ZaloGuiApp").contains("persist_ledger"));
    for (_, _, group) in GROUPS {
        assert!(!struct_fields(&state, group).contains("persist_ledger"), "{group} must not own the ledger");
    }
    assert!(gui.contains("self.persist_ledger.forget_thread(thread_id);"), "deleting local history forgets the thread");
    let ws = read_src("src/gui/workspace.rs");
    assert!(ws.contains("self.persist_ledger.forget_thread(&del_tid);"), "deleting a conversation forgets the thread");
}
