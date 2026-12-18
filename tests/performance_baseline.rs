use std::time::Instant;
use zalo_rust::chat::Thread;
use zalo_rust::history_sync::{compute_local_db_window, HISTORY_PAGE_ROWS};
use zalo_rust::store::{MessageStore, StoredMessage};

#[test]
#[ignore = "Run explicitly in release mode to measure the synthetic baseline"]
fn history_and_search_baseline() {
    let started = Instant::now();
    let mut store = MessageStore::open(":memory:").unwrap();
    eprintln!("open_empty_us={}", started.elapsed().as_micros());
    store.conn.execute_batch("BEGIN").unwrap();
    for i in 0..10_000 {
        store
            .upsert_message(&StoredMessage {
                msg_id: i.to_string(),
                thread_id: "benchmark".into(),
                sender_id: "synthetic".into(),
                sender_name: "Test".into(),
                text: format!("Tin nhắn thử nghiệm đường Nguyễn Huệ {i}"),
                msg_type: "webchat".into(),
                ts: i,
                is_outgoing: false,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
    store.conn.execute_batch("COMMIT").unwrap();
    for _ in 0..5 {
        store.messages_for("benchmark", 100).unwrap();
        store.search_messages("duong nguyen", 100).unwrap();
    }
    for run in 0..20 {
        let started = Instant::now();
        assert_eq!(store.messages_for("benchmark", 100).unwrap().len(), 100);
        let history = started.elapsed().as_micros();
        let started = Instant::now();
        assert_eq!(
            store.search_messages("duong nguyen", 100).unwrap().len(),
            100
        );
        eprintln!(
            "run={run},history_us={history},search_us={}",
            started.elapsed().as_micros()
        );
    }
}

/// "Tải thêm" with 10 000 messages in RAM: the old path re-reads the newest `have + 300`
/// rows; the keyset path reads only the 300 rows below the cursor. 100 000-row thread.
#[test]
#[ignore = "Run explicitly in release mode to measure the synthetic baseline"]
fn history_load_more_window_vs_cursor_baseline() {
    let store = MessageStore::open(":memory:").unwrap();
    store.conn.execute_batch("BEGIN").unwrap();
    {
        let mut stmt = store
            .conn
            .prepare(
                "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
                 VALUES (?1, ?2, 'synthetic', 'Test', ?3, 'webchat', ?4, 0, '{}')",
            )
            .unwrap();
        for i in 0..100_000i64 {
            let thread = if i % 10 == 9 { "other" } else { "benchmark" };
            stmt.execute(rusqlite::params![
                (7_000_000_000 + i).to_string(),
                thread,
                format!("Tin nhắn thử nghiệm {i}"),
                1_700_000_000_000 + (i / 2) * 1000,
            ])
            .unwrap();
        }
    }
    store.conn.execute_batch("COMMIT").unwrap();
    let have = 10_000;
    let window = compute_local_db_window(have, 0);
    let cursor = store
        .history_page("benchmark", None, have)
        .unwrap()
        .next_cursor
        .unwrap();
    let deep = store
        .history_page("benchmark", None, 85_000)
        .unwrap()
        .next_cursor
        .unwrap();
    let fresh = || Thread {
        id: "benchmark".into(),
        is_group: true,
        ..Default::default()
    };
    for run in 0..5 {
        let started = Instant::now();
        let rows = store.messages_for("benchmark", window).unwrap().len();
        let window_rows_us = started.elapsed().as_micros();
        let started = Instant::now();
        let page_rows = store
            .history_page("benchmark", Some(&cursor), HISTORY_PAGE_ROWS)
            .unwrap()
            .rows
            .len();
        let page_rows_us = started.elapsed().as_micros();
        let started = Instant::now();
        let deep_rows = store
            .history_page("benchmark", Some(&deep), HISTORY_PAGE_ROWS)
            .unwrap()
            .rows
            .len();
        let deep_page_rows_us = started.elapsed().as_micros();
        let mut t = fresh();
        let started = Instant::now();
        store.hydrate_single_thread(&mut t, window).unwrap();
        let window_hydrate_us = started.elapsed().as_micros();
        let mut t = fresh();
        let started = Instant::now();
        store
            .hydrate_history_page(&mut t, Some(&cursor), HISTORY_PAGE_ROWS)
            .unwrap();
        let page_hydrate_us = started.elapsed().as_micros();
        assert_eq!((rows, page_rows, deep_rows), (window, HISTORY_PAGE_ROWS, HISTORY_PAGE_ROWS));
        eprintln!(
            "run={run},window_rows={window},window_rows_us={window_rows_us},page_rows_us={page_rows_us},deep_page_rows_us={deep_page_rows_us},window_hydrate_us={window_hydrate_us},page_hydrate_us={page_hydrate_us}"
        );
    }
}
