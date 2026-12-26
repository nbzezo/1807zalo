//! Regression tests for T2: switching threads (including from a message search hit) must keep
//! the composer draft of the thread being left and load the draft of the target thread.

use std::collections::{HashMap, HashSet};

use zalo_rust::thread_draft::{self, DraftMaps, PersistDraft, SwitchPlan};

#[derive(Default)]
struct Book {
    text: HashMap<String, String>,
    reply: HashMap<String, String>,
    threads: HashSet<String>,
}

impl Book {
    fn maps(&mut self) -> DraftMaps<'_> {
        DraftMaps { text: &mut self.text, reply: &mut self.reply, threads: &mut self.threads }
    }
}

fn switch(
    book: &mut Book,
    ids: &[&str],
    old_tid: &str,
    new_tid: &str,
    composer: &str,
    editing_draft: Option<&str>,
    reply_ref: &str,
) -> Option<SwitchPlan> {
    thread_draft::plan_switch(
        book.maps(),
        ids.iter().copied(),
        old_tid,
        new_tid,
        composer,
        editing_draft.map(str::to_string),
        reply_ref,
    )
}

#[test]
fn leaving_a_with_text_for_b_without_draft_keeps_a_and_clears_composer() {
    let mut book = Book::default();
    let plan = switch(&mut book, &["A", "B"], "A", "B", "đang soạn dở", None, "");
    let Some(SwitchPlan::Switch { index, composer, reply_ref, persist }) = plan else {
        panic!("expected a switch, got {plan:?}");
    };
    assert_eq!(index, 1);
    assert_eq!(composer, "");
    assert_eq!(reply_ref, None);
    assert_eq!(book.text.get("A").map(String::as_str), Some("đang soạn dở"));
    assert!(book.threads.contains("A"));
    assert_eq!(
        persist,
        Some(PersistDraft {
            thread_id: "A".into(),
            text: "đang soạn dở".into(),
            reply_ref: String::new(),
        })
    );
}

#[test]
fn target_with_draft_loads_it_into_composer() {
    let mut book = Book::default();
    book.text.insert("B".into(), "nháp của B".into());
    book.reply.insert("B".into(), "msg-7".into());
    book.threads.insert("B".into());
    let plan = switch(&mut book, &["A", "B"], "A", "B", "", None, "");
    let Some(SwitchPlan::Switch { composer, reply_ref, .. }) = plan else {
        panic!("expected a switch, got {plan:?}");
    };
    assert_eq!(composer, "nháp của B");
    assert_eq!(reply_ref.as_deref(), Some("msg-7"));
    // An empty composer in A removes A's draft entry instead of storing a blank one.
    assert!(!book.text.contains_key("A"));
    assert!(!book.threads.contains("A"));
}

#[test]
fn leaving_while_editing_keeps_the_original_draft_not_the_edit_text() {
    let mut book = Book::default();
    let plan = switch(
        &mut book,
        &["A", "B"],
        "A",
        "B",
        "nội dung đang sửa của tin cũ",
        Some("nháp gốc trước khi sửa"),
        "",
    );
    let Some(SwitchPlan::Switch { composer, persist, .. }) = plan else {
        panic!("expected a switch, got {plan:?}");
    };
    assert_eq!(composer, "");
    assert_eq!(book.text.get("A").map(String::as_str), Some("nháp gốc trước khi sửa"));
    assert_eq!(persist.map(|p| p.text).as_deref(), Some("nháp gốc trước khi sửa"));
}

#[test]
fn reply_only_draft_is_kept() {
    let mut book = Book::default();
    let plan = switch(&mut book, &["A", "B"], "A", "B", "  ", None, "msg-1");
    assert!(matches!(plan, Some(SwitchPlan::Switch { .. })));
    assert!(!book.text.contains_key("A"));
    assert_eq!(book.reply.get("A").map(String::as_str), Some("msg-1"));
    assert!(book.threads.contains("A"));
}

