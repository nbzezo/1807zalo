//! Page model and Ctrl+1..6 page shortcuts (P9b, U8 first slice). Pure logic only.

use zalo_rust::gui::navigation::{
    current_page, page_for_digit, thread_steps_allowed, Page, PageFlags, CHEAT_SHEET,
    EXISTING_SHORTCUTS, NAVIGATION_SHORTCUTS, PAGE_SHORTCUT,
};

fn flags(tasks: bool, notes: bool, feed: bool, contacts: bool, cloud: bool) -> PageFlags {
    PageFlags {
        tasks,
        notes,
        feed,
        contacts,
        cloud,
    }
}

#[test]
fn current_page_follows_the_existing_priority() {
    assert_eq!(current_page(PageFlags::default()), Page::Messages);
    assert_eq!(
        current_page(flags(false, false, false, false, true)),
        Page::Cloud
    );
    assert_eq!(
        current_page(flags(false, false, false, true, true)),
        Page::Contacts
    );
    assert_eq!(
        current_page(flags(false, false, true, true, true)),
        Page::Feed
    );
    assert_eq!(
        current_page(flags(false, true, true, true, true)),
        Page::Notes
    );
    assert_eq!(
        current_page(flags(true, true, true, true, true)),
        Page::Tasks
    );
}

#[test]
fn digits_map_to_fixed_pages() {
    assert_eq!(page_for_digit(1, true), Some(Page::Messages));
    assert_eq!(page_for_digit(2, true), Some(Page::Cloud));
    assert_eq!(page_for_digit(3, true), Some(Page::Contacts));
    assert_eq!(page_for_digit(4, true), Some(Page::Feed));
    assert_eq!(page_for_digit(5, true), Some(Page::Notes));
    assert_eq!(page_for_digit(6, true), Some(Page::Tasks));
    assert_eq!(page_for_digit(0, true), None);
    assert_eq!(page_for_digit(7, true), None);
}

#[test]
fn feed_digit_does_nothing_when_feed_is_off_and_others_do_not_shift() {
    assert_eq!(page_for_digit(4, false), None);
    assert_eq!(page_for_digit(5, false), Some(Page::Notes));
    assert_eq!(page_for_digit(6, false), Some(Page::Tasks));
}

#[test]
fn thread_steps_skip_only_the_tasks_page() {
    for p in [
        Page::Messages,
        Page::Cloud,
        Page::Contacts,
        Page::Feed,
        Page::Notes,
    ] {
        assert!(thread_steps_allowed(p), "{p:?}");
    }
    assert!(!thread_steps_allowed(Page::Tasks));
}

#[test]
fn page_shortcut_is_new_and_listed() {
    assert_eq!(PAGE_SHORTCUT.keys, "Ctrl+1 … Ctrl+6");
    assert!(!EXISTING_SHORTCUTS.iter().any(|k| k.starts_with("Ctrl+1")));
    assert!(!NAVIGATION_SHORTCUTS
        .iter()
        .any(|s| s.keys == PAGE_SHORTCUT.keys));
    assert!(CHEAT_SHEET.contains(&PAGE_SHORTCUT));
    assert!(PAGE_SHORTCUT.action.contains("Công việc"));
}

/// Source pins: shortcuts no longer stop on the Tasks page, and Cloud is found by id.
#[test]
fn workspace_wiring() {
    let src = std::fs::read_to_string("src/gui/workspace.rs")
        .expect("read workspace.rs")
        .replace("\r\n", "\n");
    let start = src.find("fn handle_navigation_shortcuts(").expect("fn");
    let body: String = src[start..].chars().take(4000).collect();
    assert!(!body.contains("if self.tasks_ui.open { return; }"));
    assert!(body.contains("page_for_digit"));
    assert!(body.contains("digits_allowed && !i.modifiers.alt"));
    assert!(body.contains("self.shortcut_sheet_owns_task_keys(ctx);"));
    let start = src.find("fn nav_open_cloud(").expect("fn");
    let body: String = src[start..].chars().take(900).collect();
    assert!(body.contains(".cloud_thread_index()"));
    assert!(!body.contains("t.name.contains(\"Cloud của tôi\")"));
    let start = src.find("fn cloud_thread_index(").expect("fn");
    let body: String = src[start..].chars().take(600).collect();
    assert!(body.contains("t.id == self.acct.profile.send2me_id"));
    let start = src.find("fn current_page(&self)").expect("fn");
    let body: String = src[start..].chars().take(900).collect();
    assert!(body.contains("is_cloud_thread(t, &self.acct.profile.send2me_id)"));
}
