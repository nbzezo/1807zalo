//! Regression tests for T9: the group "LLM đọc ảnh/file" toggle reads and writes its flag in the
//! background through a small state machine instead of opening SQLite every frame.

use zalo_rust::account_manager::AccountStamp;
use zalo_rust::privacy_flag::{display, PrivacyFlagView, PrivacyFlags, SaveOutcome};
use zalo_rust::store::MessageStore;

const TID: &str = "g1000";

fn me() -> AccountStamp {
    AccountStamp::new("1001", 3)
}

#[test]
fn unseen_thread_loads_once_while_visible() {
    let mut flags = PrivacyFlags::default();
    assert_eq!(flags.view(TID), None);
    let seq = flags.observe_visible(TID, 10).expect("first sight starts a read");
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
    assert_eq!(flags.observe_visible(TID, 11), None, "still visible: no second read");
    assert!(flags.on_loaded(&me(), &me(), TID, seq, Ok(true)));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Known(true)));
    assert_eq!(flags.observe_visible(TID, 12), None);
}

#[test]
fn reopening_the_section_reads_again() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(false));
    // Not drawn in frame 2: the section was closed, then reopened in frame 5.
    let again = flags.observe_visible(TID, 5).expect("reopen re-reads to catch MCP/TUI changes");
    assert!(again > seq);
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
}

#[test]
fn stale_sequence_is_ignored() {
    let mut flags = PrivacyFlags::default();
    let old = flags.observe_visible(TID, 1).unwrap();
    let new = flags.observe_visible(TID, 9).unwrap();
    assert!(!flags.on_loaded(&me(), &me(), TID, old, Ok(true)));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
    assert!(flags.on_loaded(&me(), &me(), TID, new, Ok(false)));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Known(false)));
}

#[test]
fn other_account_result_is_ignored() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    let other = AccountStamp::new("2002", 3);
    let older_epoch = AccountStamp::new("1001", 2);
    assert!(!flags.on_loaded(&other, &me(), TID, seq, Ok(true)));
    assert!(!flags.on_loaded(&older_epoch, &me(), TID, seq, Ok(true)));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
}

#[test]
fn read_error_becomes_failed() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    assert!(flags.on_loaded(&me(), &me(), TID, seq, Err(())));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Failed));
    let retry = flags.retry(TID).expect("failed state can be retried");
    assert!(retry > seq);
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
}

#[test]
fn save_success_flips_to_target() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(false));
    let save = flags.start_save(TID, true).expect("known value can be saved");
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Saving { previous: false, target: true }));
    assert_eq!(flags.observe_visible(TID, 2), None, "no read while saving");
    assert_eq!(flags.on_saved(&me(), &me(), TID, save, true), SaveOutcome::Saved);
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Known(true)));
}

#[test]
fn save_failure_reloads_instead_of_assuming_the_target() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(false));
    let save = flags.start_save(TID, true).unwrap();
    let outcome = flags.on_saved(&me(), &me(), TID, save, false);
    let SaveOutcome::Reload(reload) = outcome else {
        panic!("expected a reload, got {outcome:?}");
    };
    assert!(reload > save);
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
    assert_ne!(flags.view(TID), Some(&PrivacyFlagView::Known(true)));
}

#[test]
fn save_only_starts_from_a_known_value() {
    let mut flags = PrivacyFlags::default();
    assert_eq!(flags.start_save(TID, true), None);
    let seq = flags.observe_visible(TID, 1).unwrap();
    assert_eq!(flags.start_save(TID, true), None, "loading");
    flags.on_loaded(&me(), &me(), TID, seq, Err(()));
    assert_eq!(flags.start_save(TID, true), None, "failed");
}

#[test]
fn stale_or_foreign_save_result_is_ignored() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(false));
    let save = flags.start_save(TID, true).unwrap();
    let other = AccountStamp::new("2002", 3);
    assert_eq!(flags.on_saved(&other, &me(), TID, save, true), SaveOutcome::Ignored);
    assert_eq!(flags.on_saved(&me(), &me(), TID, save + 100, true), SaveOutcome::Ignored);
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Saving { previous: false, target: true }));
}

#[test]
fn clear_forgets_everything() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(true));
    flags.clear();
    assert_eq!(flags.view(TID), None);
    assert!(!flags.on_loaded(&me(), &me(), TID, seq, Ok(true)));
}

#[test]
fn display_rules() {
    assert_eq!(display(None), (false, false));
    assert_eq!(display(Some(&PrivacyFlagView::Loading)), (false, false));
    assert_eq!(display(Some(&PrivacyFlagView::Failed)), (false, false));
    assert_eq!(display(Some(&PrivacyFlagView::Known(true))), (true, true));
    assert_eq!(display(Some(&PrivacyFlagView::Known(false))), (false, true));
    assert_eq!(
        display(Some(&PrivacyFlagView::Saving { previous: false, target: true })),
        (false, false)
    );
    assert_eq!(
        display(Some(&PrivacyFlagView::Saving { previous: true, target: false })),
        (true, false)
    );
}

#[test]
fn privacy_flag_defaults_off_and_round_trips_in_sqlite() {
    let mut st = MessageStore::open(":memory:").unwrap();
    assert!(!zalo_rust::thread_script::privacy_allowed(&st, TID));
    st.thread_kv_set(TID, zalo_rust::thread_script::PRIVACY_KEY, "true").unwrap();
    assert!(zalo_rust::thread_script::privacy_allowed(&st, TID));
    st.thread_kv_set(TID, zalo_rust::thread_script::PRIVACY_KEY, "false").unwrap();
    assert!(!zalo_rust::thread_script::privacy_allowed(&st, TID));
}

