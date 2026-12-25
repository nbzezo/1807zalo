//! Older messages load by themselves when the reader nears the top of the chat.

use zalo_rust::history_sync::{is_local_history_end, AutoOlder, OlderStep, OlderView, OLDER_REACH};

const VIEW: OlderView<'static> = OlderView {
    thread_id: "g1",
    above: 300.0,
    viewport_h: 600.0,
    reading: true,
    more_in_memory: false,
    reached_start: false,
    loading: false,
    have: 150,
};

#[test]
fn nothing_happens_far_from_the_top_or_at_the_newest_message() {
    let mut older = AutoOlder::default();
    assert_eq!(older.step(OlderView { above: 600.0 * OLDER_REACH + 1.0, ..VIEW }), OlderStep::Nothing);
    assert_eq!(older.step(OlderView { reading: false, ..VIEW }), OlderStep::Nothing, "a short chat just opened");
}

#[test]
fn messages_in_memory_are_shown_before_asking_for_more() {
    let mut older = AutoOlder::default();
    assert_eq!(older.step(OlderView { more_in_memory: true, ..VIEW }), OlderStep::Widen);
    assert_eq!(older.step(VIEW), OlderStep::Load);
}

#[test]
fn one_page_is_asked_for_at_a_time() {
    let mut older = AutoOlder::default();
    assert_eq!(older.step(VIEW), OlderStep::Load);
    assert_eq!(older.step(OlderView { loading: true, ..VIEW }), OlderStep::Nothing);
    assert_eq!(older.step(OlderView { have: 250, ..VIEW }), OlderStep::Load, "the page came, still near the top");
}

#[test]
fn a_load_that_brought_nothing_is_not_repeated() {
    let mut older = AutoOlder::default();
    assert_eq!(older.step(VIEW), OlderStep::Load);
    for _ in 0..100 {
        assert_eq!(older.step(VIEW), OlderStep::Nothing);
    }
    assert_eq!(older.step(OlderView { thread_id: "g2", ..VIEW }), OlderStep::Load, "another conversation");
}

#[test]
fn the_beginning_of_the_conversation_ends_the_loading() {
    let mut older = AutoOlder::default();
    assert_eq!(older.step(OlderView { reached_start: true, ..VIEW }), OlderStep::Nothing);
}

#[test]
fn only_a_complete_read_of_a_direct_chat_ends_the_local_history() {
    assert!(is_local_history_end(false, true, true));
    assert!(!is_local_history_end(true, true, true), "the server still has a group's older messages");
    assert!(!is_local_history_end(false, false, true), "a failed load proves nothing");
    assert!(!is_local_history_end(false, true, false), "older rows are still stored");
}