#[test]
fn front_insert_then_switch_saves_draft_for_the_old_thread_id() {
    let mut book = Book::default();
    let mut ids = vec!["A", "B"];
    let selected_index = 0;
    // The caller captures the selected id before inserting at the front.
    let old_tid = ids[selected_index];
    ids.insert(0, "NEW");
    // An index-based lookup of the old thread would now find "NEW".
    assert_eq!(ids[selected_index], "NEW");
    let plan = switch(&mut book, &ids, old_tid, "NEW", "nháp của A", None, "");
    let Some(SwitchPlan::Switch { index, persist, .. }) = plan else {
        panic!("expected a switch, got {plan:?}");
    };
    assert_eq!(index, 0);
    assert_eq!(book.text.get("A").map(String::as_str), Some("nháp của A"));
    assert!(!book.text.contains_key("NEW"));
    assert_eq!(persist.map(|p| p.thread_id).as_deref(), Some("A"));
}

#[test]
fn missing_target_changes_nothing() {
    let mut book = Book::default();
    book.text.insert("A".into(), "cũ".into());
    let plan = switch(&mut book, &["A", "B"], "A", "GONE", "mới gõ", None, "");
    assert_eq!(plan, None);
    assert_eq!(book.text.get("A").map(String::as_str), Some("cũ"));
    assert!(book.reply.is_empty());
    assert!(book.threads.is_empty());
}

#[test]
fn same_thread_only_resolves_the_current_index() {
    let mut book = Book::default();
    let plan = switch(&mut book, &["X", "A"], "A", "A", "giữ nguyên", Some("gốc"), "");
    assert_eq!(plan, Some(SwitchPlan::Same { index: 1 }));
    assert!(book.text.is_empty());
}

#[test]
fn no_previous_thread_skips_saving() {
    let mut book = Book::default();
    let plan = switch(&mut book, &["A"], "", "A", "rác", None, "");
    let Some(SwitchPlan::Switch { persist, .. }) = plan else {
        panic!("expected a switch, got {plan:?}");
    };
    assert_eq!(persist, None);
    assert!(book.text.is_empty());
}

fn read_src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

#[test]
fn search_hit_click_goes_through_the_id_switch() {
    let src = read_src("src/gui/workspace.rs");
    let start = src
        .find("if let Some((hit_tid, q_str)) = clicked_msg_hit")
        .unwrap_or_else(|| panic!("clicked_msg_hit handler must carry the thread id"));
    let block = &src[start..start + 1200];
    let end = block.find("if let Some((idx, tid, is_group)) = clicked_thread").unwrap_or(block.len());
    let block = &block[..end];
    assert!(!block.contains("self.acct.thread_data.selected_thread_index ="), "{block}");
    assert!(block.contains("switch_to_thread_id("), "{block}");
}

#[test]
fn gui_draft_switch_uses_the_pure_module() {
    let src = read_src("src/gui.rs");
    assert!(src.contains("fn switch_to_thread_id(&mut self, old_tid: &str, new_tid: &str)"));
    assert!(src.contains("acct.composer.switch(&mut acct.thread_data, &mut acct.drafts, old_tid, new_tid)"));
    let wrapper_start = src.find("fn switch_thread_with_draft(").unwrap_or(0);
    let wrapper = &src[wrapper_start..wrapper_start + 600];
    assert!(wrapper.contains("self.switch_to_thread_id("), "{wrapper}");
}

#[test]
fn front_insert_sites_switch_by_id() {
    let workspace = read_src("src/gui/workspace.rs");
    let modals = read_src("src/gui/modals.rs");
    for (name, src) in [("workspace.rs", &workspace), ("modals.rs", &modals)] {
        let mut from = 0;
        let mut seen = 0;
        while let Some(pos) = src[from..].find("self.acct.thread_data.threads.insert(") {
            let at = from + pos;
            from = at + 1;
            let args = src[at + "self.acct.thread_data.threads.insert(".len()..].trim_start();
            if !args.starts_with("0,") {
                continue;
            }
            seen += 1;
            let tail: String = src[at..].chars().take(2000).collect();
            assert!(
                !tail.contains("self.acct.thread_data.selected_thread_index = 0;"),
                "{name}: front insert followed by raw index reset:\n{tail}"
            );
        }
        assert!(seen > 0, "{name}: expected at least one front insert site");
    }
}
