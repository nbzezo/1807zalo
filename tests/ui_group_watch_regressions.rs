//! P4c: group keyword watches are written and re-read on the store writer thread.

use zalo_rust::store::MessageStore;
use zalo_rust::store_reads::{run, watch_keyword_to_add, watch_list_lacks, StoreRead, StoreReadKind};

#[test]
fn the_keyword_to_add_is_normalised_and_duplicates_are_refused() {
    let existing = vec!["giá".to_string(), "Hẹn ".to_string()];
    assert_eq!(watch_keyword_to_add(&existing, "  Báo Cáo "), Some("báo cáo".to_string()));
    assert_eq!(watch_keyword_to_add(&existing, "GIÁ"), None, "already watched");
    assert_eq!(watch_keyword_to_add(&existing, "hẹn"), None, "an old unnormalised row counts too");
    assert_eq!(watch_keyword_to_add(&existing, "   "), None);
}

#[test]
fn a_list_read_after_an_add_tells_whether_it_was_saved() {
    let list = vec!["báo cáo".to_string()];
    assert!(!watch_list_lacks(&list, "báo cáo"));
    assert!(watch_list_lacks(&list, "giá"));
}

#[test]
fn the_read_returns_the_watch_list_of_the_thread() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.add_group_watch("g1", "Giá").unwrap();
    store.add_group_watch("g1", "báo cáo").unwrap();
    store.add_group_watch("g2", "khác").unwrap();
    let kind = StoreReadKind::GroupWatch { thread_id: "g1".into(), added: Some("giá".into()) };
    let StoreRead::GroupWatch { thread_id, added, keywords } = run(kind, &store, "111").unwrap() else {
        panic!("wrong read");
    };
    assert_eq!(thread_id, "g1");
    assert_eq!(added.as_deref(), Some("giá"));
    assert_eq!(keywords, ["báo cáo", "giá"]);
}

#[test]
fn watch_edits_do_not_open_sqlite_on_the_ui_thread() {
    let ws = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/gui/workspace.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = ws.find("crate::store_reads::watch_keyword_to_add(&existing, &watch_input)").unwrap();
    let end = start + ws[start..].find("// Tin khớp mới nhất").unwrap();
    let block = &ws[start..end];
    assert!(!block.contains("MessageStore::open"), "{block}");
    assert!(block.contains("StoreReadKind::GroupWatch"));
}
