use std::time::Instant;
use zalo_rust::chat::Thread;
use zalo_rust::history_sync::{compute_local_db_window, HISTORY_PAGE_ROWS};
use zalo_rust::store::{parse_search_query, MessageStore, StoredMessage, StoredThread};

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
    // The GUI search box goes through `parse_search_query` + `search_messages_advanced`
    // (gui.rs `start_message_search`); `search_messages` is only the MCP path.
    let advanced = parse_search_query("duong nguyen");
    for _ in 0..5 {
        store.messages_for("benchmark", 100).unwrap();
        store.search_messages("duong nguyen", 100).unwrap();
        store.search_messages_advanced(&advanced, 100).unwrap();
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
        let search = started.elapsed().as_micros();
        let started = Instant::now();
        assert_eq!(
            store.search_messages_advanced(&advanced, 100).unwrap().len(),
            100
        );
        eprintln!(
            "run={run},history_us={history},search_us={search},advanced_us={}",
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

const LARGE_THREADS: i64 = 2_000;
const LARGE_MESSAGES: i64 = 200_000;
const LARGE_BASE_TS: i64 = 1_700_000_000_000;

/// 200 000 messages over 2 000 conversations (skewed: thread `k` gets a share that falls with
/// `k`, like a real inbox), with FTS triggers live. Built with plain INSERTs in one transaction.
fn large_store() -> MessageStore {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.conn.execute_batch("BEGIN").unwrap();
    for k in 0..LARGE_THREADS {
        store
            .upsert_thread(&StoredThread {
                thread_id: format!("t{k}"),
                name: format!("Hội thoại {k}"),
                is_group: k % 4 == 0,
                last_ts: LARGE_BASE_TS,
                last_read_msg_id: (7_000_000_000i64 + k).to_string(),
                ..Default::default()
            })
            .unwrap();
    }
    {
        let mut stmt = store
            .conn
            .prepare(
                "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'webchat', ?6, ?7, ?8)",
            )
            .unwrap();
        let words = ["đường", "Nguyễn", "Huệ", "hẹn", "cà phê", "báo cáo", "tuần", "https://example.com/x"];
        for i in 0..LARGE_MESSAGES {
            // Square-root skew: low thread numbers are the busy ones.
            let r = (i * 7919) % LARGE_MESSAGES;
            let k = ((r as f64 / LARGE_MESSAGES as f64).powi(2) * LARGE_THREADS as f64) as i64;
            let w1 = words[(i % 8) as usize];
            let w2 = words[((i / 8) % 8) as usize];
            stmt.execute(rusqlite::params![
                (7_100_000_000i64 + i).to_string(),
                format!("t{k}"),
                format!("u{}", i % 97),
                format!("Người gửi {}", i % 97),
                format!("Tin nhắn {i} {w1} {w2} nội dung thử nghiệm"),
                LARGE_BASE_TS + i * 1000,
                i % 3 == 0,
                format!("{{\"msgId\":\"{}\",\"content\":\"{w1}\"}}", 7_100_000_000i64 + i),
            ])
            .unwrap();
        }
    }
    store.conn.execute_batch("COMMIT").unwrap();
    store
}

fn query_plan(store: &MessageStore, sql: &str) -> Vec<String> {
    let mut stmt = store.conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let n = stmt.parameter_count();
    let params: Vec<rusqlite::types::Value> =
        (0..n).map(|_| rusqlite::types::Value::Text("t1".into())).collect();
    stmt.query_map(rusqlite::params_from_iter(params), |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn median_us(mut f: impl FnMut()) -> u128 {
    f();
    let mut samples: Vec<u128> = (0..7)
        .map(|_| {
            let started = Instant::now();
            f();
            started.elapsed().as_micros()
        })
        .collect();
    samples.sort_unstable();
    samples[samples.len() / 2]
}

/// Query plans of the main read/write statements on a large synthetic profile, and the median
/// time of the public store calls that run them. The SQL below mirrors `src/store.rs`
/// (private statements are copied; keep them in step when the store changes).
#[test]
#[ignore = "Run explicitly to print the large synthetic profile measurements"]
fn large_profile_query_plans_and_timings() {
    let started = Instant::now();
    let mut store = large_store();
    eprintln!("build_us={}", started.elapsed().as_micros());

    let plans: [(&str, String); 9] = [
        (
            "messages_for",
            "SELECT * FROM (SELECT msg_id, ts FROM messages WHERE thread_id = ?1 ORDER BY ts DESC LIMIT 100) ORDER BY ts ASC".into(),
        ),
        (
            "thread_summary_latest",
            "SELECT msg_id, COALESCE(sender_id, ''), COALESCE(sender_name, ''), COALESCE(substr(text, 1, 512), ''), ts, COALESCE(is_outgoing, 0) FROM messages WHERE thread_id = ?1 ORDER BY ts DESC LIMIT 1".into(),
        ),
        (
            "search_fts",
            "SELECT msg_id FROM messages WHERE rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?1) ORDER BY ts DESC LIMIT 100".into(),
        ),
        (
            "search_like_fallback",
            "SELECT msg_id FROM messages WHERE 1 = 1 AND LOWER(text) LIKE LOWER(?) ESCAPE '\\' ORDER BY ts DESC LIMIT 100".into(),
        ),
        (
            "search_in_thread_fts",
            "SELECT msg_id FROM messages WHERE 1 = 1 AND thread_id = ? AND rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?) ORDER BY ts DESC LIMIT 100".into(),
        ),
        (
            "search_from_sender",
            "SELECT msg_id FROM messages WHERE 1 = 1 AND (LOWER(sender_name) LIKE LOWER(?) ESCAPE '\\') ORDER BY ts DESC LIMIT 100".into(),
        ),
        (
            "upsert_lookup_by_id",
            "SELECT msg_id FROM messages WHERE msg_id = ?1 AND thread_id = ?2 LIMIT 1".into(),
        ),
        (
            "threads_without_messages",
            "SELECT thread_id FROM threads WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.thread_id = threads.thread_id)".into(),
        ),
        (
            "list_unread_threads",
            "SELECT t.thread_id, COUNT(m.msg_id), MAX(m.ts) FROM threads t JOIN messages m ON m.thread_id = t.thread_id WHERE t.last_read_msg_id != '' AND COALESCE(m.is_outgoing, 0) = 0 AND (length(m.msg_id) > length(t.last_read_msg_id) OR (length(m.msg_id) = length(t.last_read_msg_id) AND m.msg_id > t.last_read_msg_id)) GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC LIMIT 50".into(),
        ),
    ];
    for (name, sql) in &plans {
        eprintln!("plan[{name}]={}", query_plan(&store, sql).join(" | "));
    }

    let busy = "t0";
    let quiet = format!("t{}", LARGE_THREADS - 1);
    let fts_hit = parse_search_query("nguyen hue");
    let fts_miss = parse_search_query("ung"); // mid-word fragment: FTS misses, LIKE scan runs
    let none = parse_search_query("khongcotunay");
    let from = parse_search_query("from:gửi");
    let in_thread = parse_search_query(&format!("in:{busy} nguyen"));
    let has_link = parse_search_query("has:link");
    let mut timings: Vec<(&str, u128)> = vec![
        ("messages_for_busy_100", median_us(|| { store.messages_for(busy, 100).unwrap(); })),
        ("messages_for_quiet_100", median_us(|| { store.messages_for(&quiet, 100).unwrap(); })),
        ("history_page_busy_300", median_us(|| { store.history_page(busy, None, 300).unwrap(); })),
        ("search_messages_fts", median_us(|| { store.search_messages("nguyen hue", 200).unwrap(); })),
        ("advanced_fts_hit", median_us(|| { store.search_messages_advanced(&fts_hit, 200).unwrap(); })),
        ("advanced_fts_miss_like", median_us(|| { store.search_messages_advanced(&fts_miss, 200).unwrap(); })),
        ("advanced_no_result", median_us(|| { store.search_messages_advanced(&none, 200).unwrap(); })),
        ("advanced_from", median_us(|| { store.search_messages_advanced(&from, 200).unwrap(); })),
        ("advanced_in_thread", median_us(|| { store.search_messages_advanced(&in_thread, 200).unwrap(); })),
        ("advanced_has_link", median_us(|| { store.search_messages_advanced(&has_link, 200).unwrap(); })),
        ("all_threads", median_us(|| { store.all_threads().unwrap(); })),
        ("list_unread_threads_50", median_us(|| { store.list_unread_threads(50).unwrap(); })),
    ];
    let mut threads: Vec<Thread> = (0..LARGE_THREADS)
        .map(|k| Thread { id: format!("t{k}"), is_group: k % 4 == 0, ..Default::default() })
        .collect();
    timings.push((
        "hydrate_thread_summaries_2000",
        median_us(|| { store.hydrate_thread_summaries(&mut threads).unwrap(); }),
    ));

    // Re-upsert of rows that are already stored unchanged (what a full persist batch does to
    // every message it carries): the cost P1 targets.
    let existing: Vec<StoredMessage> = store
        .messages_for(busy, 1_000)
        .unwrap();
    let fts_changes_before: i64 = store.conn.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap();
    let started = Instant::now();
    store.conn.execute_batch("BEGIN").unwrap();
    for m in &existing {
        store.upsert_message(m).unwrap();
    }
    store.conn.execute_batch("COMMIT").unwrap();
    let reupsert_us = started.elapsed().as_micros();
    let fts_changes_after: i64 = store.conn.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap();
    timings.push(("reupsert_unchanged_1000", reupsert_us));
    for (name, us) in &timings {
        eprintln!("time[{name}]_us={us}");
    }
    eprintln!(
        "reupsert_unchanged_rows={},row_changes={}",
        existing.len(),
        fts_changes_after - fts_changes_before
    );
    let page_count: i64 = store.conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
    let page_size: i64 = store.conn.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    let freelist: i64 = store.conn.query_row("PRAGMA freelist_count", [], |r| r.get(0)).unwrap();
    eprintln!("db_bytes={},freelist_pages={freelist}", page_count * page_size);
}

/// Behaviour the baseline relies on: the advanced search used by the GUI finds FTS words,
/// falls back to a substring scan for mid-word fragments, and honours `in:`.
#[test]
fn advanced_search_paths_used_by_the_baseline() {
    let mut store = MessageStore::open(":memory:").unwrap();
    for (i, (tid, text)) in [("a", "Đường Nguyễn Huệ"), ("b", "nguyen hue cafe"), ("a", "khác")]
        .iter()
        .enumerate()
    {
        store
            .upsert_message(&StoredMessage {
                msg_id: format!("{}", 100 + i),
                thread_id: (*tid).into(),
                sender_id: "s".into(),
                sender_name: "Ai".into(),
                text: (*text).into(),
                msg_type: "webchat".into(),
                ts: i as i64,
                is_outgoing: false,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
    let ids = |q: &str| -> Vec<String> {
        store
            .search_messages_advanced(&parse_search_query(q), 10)
            .unwrap()
            .into_iter()
            .map(|m| m.msg_id)
            .collect()
    };
    assert_eq!(ids("duong nguyen"), vec!["100"]);
    assert_eq!(ids("nguyen hue"), vec!["101", "100"]);
    assert_eq!(ids("afe"), vec!["101"]);
    assert_eq!(ids("in:b nguyen"), vec!["101"]);
    assert!(ids("khongco").is_empty());
}
