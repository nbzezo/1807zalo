//! `list_unread_threads` through `idx_messages_unread_num` (schema step 14, design A3): the same
//! summaries as the former full scan, except the three differences the owner accepted (ids over
//! 18 digits are not counted, leading zeros are ignored, ties are ordered by `thread_id`) and the
//! preview, which the former scan could take from a message already read.

use rusqlite::params;
use zalo_rust::store::{MessageStore, UnreadThreadSummary};

/// The query before A3, with the `thread_id` tie-break added so both orders are defined.
const OLD_SQL: &str = "SELECT t.thread_id, COALESCE(t.name, ''), COALESCE(t.is_group, 0), t.last_read_msg_id,
        COUNT(m.msg_id), MAX(m.ts),
        (SELECT COALESCE(l.text, '') FROM messages l
          WHERE l.thread_id = t.thread_id AND l.is_outgoing = 0 ORDER BY l.ts DESC LIMIT 1),
        (SELECT COALESCE(l.sender_name, '') FROM messages l
          WHERE l.thread_id = t.thread_id AND l.is_outgoing = 0 ORDER BY l.ts DESC LIMIT 1)
    FROM threads t JOIN messages m ON m.thread_id = t.thread_id
    WHERE t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
      AND COALESCE(m.is_outgoing, 0) = 0
      AND m.msg_id != '' AND m.msg_id NOT GLOB '*[^0-9]*'
      AND (length(m.msg_id) > length(t.last_read_msg_id)
           OR (length(m.msg_id) = length(t.last_read_msg_id) AND m.msg_id > t.last_read_msg_id))
    GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT ?1";

fn old_unread(store: &MessageStore, limit: usize) -> Vec<UnreadThreadSummary> {
    let mut stmt = store.conn.prepare(OLD_SQL).unwrap();
    stmt.query_map(params![limit as i64], |r| {
        Ok(UnreadThreadSummary {
            thread_id: r.get(0)?,
            name: r.get(1)?,
            is_group: r.get::<_, i64>(2)? != 0,
            last_read_msg_id: r.get(3)?,
            unread_count: r.get::<_, i64>(4)?.max(0) as usize,
            latest_ts: r.get(5).unwrap_or(0),
            latest_text: r.get(6).unwrap_or_default(),
            latest_sender: r.get(7).unwrap_or_default(),
        })
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// Whether the preview is an unread incoming message with the time of the newest one.
fn previews_newest_unread(store: &MessageStore, summary: &UnreadThreadSummary) -> bool {
    store
        .conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM messages
              WHERE thread_id = ?1 AND text = ?2 AND sender_name = ?3 AND COALESCE(ts, 0) = ?4
                AND COALESCE(is_outgoing, 0) = 0 AND msg_id NOT GLOB '*[^0-9]*'
                AND CAST(msg_id AS INTEGER) > CAST(?5 AS INTEGER))",
            params![
                summary.thread_id,
                summary.latest_text,
                summary.latest_sender,
                summary.latest_ts,
                summary.last_read_msg_id
            ],
            |r| r.get(0),
        )
        .unwrap()
}

/// Small deterministic generator, so a failure always reproduces.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % bound
    }
}

fn thread(store: &MessageStore, id: &str, group: bool, read_point: &str) {
    store
        .conn
        .execute(
            "INSERT INTO threads (thread_id, name, is_group, last_read_msg_id) VALUES (?1, ?2, ?3, ?4)",
            params![id, format!("Hội thoại {id}"), group as i64, read_point],
        )
        .unwrap();
}

fn message(store: &MessageStore, id: &str, thread: &str, ts: Option<i64>, outgoing: Option<i64>) {
    store
        .conn
        .execute(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES (?1, ?2, 'u', ?3, ?4, 'webchat', ?5, ?6, '{}')",
            params![id, thread, format!("Người {thread}"), format!("tin {id}"), ts, outgoing],
        )
        .unwrap();
}