#[test]
fn workspace_section_no_longer_opens_the_store() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui/workspace.rs"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    let start = src.find("RichText::new(group_workspace::TITLE)").expect("workspace section");
    let end = src[start..].find("// a. Ghi chú").map(|p| start + p).expect("section end");
    let block = &src[start..end];
    assert!(!block.contains("MessageStore::open"), "{block}");
    assert!(block.contains("privacy_flags"), "{block}");
}

#[test]
fn reopening_while_saving_reads_again_after_the_write() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(false));
    let save = flags.start_save(TID, true).unwrap();
    flags.observe_visible(TID, 2);
    // Closed in frame 3, reopened in frame 6 while the write is still running.
    assert_eq!(flags.observe_visible(TID, 6), None);
    let outcome = flags.on_saved(&me(), &me(), TID, save, true);
    let SaveOutcome::Reload(reload) = outcome else {
        panic!("a reopen during the write must trigger a read, got {outcome:?}");
    };
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Loading));
    assert!(flags.on_loaded(&me(), &me(), TID, reload, Ok(false)));
    assert_eq!(flags.view(TID), Some(&PrivacyFlagView::Known(false)));
}

#[test]
fn checked_read_reports_query_errors() {
    let st = MessageStore::open(":memory:").unwrap();
    assert!(!zalo_rust::thread_script::privacy_allowed_checked(&st, TID).unwrap());
    st.conn.execute_batch("DROP TABLE thread_data").unwrap();
    assert!(zalo_rust::thread_script::privacy_allowed_checked(&st, TID).is_err());
    assert!(!zalo_rust::thread_script::privacy_allowed(&st, TID), "enforcement still denies on error");
}

#[test]
fn toggle_never_flips_before_the_write_lands() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gui/workspace.rs"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    let start = src.find("RichText::new(group_workspace::TITLE)").unwrap();
    let block = window(&src, start, 4000);
    assert!(block.contains("committed_checkbox("), "{block}");
    assert!(!block.contains("egui::Checkbox::new("), "{block}");
}

#[test]
fn wipe_waits_for_queued_writes_and_blocks_privacy_writes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap().replace("\r\n", "\n");
    let worker = read("src/app_core/worker.rs");
    let arm = worker.find("WorkerCmd::WipeLocalData => {").expect("wipe arm");
    let body = window(&worker, arm, 1200);
    let flush = body.find("store_jobs::shared().flush(").expect("wipe drains the store writer first");
    let failed = body.find("GuiEvent::LocalDataWipeFailed(").expect("wipe reports a failed drain");
    let cancel = body.find("operation.cancel()").expect("backup cancel inside the wipe");
    assert!(flush < failed && failed < cancel, "drain and abort must come before any wipe side effect");
    let workspace = read("src/gui/workspace.rs");
    assert!(workspace.contains("let clickable = clickable && !self.local_wipe_pending;"));
    let gui = read("src/gui.rs");
    let read_fn = gui.find("fn request_privacy_flag_read(").unwrap();
    assert!(window(&gui, read_fn, 1400).contains("ctx.request_repaint();"));
    let write_fn = gui.find("fn request_privacy_flag_write(").unwrap();
    assert!(window(&gui, write_fn, 1800).contains("ctx.request_repaint();"));
}

#[test]
fn reads_wait_for_the_wipe_and_duplicate_wipes_are_refused() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap().replace("\r\n", "\n");
    let gui = read("src/gui.rs");
    let read_fn = gui.find("fn request_privacy_flag_read(").unwrap();
    let head = window(&gui, read_fn, 300);
    assert!(head.contains("if self.local_wipe_pending {\n            return;"), "{head}");
    let failed = gui.find("GuiEvent::LocalDataWipeFailed(reason) => {").unwrap();
    assert!(window(&gui, failed, 300).contains("self.privacy_flags.drop_pending_reads();"));
    let modals = read("src/gui/modals.rs");
    let send = modals.find("tx.send(WorkerCmd::WipeLocalData)").unwrap();
    let before = window_before(&modals, send, 700);
    for guard in ["self.local_wipe_pending", "self.account_switch_in_flight", "!self.is_logged_in"] {
        assert!(before.contains(&format!("if {guard} {{")), "{guard}: {before}");
    }
}

/// Up to `len` bytes of `s` from `at`, cut back to a char boundary.
fn window(s: &str, at: usize, len: usize) -> &str {
    let mut end = (at + len).min(s.len());
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[at..end]
}

/// Up to `len` bytes of `s` before `at`, cut forward to a char boundary.
fn window_before(s: &str, at: usize, len: usize) -> &str {
    let mut start = at.saturating_sub(len);
    while !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..at]
}

#[test]
fn failed_wipe_keeps_saves_in_flight_and_rereads_deferred_ones() {
    let mut flags = PrivacyFlags::default();
    let seq = flags.observe_visible(TID, 1).unwrap();
    flags.on_loaded(&me(), &me(), TID, seq, Ok(true));
    let save = flags.start_save(TID, false).unwrap();
    // A second group whose read was deferred by the wipe.
    let other = "g2000";
    flags.observe_visible(other, 2).unwrap();
    flags.drop_pending_reads();
    assert_eq!(flags.view(other), None, "deferred read is asked again next frame");
    assert!(matches!(flags.view(TID), Some(PrivacyFlagView::Saving { .. })));
    let outcome = flags.on_saved(&me(), &me(), TID, save, false);
    assert!(matches!(outcome, SaveOutcome::Reload(_)), "a failed revocation is still reported, got {outcome:?}");
}
