//! In-chat search over stored history (wave 4c.3): same matches as the RAM filter, batches
//! that continue without gaps or repeats, merging with RAM, the starred filter through
//! `saved_items`, stale replies, and the first-batch latency at 10 000 messages.

use std::collections::HashSet;

use zalo_rust::chat::{ChatMessage, Thread};
use zalo_rust::in_chat_db_search::{
    hit_in_ram, progress_line, ram_ids, scan, scan_with, InChatDbSearch, SearchKey,
    SEARCH_PAGE_SQL,
};
use zalo_rust::in_chat_filter::filter_indices;
use zalo_rust::store::MessageStore;
use zalo_rust::vn_search::VnQuery;

const BASE_TS: i64 = 1_700_000_000_000;

/// `(msg_id, thread_id, sender_name, text, ts, cli_msg_id)`.
type Row<'a> = (String, &'a str, &'a str, String, i64, &'a str);

fn insert(store: &MessageStore, rows: &[Row<'_>]) {
    store.conn.execute_batch("BEGIN").unwrap();
    {
        let mut stmt = store
            .conn
            .prepare(
                "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json, cli_msg_id)
                 VALUES (?1, ?2, 'u1', ?3, ?4, 'webchat', ?5, 0, '{}', ?6)",
            )
            .unwrap();
        for (id, thread, sender, text, ts, cli) in rows {
            stmt.execute(rusqlite::params![id, thread, sender, text, ts, cli])
                .unwrap();
        }
    }
    store.conn.execute_batch("COMMIT").unwrap();
}

fn row<'a>(i: usize, thread: &'a str, sender: &'a str, text: &str) -> Row<'a> {
    (format!("m{i}"), thread, sender, text.to_string(), BASE_TS + i as i64 * 1000, "")
}

fn hit_ids(hits: &[zalo_rust::in_chat_db_search::StoredHit]) -> Vec<String> {
    hits.iter().map(|h| h.msg_id.clone()).collect()
}

/// RAM messages the way hydration builds them, for comparing with the RAM filter.
fn hydrate_all(store: &MessageStore, thread: &str) -> Thread {
    let mut t = Thread {
        id: thread.into(),
        ..Default::default()
    };
    store.hydrate_history_page(&mut t, None, 1_000_000).unwrap();
    t
}

fn ram_filter_ids(messages: &[ChatMessage], query: &str) -> HashSet<String> {
    filter_indices(messages, &mut VnQuery::new(query), false)
        .into_iter()
        .map(|i| messages[i].id.clone())
        .collect()
}

#[test]
fn substring_123_finds_the_same_three_messages_as_ram() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            row(1, "g1", "Bình", "mã ABC1234 đã gửi"),
            row(2, "g1", "Bình", "số 1234"),
            row(3, "g1", "123", "chào cả nhà"),
            row(4, "g1", "Bình", "không liên quan 12 3"),
            row(5, "g2", "Bình", "ABC1234 ở nhóm khác"),
        ],
    );
    let batch = scan(&store, "g1", "123", false, None).unwrap();
    let got: HashSet<String> = hit_ids(&batch.hits).into_iter().collect();
    assert_eq!(got, ["m1", "m2", "m3"].map(String::from).into_iter().collect());
    assert!(batch.reached_start);
    let ram = hydrate_all(&store, "g1");
    assert_eq!(got, ram_filter_ids(&ram.messages, "123"), "same result as the RAM filter");
}

#[test]
fn matching_follows_the_ram_filter_for_short_folded_and_punctuated_queries() {
    let store = MessageStore::open(":memory:").unwrap();
    let texts = [
        ("Huệ", "Chị Huệ ơi, mai họp nhé!"),
        ("Tuấn", "ok"),
        ("Tuấn", "Đã chuyển 1.500.000đ"),
        ("Lan", "đi đâu đấy?"),
        ("Lan", "Hue city"),
        ("Nguyễn Văn A", "(ghi chú) giá: 20%"),
        ("Bình", "o"),
    ];
    let rows: Vec<Row<'_>> = texts
        .iter()
        .enumerate()
        .map(|(i, (s, t))| row(i, "g1", s, t))
        .collect();
    insert(&store, &rows);
    let ram = hydrate_all(&store, "g1");
    for query in ["o", "ok", "hue", "Huệ", "đ", "dau", "1.500", "20%", "(ghi", "van a", "NGUYỄN", "tuan", "?", "zzz"] {
        let batch = scan(&store, "g1", query, false, None).unwrap();
        let got: HashSet<String> = hit_ids(&batch.hits).into_iter().collect();
        assert_eq!(got, ram_filter_ids(&ram.messages, query), "query {query:?}");
    }
}

