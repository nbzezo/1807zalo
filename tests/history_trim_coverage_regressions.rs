//! Leaving a conversation trims its RAM window; "Tải thêm" must read the trimmed rows back.

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::history_coverage::generation;
use zalo_rust::history_sync::{
    HistoryDbRead, HistoryReadDelivery, next_history_cursor_state, plan_history_db_read,
};
use zalo_rust::mem_compact::trim_inactive_threads;
use zalo_rust::store::HistoryCursor;

fn thread(id: &str, count: usize) -> Thread {
    Thread {
        id: id.into(),
        messages: (0..count)
            .map(|i| ChatMessage { id: format!("{i}"), ts: 1_700_000_000_000 + i as i64, ..Default::default() })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn load_more_after_an_inactive_trim_does_not_skip_the_trimmed_rows() {
    let id = "trim-coverage-open";
    // Opened with the 50 startup rows; the window read then delivered the newest 500.
    let state = next_history_cursor_state(HistoryReadDelivery {
        read: HistoryDbRead::Window { limit: 500 },
        have: 50,
        coverage: generation(id),
        read_oldest: Some(HistoryCursor { ts: 1_700_000_000_000, rowid: 1 }),
        reached_start: false,
        walked_oldest: None,
    });
    let mut threads = vec![thread(id, 500)];
    assert_eq!(trim_inactive_threads(&mut threads, None, 80), vec![id.to_string()]);

    let read = plan_history_db_read(true, true, threads[0].messages.len(), generation(id), 0, state.as_ref());
    assert!(!read.is_page(), "a page below the old cursor skips the 420 trimmed rows: {read:?}");
}

#[test]
fn a_trim_that_drops_nothing_keeps_the_cursor_trusted() {
    let id = "trim-coverage-untouched";
    let before = generation(id);
    assert!(trim_inactive_threads(&mut [thread(id, 80)], None, 80).is_empty());
    assert!(trim_inactive_threads(&mut [thread(id, 500)], Some(id), 80).is_empty());
    assert_eq!(generation(id), before);
}
