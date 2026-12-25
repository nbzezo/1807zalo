//! P4c: the draft badges, stored drafts and reminder list are read on the store writer thread.
//! A draft the user clears while that read is queued must not come back when it lands.

use std::collections::{HashMap, HashSet};

use zalo_rust::store::{DraftEntry, MessageStore};
use zalo_rust::store_reads::{run, StoreRead, StoreReadKind};
use zalo_rust::thread_draft::{apply_loaded_drafts, DraftChangeLog, DraftMaps, LoadedDrafts};

fn entry(tid: &str, text: &str, reply: &str) -> DraftEntry {
    DraftEntry { thread_id: tid.into(), text: text.into(), reply_ref: reply.into(), updated_at: 1 }
}

#[test]
fn the_read_returns_badges_drafts_and_reminders() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.set_draft("t1", "chào", "", 1).unwrap();
    store.set_draft("t2", "", "m9", 1).unwrap();
    store.add_reminder("t1", "m1", 100, "xem lại", 1).unwrap();
    let StoreRead::DraftsReminders { change_mark, drafts, reminders } =
        run(StoreReadKind::DraftsReminders { change_mark: 0 }, &store, "111").unwrap()
    else {
        panic!("wrong read");
    };
    assert_eq!(change_mark, 0, "the mark comes back with the rows");
    let mut threads = drafts.draft_threads.clone();
    threads.sort();
    assert_eq!(threads, ["t1", "t2"]);
    let mut got: Vec<(String, String, String)> = drafts
        .drafts
        .iter()
        .map(|d| (d.thread_id.clone(), d.text.clone(), d.reply_ref.clone()))
        .collect();
    got.sort();
    assert_eq!(
        got,
        [("t1".into(), "chào".into(), String::new()), ("t2".into(), String::new(), "m9".into())]
    );
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].text_preview, "xem lại");
}

#[test]
fn loaded_drafts_fill_only_threads_without_one_in_memory() {
    let mut text = HashMap::from([("t1".to_string(), "đang gõ".to_string())]);
    let mut reply = HashMap::new();
    let mut threads = HashSet::from(["old".to_string()]);
    let log = DraftChangeLog::default();
    let mark = log.mark();
    apply_loaded_drafts(
        &mut DraftMaps { text: &mut text, reply: &mut reply, threads: &mut threads },
        LoadedDrafts {
            draft_threads: vec!["t1".into(), "t2".into()],
            drafts: vec![entry("t1", "bản cũ", ""), entry("t2", "nháp t2", "m2")],
        },
        &log,
        mark,
    );
    assert_eq!(text["t1"], "đang gõ", "text in memory wins");
    assert_eq!(text["t2"], "nháp t2");
    assert_eq!(reply["t2"], "m2");
    assert_eq!(threads, HashSet::from(["t1".to_string(), "t2".to_string()]), "badges follow the store");
}

#[test]
fn a_draft_cleared_after_the_read_was_queued_does_not_come_back() {
    let mut text = HashMap::new();
    let mut reply = HashMap::new();
    let mut threads = HashSet::new();
    let mut log = DraftChangeLog::default();
    log.note_change("before");
    let mark = log.mark();
    log.note_change("t1");
    apply_loaded_drafts(
        &mut DraftMaps { text: &mut text, reply: &mut reply, threads: &mut threads },
        LoadedDrafts {
            draft_threads: vec!["t1".into(), "before".into()],
            drafts: vec![entry("t1", "đã xoá", "m1"), entry("before", "còn", "")],
        },
        &log,
        mark,
    );
    assert!(!text.contains_key("t1"), "the cleared draft stays cleared");
    assert!(!reply.contains_key("t1"));
    assert!(!threads.contains("t1"), "no badge for the cleared draft");
    assert_eq!(text["before"], "còn", "a clear the read already saw does not hide newer rows");
    assert!(threads.contains("before"));
}

#[test]
fn a_draft_saved_after_the_read_was_queued_keeps_its_badge() {
    let mut text = HashMap::from([("t3".to_string(), "mới gõ".to_string())]);
    let mut reply = HashMap::new();
    let mut threads = HashSet::from(["t3".to_string()]);
    let mut log = DraftChangeLog::default();
    let mark = log.mark();
    log.note_change("t3");
    apply_loaded_drafts(
        &mut DraftMaps { text: &mut text, reply: &mut reply, threads: &mut threads },
        LoadedDrafts { draft_threads: vec!["t4".into()], drafts: vec![entry("t4", "x", "")] },
        &log,
        mark,
    );
    assert!(threads.contains("t3"), "the write behind the read still has its badge");
    assert!(threads.contains("t4"));
    assert_eq!(text["t3"], "mới gõ");
}

#[test]
fn draft_and_reminder_refreshes_do_not_open_sqlite_on_the_ui_thread() {
    let read = |rel: &str| {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
            .unwrap()
            .replace("\r\n", "\n")
    };
    let gui = read("src/gui.rs");
    let start = gui.find("    pub(super) fn refresh_draft_reminder_cache(").unwrap();
    let end = start + gui[start..].find("\n    }\n").unwrap();
    let body = &gui[start..end];
    assert!(!body.contains("MessageStore::open"), "{body}");
    assert!(body.contains("StoreReadKind::DraftsReminders"));
    assert!(body.contains("change_log.mark()"));
    let ws = read("src/gui/workspace.rs");
    let start = ws.find("            if let Some(id) = del {").unwrap();
    let block = &ws[start..start + 600];
    assert!(!block.contains("MessageStore::open"), "{block}");
    assert!(block.contains("store_jobs::shared()"));
}

#[test]
fn the_draft_change_log_outlives_account_resets() {
    let read = |rel: &str| {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
            .unwrap()
            .replace("\r\n", "\n")
    };
    let state = read("src/gui/account_state.rs");
    assert!(!state.contains("DraftChangeLog"), "a log inside the account state would restart at 0 on reset");
    let gui = read("src/gui.rs");
    assert!(gui.contains("    draft_change_log: crate::thread_draft::DraftChangeLog,\n"));
}