#[test]
fn batches_continue_without_gaps_or_repeats() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut rows: Vec<Row<'_>> = (0..5_000)
        .map(|i| row(i, "g1", "A", if i % 7 == 0 { "có từ khoá" } else { "khác" }))
        .collect();
    for i in 0..10 {
        let mut same_ts = row(10_000 + i, "g1", "A", "có từ khoá cùng giờ");
        same_ts.4 = BASE_TS + 2_500 * 1000;
        rows.push(same_ts);
    }
    rows.push(("undated".into(), "g1", "A", "có từ khoá không giờ".into(), 0, ""));
    insert(&store, &rows);

    let mut all = Vec::new();
    let mut from = None;
    let mut calls = 0;
    loop {
        let batch = scan_with(&store, "g1", "từ khoá", false, from, 13, 600).unwrap();
        calls += 1;
        assert!(batch.hits.len() <= 13);
        assert!(
            batch.hits.windows(2).all(|w| w[0].ts >= w[1].ts || w[1].ts == 0),
            "newest first"
        );
        all.extend(hit_ids(&batch.hits));
        if batch.reached_start {
            assert!(batch.next.is_none());
            break;
        }
        from = batch.next;
        assert!(from.is_some());
        assert!(calls < 1_000);
    }
    let unique: HashSet<&String> = all.iter().collect();
    assert_eq!(unique.len(), all.len(), "no hit twice");
    let expected = (0..5_000).filter(|i| i % 7 == 0).count() + 10 + 1;
    assert_eq!(all.len(), expected, "no hit skipped");
}

#[test]
fn the_row_budget_reports_progress_with_a_date() {
    let store = MessageStore::open(":memory:").unwrap();
    let rows: Vec<Row<'_>> = (0..3_000).map(|i| row(i, "g1", "A", "không khớp")).collect();
    insert(&store, &rows);
    let batch = scan_with(&store, "g1", "xyz", false, None, 50, 1_000).unwrap();
    assert!(batch.hits.is_empty());
    assert!(!batch.reached_start);
    assert_eq!(batch.scanned_rows, 1_000);
    assert_eq!(batch.oldest_ts, Some(BASE_TS + 2_000 * 1000));
    let line = progress_line(batch.oldest_ts, batch.reached_start, 7).unwrap();
    assert!(line.starts_with("Đã tìm tới ngày ") && line.ends_with("/2023 — 7 kết quả"), "{line}");
    assert_eq!(progress_line(batch.oldest_ts, true, 7), None);
}

#[test]
fn hits_already_in_ram_are_left_to_the_chat_view() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            row(1, "g1", "A", "từ khoá cũ"),
            row(2, "g1", "A", "từ khoá trong RAM"),
            ("m3".into(), "g1", "A", "từ khoá máy gửi".into(), BASE_TS + 3_000, "cli3"),
            ("out_cli4".into(), "g1", "A", "từ khoá bản chờ".into(), BASE_TS + 4_000, ""),
        ],
    );
    let ram: Vec<ChatMessage> = vec![
        ChatMessage {
            id: "m2".into(),
            text: "từ khoá trong RAM".into(),
            ..Default::default()
        },
        ChatMessage {
            id: "srv3".into(),
            client_message_id: "cli3".into(),
            ..Default::default()
        },
        ChatMessage {
            id: "srv4".into(),
            client_message_id: "cli4".into(),
            ..Default::default()
        },
        ChatMessage {
            id: "pending-send".into(),
            text: "từ khoá đang gửi".into(),
            ..Default::default()
        },
    ];
    let batch = scan(&store, "g1", "từ khoá", false, None).unwrap();
    let ids = ram_ids(&ram);
    let outside: Vec<&str> = batch
        .hits
        .iter()
        .filter(|h| !hit_in_ram(h, &ids))
        .map(|h| h.msg_id.as_str())
        .collect();
    assert_eq!(outside, vec!["m1"]);

    let mut state = InChatDbSearch::default();
    let key = SearchKey::filtering("acc", "g1", " từ khoá ", false);
    assert!(state.observe(key.clone(), 1, 0.0).is_none(), "waits for typing to pause");
    let req = state.observe(key, 1, 1.0).expect("request after the pause");
    assert!(state.accept(&req, Some(batch)));
    let merged_total = filter_indices(&ram, &mut VnQuery::new("từ khoá"), false).len()
        + state.outside_ram(1, &ram).len();
    assert_eq!(merged_total, 3, "two RAM matches (one still sending) + one stored only");
}

