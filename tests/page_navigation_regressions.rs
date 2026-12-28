//! Page model and Ctrl+1..6 page shortcuts (P9b, U8 first slice). Pure logic only.

use zalo_rust::ui_core::navigation::{
    bare_arrow_steps_allowed, page_for_digit, thread_steps_allowed, Page, BARE_ARROW_SHORTCUT, CHEAT_SHEET,
    EXISTING_SHORTCUTS, NAVIGATION_SHORTCUTS, PAGE_SHORTCUT,
};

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

#[test]
fn plain_arrows_step_conversations_only_when_no_text_field_owns_the_keyboard() {
    for page in [Page::Messages, Page::Cloud] {
        assert!(bare_arrow_steps_allowed(page, false, false, false));
        // Composer, rename field or any other focused text field keeps its arrow keys.
        assert!(!bare_arrow_steps_allowed(page, false, true, false));
        // The single-line sidebar search walks its results.
        assert!(bare_arrow_steps_allowed(page, false, true, true));
        // An open overlay or popup owns the keys, even with the search field focused.
        assert!(!bare_arrow_steps_allowed(page, true, false, false));
        assert!(!bare_arrow_steps_allowed(page, true, true, true));
    }
    for page in [Page::Contacts, Page::Feed, Page::Notes, Page::Tasks] {
        assert!(!bare_arrow_steps_allowed(page, false, false, false), "{page:?}");
    }
    assert!(CHEAT_SHEET.contains(&BARE_ARROW_SHORTCUT));
}