/// Threads whose ids are numeric without leading zeros and at most 18 digits, plus
/// non-numeric ids, empty and non-numeric read points, NULL `is_outgoing` and `ts`, equal times.
fn seeded(seed: u64) -> MessageStore {
    let store = MessageStore::open(":memory:").unwrap();
    let mut rng = Lcg(seed);
    let mut next_id: u64 = 1_700_000_000_000;
    for t in 0..120 {
        let tid = format!("t{t:03}");
        let mut ids = Vec::new();
        for _ in 0..rng.next(12) {
            next_id += 1 + rng.next(3);
            let id = if rng.next(10) == 0 {
                format!("out_{next_id}")
            } else if rng.next(15) == 0 {
                (next_id % 10_000_000_000).to_string()
            } else {
                next_id.to_string()
            };
            let ts = match rng.next(20) {
                0 => None,
                1 | 2 => Some(5_000),
                _ => Some(1_000 + rng.next(9_000) as i64),
            };
            let outgoing = match rng.next(6) {
                0 => Some(1),
                1 => None,
                _ => Some(0),
            };
            message(&store, &id, &tid, ts, outgoing);
            ids.push(id);
        }
        let read_point = match rng.next(8) {
            0 => String::new(),
            1 => "abc".to_owned(),
            2 => "99999999999999".to_owned(),
            _ if !ids.is_empty() => ids[rng.next(ids.len() as u64) as usize].clone(),
            _ => "1700000000000".to_owned(),
        };
        let read_point = if read_point.starts_with("out_") { "1".to_owned() } else { read_point };
        thread(&store, &tid, rng.next(2) == 0, &read_point);
    }
    store
}

#[test]
fn unread_summaries_match_the_former_scan() {
    for seed in [1, 7, 42, 2026] {
        let store = seeded(seed);
        for limit in [1, 5, 50, 500] {
            let new = store.list_unread_threads(limit).unwrap();
            let counts = |list: &[UnreadThreadSummary]| -> Vec<UnreadThreadSummary> {
                list.iter()
                    .map(|s| UnreadThreadSummary {
                        latest_text: String::new(),
                        latest_sender: String::new(),
                        ..s.clone()
                    })
                    .collect()
            };
            assert_eq!(counts(&new), counts(&old_unread(&store, limit)), "seed {seed}, limit {limit}");
            for summary in &new {
                assert!(previews_newest_unread(&store, summary), "seed {seed}: {summary:?}");
            }
        }
        let all = store.list_unread_threads(500).unwrap();
        assert!(all.len() > 20, "seed {seed} has enough unread threads: {}", all.len());
        for summary in &all {
            assert_eq!(store.unread_thread(&summary.thread_id).unwrap().as_ref(), Some(summary));
        }
    }
}

#[test]
fn unread_query_seeks_the_index_per_thread() {
    let store = seeded(3);
    let mut stmt = store
        .conn
        .prepare(
            "EXPLAIN QUERY PLAN SELECT t.thread_id, COUNT(m.msg_id) FROM threads t CROSS JOIN messages m
             WHERE m.thread_id = t.thread_id
               AND length(t.last_read_msg_id) BETWEEN 1 AND 18 AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
               AND COALESCE(m.is_outgoing, 0) = 0
               AND length(m.msg_id) BETWEEN 1 AND 18 AND m.msg_id NOT GLOB '*[^0-9]*'
               AND CAST(m.msg_id AS INTEGER) > CAST(t.last_read_msg_id AS INTEGER)
             GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT 50",
        )
        .unwrap();
    let plan: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        plan.iter().any(|s| s.contains("idx_messages_unread_num") && s.contains("<expr>>?")),
        "{plan:?}"
    );
    assert!(!plan.iter().any(|s| s.starts_with("SCAN m")), "{plan:?}");
}

#[test]
fn accepted_differences_from_the_former_scan() {
    let store = MessageStore::open(":memory:").unwrap();
    thread(&store, "zeros", false, "0005");
    message(&store, "6", "zeros", Some(1), Some(0));
    thread(&store, "long", false, "1");
    message(&store, "1234567890123456789", "long", Some(2), Some(0));
    message(&store, "123456789012345678", "long", Some(3), Some(0));
    thread(&store, "a_tie", false, "1");
    message(&store, "10", "a_tie", Some(9), Some(0));
    thread(&store, "b_tie", false, "1");
    message(&store, "11", "b_tie", Some(9), Some(0));

    let new = store.list_unread_threads(10).unwrap();
    let ids: Vec<(&str, usize)> = new.iter().map(|s| (s.thread_id.as_str(), s.unread_count)).collect();
    assert_eq!(ids, [("a_tie", 1), ("b_tie", 1), ("long", 1), ("zeros", 1)]);
    let old = old_unread(&store, 10);
    let zeros_old = old.iter().find(|s| s.thread_id == "zeros");
    assert!(zeros_old.is_none(), "the old scan compared '6' with '0005' by length");
    let long_old = old.iter().find(|s| s.thread_id == "long").map(|s| s.unread_count);
    assert_eq!(long_old, Some(2), "the old scan also counted the 19-digit id");
}

#[test]
fn unread_works_without_the_index() {
    let store = seeded(9);
    let with_index = store.list_unread_threads(50).unwrap();
    store.conn.execute_batch("DROP INDEX idx_messages_unread_num").unwrap();
    assert_eq!(store.list_unread_threads(50).unwrap(), with_index);
}