#[test]
fn stale_replies_are_dropped() {
    let mut state = InChatDbSearch::default();
    let key_a = SearchKey::filtering("acc", "g1", "abc", false);
    state.observe(key_a.clone(), 1, 0.0);
    let old = state.observe(key_a, 1, 1.0).unwrap();
    let key_b = SearchKey::filtering("acc", "g1", "abcd", false);
    state.observe(key_b.clone(), 1, 1.1);
    let hit = zalo_rust::in_chat_db_search::ScanBatch {
        hits: vec![zalo_rust::in_chat_db_search::StoredHit {
            msg_id: "x".into(),
            cli_msg_id: String::new(),
            sender: String::new(),
            text: "abc".into(),
            ts: BASE_TS,
        }],
        reached_start: true,
        ..Default::default()
    };
    assert!(!state.accept(&old, Some(hit.clone())), "the query changed");
    let new = state.observe(key_b.clone(), 1, 2.0).unwrap();
    assert!(state.observe(key_b.clone(), 1, 3.0).is_none(), "one request per settled query");
    assert!(state.accept(&new, Some(hit.clone())));
    assert!(!state.accept(&new, Some(hit.clone())), "a reply is applied once");
    assert_eq!(state.outside_ram(0, &[]).len(), 1);

    state.observe(key_b, 2, 4.0);
    assert_eq!(state.outside_ram(0, &[]).len(), 0, "account switch clears results");
    assert!(state.observe(None, 2, 5.0).is_none());
    assert!(!state.can_continue());
}

#[test]
fn continue_is_offered_only_while_older_rows_remain() {
    let mut state = InChatDbSearch::default();
    let key = SearchKey::filtering("acc", "g1", "a", false);
    state.observe(key.clone(), 1, 0.0);
    let req = state.observe(key, 1, 1.0).unwrap();
    assert!(state.more().is_none(), "nothing to continue while a request runs");
    let partial = zalo_rust::in_chat_db_search::ScanBatch {
        next: Some(zalo_rust::store::HistoryCursor { ts: BASE_TS, rowid: 5 }),
        oldest_ts: Some(BASE_TS),
        ..Default::default()
    };
    assert!(state.accept(&req, Some(partial)));
    assert!(state.can_continue());
    let more = state.more().expect("continue below the cursor");
    assert_eq!(more.from.map(|c| c.rowid), Some(5));
    assert!(state.accept(&more, Some(Default::default())) && !state.can_continue());
}

fn star(store: &mut MessageStore, msg_id: &str, thread: &str) {
    store.save_message_item(msg_id, thread, 1).unwrap();
}

#[test]
fn starred_filter_reads_saved_items() {
    let mut store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            row(1, "g1", "A", "tin một"),
            row(2, "g1", "A", "tin hai"),
            row(3, "g1", "A", "tin ba"),
            row(4, "g2", "A", "nhóm khác"),
        ],
    );
    store
        .conn
        .execute(
            "UPDATE messages SET raw_json = '{\"is_starred\":true}' WHERE msg_id = 'm3'",
            [],
        )
        .unwrap();
    star(&mut store, "m1", "g1");
    star(&mut store, "m2", "g1");
    star(&mut store, "m4", "g2");

    let all = scan(&store, "g1", "", true, None).unwrap();
    assert_eq!(hit_ids(&all.hits), vec!["m2", "m1"], "saved rows, newest first; the raw flag alone does not count");
    assert!(all.reached_start);
    let some = scan(&store, "g1", "hai", true, None).unwrap();
    assert_eq!(hit_ids(&some.hits), vec!["m2"]);

    store.unsave_message_item("m2").unwrap();
    assert_eq!(hit_ids(&scan(&store, "g1", "", true, None).unwrap().hits), vec!["m1"], "unstar");

    store.set_saved_note_due("m3", "g1", "ghi chú", 0).unwrap();
    assert_eq!(
        hit_ids(&scan(&store, "g1", "", true, None).unwrap().hits),
        vec!["m3", "m1"],
        "saving a note keeps the message saved"
    );
}

