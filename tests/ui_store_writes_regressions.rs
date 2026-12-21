//! P4 (second round): the "Đã lưu" writes and the edit-history read leave the UI thread.
//! Writes go through `store_jobs` before the refresh read, so the FIFO writer applies them first.

use zalo_rust::store::MessageStore;
use zalo_rust::store_reads::{run, StoreRead, StoreReadKind};

fn src(path: &str) -> String {
    std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_default()
        .replace("\r\n", "\n")
}

/// Text from `start` up to the first line that is `end` (exclusive).
fn block<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let Some(at) = text.find(start) else { panic!("{start:?} not found") };
    let rest = &text[at..];
    &rest[..rest.find(end).unwrap_or(rest.len())]
}

#[test]
fn edit_history_is_read_for_one_message() {
    let mut st = MessageStore::open(":memory:").unwrap_or_else(|e| panic!("{e}"));
    st.save_message_edit("m1", "t1", "bản đầu", 10).unwrap_or_else(|e| panic!("{e}"));
    st.save_message_edit("m1", "t1", "bản hai", 20).unwrap_or_else(|e| panic!("{e}"));
    st.save_message_edit("m2", "t1", "khác", 30).unwrap_or_else(|e| panic!("{e}"));
    let kind = StoreReadKind::EditHistory { msg_id: "m1".into() };
    match run(kind, &st, "1") {
        Ok(StoreRead::EditHistory { msg_id, rows }) => {
            assert_eq!(msg_id, "m1");
            let texts: Vec<&str> = rows.iter().map(|r| r.old_text.as_str()).collect();
            assert_eq!(texts.len(), 2, "{texts:?}");
            assert!(texts.contains(&"bản đầu") && texts.contains(&"bản hai"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn saved_writes_are_queued_before_the_refresh() {
    let ws = src("src/gui/workspace.rs");
    let star = block(&ws, "// Đồng bộ 2 chiều star = saved (WaveA2).", "self.refresh_saved_items();");
    assert!(!star.contains("MessageStore::open"), "{star}");
    assert!(star.contains("store_jobs::shared().submit("), "{star}");

    let modals = src("src/gui/modals.rs");
    let unsave = block(&modals, "if let Some(mid) = unsave {", "self.refresh_saved_items();");
    assert!(!unsave.contains("MessageStore::open") && unsave.contains("store_jobs::shared().submit("), "{unsave}");
    let note = block(&modals, "if let Some((mid, tid, note, due_at)) = save_note {", "self.refresh_saved_items();");
    assert!(!note.contains("MessageStore::open") && note.contains("store_jobs::shared().submit("), "{note}");
}

#[test]
fn edit_history_opens_without_touching_sqlite() {
    let ws = src("src/gui/workspace.rs");
    let open = block(&ws, "BubbleAction::ShowEditHistory => {", "BubbleAction::RemindMessage => {");
    assert!(!open.contains("MessageStore::open"), "{open}");
    assert!(open.contains("request_store_read(") && open.contains("StoreReadKind::EditHistory"), "{open}");
    assert!(open.contains("edit_history_cache.remove("), "a reopened window waits for fresh rows");
    let modal = src("src/gui/modals.rs");
    assert!(modal.contains("Đang tải lịch sử sửa…"), "the window says it is loading");
}