#[test]
fn starred_filter_survives_reopening_the_store() {
    let dir = std::env::temp_dir().join(format!("ctdoz-starred-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.db");
    let path = path.to_string_lossy().to_string();
    {
        let mut store = MessageStore::open(&path).unwrap();
        insert(&store, &[row(1, "g1", "A", "tin một"), row(2, "g1", "A", "tin hai")]);
        star(&mut store, "m1", "g1");
        star(&mut store, "m2", "g1");
        store.unsave_message_item("m1").unwrap();
    }
    let store = MessageStore::open(&path).unwrap();
    assert_eq!(hit_ids(&scan(&store, "g1", "", true, None).unwrap().hits), vec!["m2"]);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_page_reads_the_thread_index_without_sorting() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut stmt = store
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {SEARCH_PAGE_SQL}"))
        .unwrap();
    let plan: Vec<String> = stmt
        .query_map(rusqlite::params!["g1", 1_i64, 1_i64, 10_i64], |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let plan = plan.join(" | ");
    assert!(plan.contains("idx_thread_ts"), "{plan}");
    assert!(!plan.contains("TEMP B-TREE"), "{plan}");
}

/// Wave 4c.3 target: p95 < 100 ms from request to first batch with 10 000 messages
/// (release build; debug builds only print the numbers).
#[test]
fn first_batch_latency_at_10000_messages() {
    let store = MessageStore::open(":memory:").unwrap();
    let senders = ["Nguyễn Văn An", "Trần Thị Bình", "Lê Hoàng Cường", "Phạm Thu Dung"];
    let rows: Vec<Row<'_>> = (0..10_000)
        .map(|i| {
            row(
                i,
                "g1",
                senders[i % senders.len()],
                &format!("Tin nhắn số {i}: hôm nay họp lúc 9 giờ, nhớ mang tài liệu dự án nhé các bạn ơi"),
            )
        })
        .collect();
    insert(&store, &rows);
    let mut other: Vec<Row<'_>> = (0..10_000)
        .map(|i| row(20_000 + i, "g2", "X", "nhóm khác cùng nội dung tài liệu"))
        .collect();
    other.truncate(10_000);
    insert(&store, &other);

    for (label, query) in [("0 hits (full scan)", "Huệ 12"), ("many hits", "tài liệu"), ("2 chars", "ab")] {
        let mut samples: Vec<f64> = (0..40)
            .map(|_| {
                let started = std::time::Instant::now();
                let batch = scan(&store, "g1", query, false, None).unwrap();
                std::hint::black_box(batch);
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        samples.sort_by(|a, b| a.total_cmp(b));
        let p50 = samples[samples.len() / 2];
        let p95 = samples[samples.len() * 95 / 100];
        println!("in_chat_db_search first batch, 10k msgs, {label}: p50 {p50:.2} ms, p95 {p95:.2} ms");
        if !cfg!(debug_assertions) {
            assert!(p95 < 100.0, "{label}: p95 {p95:.2} ms");
        }
    }
}

#[test]
fn the_line_above_the_stored_hits_tells_how_far_the_search_got() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(&store, &[row(1, "g1", "An", "họp\nlúc 9 giờ"), row(2, "g1", "", "họp xong")]);
    let mut state = InChatDbSearch::default();
    assert_eq!(state.status(0), None);
    let key = SearchKey::filtering("me", "g1", "họp", false);
    assert!(state.observe(key.clone(), 1, 0.0).is_none());
    assert_eq!(state.status(0), None, "typing did not pause yet");
    let request = state.observe(key.clone(), 1, 1.0).unwrap();
    assert_eq!(state.status(0).as_deref(), Some("Đang tìm trong tin nhắn đã lưu trên máy…"));
    assert!(state.accept(&request, Some(scan(&store, "g1", "họp", false, None).unwrap())));
    let lines: Vec<String> = state.outside_ram(1, &[]).iter().map(|hit| hit.line()).collect();
    assert!(lines[0].ends_with(" · họp xong") && lines[1].ends_with(" · An: họp lúc 9 giờ"), "{lines:?}");
    assert_eq!(state.status(3).as_deref(), Some("2 kết quả cũ hơn trong tin nhắn đã lưu"));
    let ram = hydrate_all(&store, "g1").messages;
    assert!(state.outside_ram(2, &ram).is_empty());
    assert_eq!(state.status(2), None, "all of them are in the conversation");
    assert!(state.observe(SearchKey::filtering("me", "g1", "họ", false), 1, 2.0).is_none());
    let request = state.observe(SearchKey::filtering("me", "g1", "họ", false), 1, 3.0).unwrap();
    assert!(state.accept(&request, None));
    assert_eq!(state.status(0).as_deref(), Some("Không đọc được tin nhắn đã lưu trên máy."));
}

#[test]
fn the_same_text_is_looked_for_again_after_the_search_was_closed() {
    let mut state = InChatDbSearch::default();
    let key = || SearchKey::filtering("me", "g1", "họp", false);
    assert!(state.observe(key(), 1, 0.0).is_none());
    assert!(state.observe(key(), 1, 1.0).is_some());
    assert!(state.observe(None, 1, 2.0).is_none());
    assert!(state.observe(key(), 1, 3.0).is_none(), "it waits for typing to pause");
    assert!(state.observe(key(), 1, 4.0).is_some());
    assert!(state.observe(key(), 2, 5.0).is_none());
    assert!(state.observe(key(), 2, 6.0).is_some(), "another turn of the account reads anew");
}
