//! Measurements behind the Đợt 4 design notes (`docs/khao-sat-2026-12-19/dot4/`): search
//! fallbacks (trigram FTS5, `from:` lookups) and the unread-thread query, on the same synthetic
//! 200 000-message / 2 000-thread profile as `performance_baseline.rs`. Everything runs in
//! `:memory:`; nothing here changes the product schema. The candidate schemas below are
//! prototypes for the design comparison only.
//!
//! Run: `cargo test --release --locked --test dot4_design_bench -- --ignored --nocapture --test-threads=1`

use std::time::Instant;
use zalo_rust::store::{fts_match_expression, parse_search_query, MessageStore, StoredThread};

const THREADS: i64 = 2_000;
const MESSAGES: i64 = 200_000;
const BASE_TS: i64 = 1_700_000_000_000;
const GUI_LIMIT: usize = 25;

/// Same generator as `performance_baseline::large_store`: skewed threads, FTS triggers live,
/// read point below every message (every incoming row is unread: the worst case).
fn large_store() -> MessageStore {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.conn.execute_batch("BEGIN").unwrap();
    for k in 0..THREADS {
        store
            .upsert_thread(&StoredThread {
                thread_id: format!("t{k}"),
                name: format!("Hội thoại {k}"),
                is_group: k % 4 == 0,
                last_ts: BASE_TS,
                last_read_msg_id: (7_000_000_000i64 + k).to_string(),
                ..Default::default()
            })
            .unwrap();
    }
    insert_messages(&store, 0, MESSAGES);
    store.conn.execute_batch("COMMIT").unwrap();
    store
}

fn insert_messages(store: &MessageStore, from: i64, to: i64) {
    let mut stmt = store
        .conn
        .prepare(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES (?1, ?2, ?3, ?4, ?5, 'webchat', ?6, ?7, ?8)",
        )
        .unwrap();
    let words = ["đường", "Nguyễn", "Huệ", "hẹn", "cà phê", "báo cáo", "tuần", "https://example.com/x"];
    for i in from..to {
        let r = (i * 7919) % MESSAGES;
        let k = ((r as f64 / MESSAGES as f64).powi(2) * THREADS as f64) as i64;
        let w1 = words[(i % 8) as usize];
        let w2 = words[((i / 8) % 8) as usize];
        stmt.execute(rusqlite::params![
            (7_100_000_000i64 + i).to_string(),
            format!("t{k}"),
            format!("u{}", i % 97),
            format!("Người gửi {}", i % 97),
            format!("Tin nhắn {i} {w1} {w2} nội dung thử nghiệm"),
            BASE_TS + i * 1000,
            i % 3 == 0,
            format!("{{\"msgId\":\"{}\",\"content\":\"{w1}\"}}", 7_100_000_000i64 + i),
        ])
        .unwrap();
    }
}

/// Move read points so that 90 % of threads are fully read and every tenth thread has its last
/// five incoming messages unread (a realistic inbox, unlike the generator's worst case).
fn realistic_read_points(store: &MessageStore) {
    store
        .conn
        .execute_batch(
            "UPDATE threads SET last_read_msg_id = COALESCE((SELECT m.msg_id FROM messages m
                 WHERE m.thread_id = threads.thread_id ORDER BY m.ts DESC LIMIT 1), last_read_msg_id);
             UPDATE threads SET last_read_msg_id = COALESCE((SELECT m.msg_id FROM messages m
                 WHERE m.thread_id = threads.thread_id AND m.is_outgoing = 0
                 ORDER BY m.ts DESC LIMIT 1 OFFSET 5), last_read_msg_id)
             WHERE CAST(substr(thread_id, 2) AS INTEGER) % 10 = 0;",
        )
        .unwrap();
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

fn db_bytes(store: &MessageStore) -> i64 {
    let pages: i64 = store.conn.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
    let size: i64 = store.conn.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    pages * size
}

/// Bytes per table/index from `dbstat`, if the bundled SQLite has it.
fn object_sizes(store: &MessageStore) -> Vec<(String, i64)> {
    let Ok(mut stmt) = store
        .conn
        .prepare("SELECT name, SUM(pgsize) FROM dbstat GROUP BY name ORDER BY 2 DESC")
    else {
        return Vec::new();
    };
    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn plan(store: &MessageStore, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
    let mut stmt = store.conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    stmt.query_map(params, |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join(" | ")
}

fn count(store: &MessageStore, sql: &str, params: &[&dyn rusqlite::ToSql]) -> i64 {
    store.conn.query_row(sql, params, |r| r.get(0)).unwrap()
}

fn ids(store: &MessageStore, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<String> {
    let mut stmt = store.conn.prepare(sql).unwrap();
    stmt.query_map(params, |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// Rows of a 3-column `(text, int, int)` query, to compare unread variants on every column.
fn rows3(store: &MessageStore, sql: &str) -> Vec<(String, i64, i64)> {
    let mut stmt = store.conn.prepare(sql).unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<i64>>(2)?.unwrap_or(i64::MIN))))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// Insert 10 000 new rows inside a transaction that is rolled back, `runs` times; returns
/// `(median, min, max)` in µs. `:memory:`, so no journal or fsync cost is included.
fn insert_10k_us(store: &MessageStore, runs: usize) -> (u128, u128, u128) {
    let mut samples: Vec<u128> = (0..runs)
        .map(|_| {
            let started = Instant::now();
            store.conn.execute_batch("BEGIN").unwrap();
            insert_messages(store, MESSAGES, MESSAGES + 10_000);
            store.conn.execute_batch("ROLLBACK").unwrap();
            started.elapsed().as_micros()
        })
        .collect();
    samples.sort_unstable();
    (samples[samples.len() / 2], samples[0], samples[samples.len() - 1])
}

/// Design F-A for `from:`: distinct sender names plus `(sender_name, ts)`.
const FA_SCHEMA: &str = "CREATE TABLE sender_names (name TEXT PRIMARY KEY) WITHOUT ROWID;
     INSERT OR IGNORE INTO sender_names SELECT DISTINCT sender_name FROM messages
         WHERE COALESCE(sender_name, '') != '';
     CREATE INDEX idx_messages_sender_name_ts ON messages(sender_name, ts);
     CREATE TRIGGER sender_names_ai AFTER INSERT ON messages WHEN COALESCE(NEW.sender_name, '') != ''
     BEGIN INSERT OR IGNORE INTO sender_names(name) VALUES (NEW.sender_name); END;";
const FA_DROP: &str = "DROP TRIGGER sender_names_ai; DROP INDEX idx_messages_sender_name_ts; DROP TABLE sender_names;";

const FOLD_BODY: &str = "replace(replace(COALESCE(text, ''), 'đ', 'd'), 'Đ', 'd')";
const FOLD_SENDER: &str = "replace(replace(COALESCE(sender_name, ''), 'đ', 'd'), 'Đ', 'd')";

/// Trigram FTS5 prototypes, all with the existing `đ` fold and `remove_diacritics 1`.
const TRIGRAM_VARIANTS: &[(&str, &str)] = &[
    ("tri_full_content", "tokenize = 'trigram remove_diacritics 1'"),
    ("tri_full_contentless", "tokenize = 'trigram remove_diacritics 1', content = '', contentless_delete = 1"),
    ("tri_none_body_only", "tokenize = 'trigram remove_diacritics 1', content = '', contentless_delete = 1, detail = none"),
];

#[test]
#[ignore = "Run explicitly in release mode: prints the Đợt 4 search measurements"]
fn dot4_search_measurements() {
    let started = Instant::now();
    let store = large_store();
    let version: String = store.conn.query_row("SELECT sqlite_version()", [], |r| r.get(0)).unwrap();
    eprintln!("sqlite_version={version},build_us={}", started.elapsed().as_micros());
    let base_bytes = db_bytes(&store);
    eprintln!("db_bytes_base={base_bytes}");
    for (name, bytes) in object_sizes(&store).iter().take(8) {
        eprintln!("size[{name}]={bytes}");
    }

    // Today's paths, at the GUI's limit.
    for raw in ["ung", "00777", "khongcotunay", "nguyen hue", "from:gửi", "from:42", "from:42 nguyen"] {
        let q = parse_search_query(raw);
        let n = store.search_messages_advanced(&q, GUI_LIMIT).unwrap().len();
        let us = median_us(|| {
            store.search_messages_advanced(&q, GUI_LIMIT).unwrap();
        });
        eprintln!("now[{raw}]_us={us},hits={n}");
    }
    let like_count = |frag: &str| {
        count(
            &store,
            "SELECT COUNT(*) FROM messages WHERE LOWER(text) LIKE LOWER(?1) ESCAPE '\\'",
            &[&format!("%{frag}%")],
        )
    };
    for frag in ["ung", "00777", "uye", "uyễ", "ghiệ"] {
        eprintln!("like_rows[{frag}]={}", like_count(frag));
    }

    // Trigram prototypes.
    for (name, options) in TRIGRAM_VARIANTS {
        // `detail = none` refuses column filters, so that variant indexes the body only.
        let body_only = name.ends_with("body_only");
        let (cols, sel, prefix) = if body_only {
            ("body".to_string(), FOLD_BODY.to_string(), "")
        } else {
            ("body, sender".to_string(), format!("{FOLD_BODY}, {FOLD_SENDER}"), "body : ")
        };
        let started = Instant::now();
        store
            .conn
            .execute_batch(&format!(
                "CREATE VIRTUAL TABLE {name} USING fts5({cols}, {options});
                 INSERT INTO {name}(rowid, {cols}) SELECT rowid, {sel} FROM messages;"
            ))
            .unwrap();
        let build_us = started.elapsed().as_micros();
        let started = Instant::now();
        store
            .conn
            .execute_batch(&format!("INSERT INTO {name}({name}) VALUES ('optimize');"))
            .unwrap();
        let optimize_us = started.elapsed().as_micros();
        let optimized: i64 = object_sizes(&store)
            .iter()
            .filter(|(n, _)| n.starts_with(name))
            .map(|(_, b)| *b)
            .sum();
        eprintln!(
            "trigram[{name}]_build_us={build_us},optimize_us={optimize_us},object_bytes_after_optimize={optimized}"
        );
        let body_sql = format!(
            "SELECT msg_id FROM messages WHERE rowid IN (SELECT rowid FROM {name} WHERE {name} MATCH ?1) ORDER BY ts DESC LIMIT {GUI_LIMIT}"
        );
        for frag in ["ung", "00777", "uye", "uyễ", "ghiệ"] {
            // `detail = none` refuses phrase queries, i.e. anything longer than one trigram.
            if body_only && frag.chars().count() != 3 {
                eprintln!("trigram[{name}][{frag}]=unsupported_phrase_query");
                continue;
            }
            let expr = format!("{prefix}\"{frag}\"");
            let matched = count(
                &store,
                &format!("SELECT COUNT(*) FROM {name} WHERE {name} MATCH ?1"),
                &[&expr],
            );
            let us = median_us(|| {
                ids(&store, &body_sql, &[&expr]);
            });
            eprintln!("trigram[{name}][{frag}]_us={us},matched={matched}");
        }
        for frag in ["gửi", "42"] {
            if body_only {
                break;
            }
            let expr = format!("sender : \"{frag}\"");
            let us = median_us(|| {
                ids(&store, &body_sql, &[&expr]);
            });
            eprintln!("trigram[{name}][from:{frag}]_us={us}");
        }
        eprintln!("trigram[{name}]_plan={}", plan(&store, &body_sql, &[&format!("{prefix}\"ung\"")]));
        // Write cost: 10 000 new rows through every live trigger, with this trigram index kept
        // in step by a trigger like the existing FTS ones.
        store
            .conn
            .execute_batch(&format!(
                "CREATE TRIGGER {name}_ai AFTER INSERT ON messages BEGIN
                     INSERT INTO {name}(rowid, {cols}) VALUES (NEW.rowid, {new_sel});
                 END;",
                new_sel = sel.replace("COALESCE(text", "COALESCE(NEW.text").replace("COALESCE(sender_name", "COALESCE(NEW.sender_name")
            ))
            .unwrap();
        let (med, lo, hi) = insert_10k_us(&store, 3);
        eprintln!("trigram[{name}]_insert_10k_us_median={med},min={lo},max={hi}");
        store
            .conn
            .execute_batch(&format!("DROP TRIGGER {name}_ai; DROP TABLE {name};"))
            .unwrap();
    }
    let (med, lo, hi) = insert_10k_us(&store, 3);
    eprintln!("insert_10k_without_trigram_us_median={med},min={lo},max={hi}");

    // `from:` through the existing word-level FTS sender column.
    for frag in ["gửi", "42"] {
        let expr = fts_match_expression(frag, Some("sender")).unwrap();
        let sql = format!(
            "SELECT msg_id FROM messages WHERE rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?1) ORDER BY ts DESC LIMIT {GUI_LIMIT}"
        );
        let us = median_us(|| {
            ids(&store, &sql, &[&expr]);
        });
        eprintln!("from_fts_sender[{frag}]_us={us}");
    }

    // Design F-A, measured as proposed: one statement, names resolved by a subquery.
    let started = Instant::now();
    store.conn.execute_batch(FA_SCHEMA).unwrap();
    eprintln!("fa_build_us={}", started.elapsed().as_micros());
    for (name, bytes) in object_sizes(&store) {
        if name == "sender_names" || name == "idx_messages_sender_name_ts" {
            eprintln!("size[{name}]={bytes}");
        }
    }
    let fa_sql = format!(
        "SELECT msg_id FROM messages WHERE sender_name IN
             (SELECT name FROM sender_names WHERE LOWER(name) LIKE LOWER(?1) ESCAPE '\\')
         ORDER BY ts DESC LIMIT {GUI_LIMIT}"
    );
    let like_sql = format!(
        "SELECT msg_id FROM messages WHERE LOWER(sender_name) LIKE LOWER(?1) ESCAPE '\\'
         ORDER BY ts DESC LIMIT {GUI_LIMIT}"
    );
    eprintln!("fa_plan={}", plan(&store, &fa_sql, &[&"%42%"]));
    for frag in ["gửi", "42", "khongco"] {
        let pattern = format!("%{frag}%");
        assert_eq!(
            ids(&store, &fa_sql, &[&pattern]),
            ids(&store, &like_sql, &[&pattern]),
            "F-A must return what the LIKE filter returns"
        );
        let us = median_us(|| {
            ids(&store, &fa_sql, &[&pattern]);
        });
        eprintln!("fa[from:{frag}]_us={us}");
    }
    let fa_words_sql = format!(
        "SELECT msg_id FROM messages WHERE sender_name IN
             (SELECT name FROM sender_names WHERE LOWER(name) LIKE LOWER(?1) ESCAPE '\\')
           AND rowid IN (SELECT rowid FROM messages_fts WHERE messages_fts MATCH ?2)
         ORDER BY ts DESC LIMIT {GUI_LIMIT}"
    );
    let words = fts_match_expression("nguyen", Some("body")).unwrap();
    let us = median_us(|| {
        ids(&store, &fa_words_sql, &[&"%42%", &words]);
    });
    eprintln!(
        "fa[from:42 nguyen]_us={us},plan={}",
        plan(&store, &fa_words_sql, &[&"%42%", &words])
    );
    store.conn.execute_batch(FA_DROP).unwrap();

    // Proxy measured first: `(sender_id, ts)`, resolving names to ids by a scan.
    let started = Instant::now();
    store
        .conn
        .execute_batch(
            "CREATE INDEX idx_messages_sender_ts ON messages(sender_id, ts);
             CREATE INDEX idx_messages_sender_name ON messages(sender_name, sender_id);",
        )
        .unwrap();
    eprintln!("sender_indexes_build_us={}", started.elapsed().as_micros());
    let resolve = "SELECT DISTINCT sender_id FROM messages WHERE LOWER(sender_name) LIKE LOWER(?1) ESCAPE '\\'";
    eprintln!("from_resolve_plan={}", plan(&store, resolve, &[&"%42%"]));
    for frag in ["gửi", "42"] {
        let pattern = format!("%{frag}%");
        let resolve_us = median_us(|| {
            ids(&store, resolve, &[&pattern]);
        });
        let senders = ids(&store, resolve, &[&pattern]);
        let list = senders
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT msg_id FROM messages WHERE sender_id IN ({list}) ORDER BY ts DESC LIMIT {GUI_LIMIT}"
        );
        let us = median_us(|| {
            ids(&store, &sql, &[]);
        });
        eprintln!(
            "from_sender_index[{frag}]_resolve_us={resolve_us},query_us={us},senders={},plan={}",
            senders.len(),
            plan(&store, &sql, &[])
        );
    }
    // A distinct-sender side table instead of the name index (rebuilt from messages).
    let started = Instant::now();
    store
        .conn
        .execute_batch(
            "DROP INDEX idx_messages_sender_name;
             CREATE TABLE senders_prototype (sender_id TEXT PRIMARY KEY, sender_name TEXT NOT NULL) WITHOUT ROWID;
             INSERT OR REPLACE INTO senders_prototype SELECT sender_id, COALESCE(sender_name, '') FROM messages WHERE sender_id IS NOT NULL;",
        )
        .unwrap();
    eprintln!("senders_table_build_us={}", started.elapsed().as_micros());
    let pattern = "%42%".to_string();
    let us = median_us(|| {
        ids(
            &store,
            "SELECT sender_id FROM senders_prototype WHERE LOWER(sender_name) LIKE LOWER(?1) ESCAPE '\\'",
            &[&pattern],
        );
    });
    eprintln!("senders_table_resolve_us={us}");

    // Cheapest option: keep `LIKE`, add an index on `ts` so `ORDER BY ts DESC LIMIT n` walks
    // newest first and stops at the n-th hit instead of sorting every match.
    let sizes_before: i64 = object_sizes(&store).iter().map(|(_, b)| *b).sum();
    let started = Instant::now();
    store.conn.execute_batch("CREATE INDEX idx_messages_ts ON messages(ts);").unwrap();
    let build_us = started.elapsed().as_micros();
    let ts_index_bytes: i64 = object_sizes(&store)
        .iter()
        .filter(|(n, _)| n == "idx_messages_ts")
        .map(|(_, b)| *b)
        .sum();
    eprintln!("ts_index_build_us={build_us},bytes={ts_index_bytes},all_objects_before={sizes_before}");
    for (name, bytes) in object_sizes(&store) {
        if name.starts_with("idx_messages_sender") {
            eprintln!("size[{name}]={bytes}");
        }
    }
    store.conn.execute_batch("DROP INDEX idx_messages_sender_ts;").unwrap();
    for raw in ["ung", "00777", "khongcotunay", "from:gửi", "from:42"] {
        let q = parse_search_query(raw);
        let n = store.search_messages_advanced(&q, GUI_LIMIT).unwrap().len();
        let us = median_us(|| {
            store.search_messages_advanced(&q, GUI_LIMIT).unwrap();
        });
        eprintln!("ts_index[{raw}]_us={us},hits={n}");
    }
    eprintln!(
        "ts_index_like_plan={}",
        plan(
            &store,
            "SELECT msg_id FROM messages WHERE 1 = 1 AND LOWER(text) LIKE LOWER(?) ESCAPE '\\' ORDER BY ts DESC LIMIT 25",
            &[&"%ung%"]
        )
    );
}

/// Today's unread query, copied from `MessageStore::list_unread_threads` minus the two
/// latest-text subqueries (they are the same in every variant). Every variant here adds
/// `t.thread_id` as a tie-break so the comparison does not depend on the plan.
const UNREAD_NOW_CORE: &str = "SELECT t.thread_id, COUNT(m.msg_id), MAX(m.ts)
     FROM threads t JOIN messages m ON m.thread_id = t.thread_id
     WHERE t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
       AND COALESCE(m.is_outgoing, 0) = 0
       AND m.msg_id != '' AND m.msg_id NOT GLOB '*[^0-9]*'
       AND (length(m.msg_id) > length(t.last_read_msg_id)
            OR (length(m.msg_id) = length(t.last_read_msg_id) AND m.msg_id > t.last_read_msg_id))
     GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT 50";

/// Variant A: same answer through a partial expression index that starts at the read point.
const UNREAD_INDEX_SQL: &str = "CREATE INDEX idx_messages_unread
     ON messages(thread_id, length(msg_id), msg_id, ts) WHERE COALESCE(is_outgoing, 0) = 0";
const UNREAD_INDEXED_CORE: &str = "SELECT t.thread_id, COUNT(m.msg_id), MAX(m.ts)
     FROM threads t JOIN messages m INDEXED BY idx_messages_unread
       ON m.thread_id = t.thread_id
      AND COALESCE(m.is_outgoing, 0) = 0
      AND (length(m.msg_id), m.msg_id) > (length(t.last_read_msg_id), t.last_read_msg_id)
     WHERE t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
       AND m.msg_id != '' AND m.msg_id NOT GLOB '*[^0-9]*'
     GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT 50";

/// Variant A2: the same index with `threads` forced as the outer loop, so each thread seeks
/// straight to its read point.
const UNREAD_CROSS_CORE: &str = "SELECT t.thread_id, COUNT(m.msg_id), MAX(m.ts)
     FROM threads t CROSS JOIN messages m INDEXED BY idx_messages_unread
     WHERE m.thread_id = t.thread_id
       AND COALESCE(m.is_outgoing, 0) = 0
       AND (length(m.msg_id), m.msg_id) > (length(t.last_read_msg_id), t.last_read_msg_id)
       AND t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
       AND m.msg_id != '' AND m.msg_id NOT GLOB '*[^0-9]*'
     GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT 50";

/// Variant A3: an expression index on the numeric id, so each thread seeks to its read point.
/// Ids longer than 18 digits stay out of the index (they would overflow `INTEGER`).
const UNREAD_NUM_INDEX_SQL: &str = "CREATE INDEX idx_messages_unread_num
     ON messages(thread_id, CAST(msg_id AS INTEGER), ts)
     WHERE COALESCE(is_outgoing, 0) = 0 AND length(msg_id) BETWEEN 1 AND 18 AND msg_id NOT GLOB '*[^0-9]*'";
const UNREAD_NUM_CORE: &str = "SELECT t.thread_id, COUNT(*), MAX(m.ts)
     FROM threads t CROSS JOIN messages m INDEXED BY idx_messages_unread_num
     WHERE m.thread_id = t.thread_id
       AND COALESCE(m.is_outgoing, 0) = 0 AND length(m.msg_id) BETWEEN 1 AND 18 AND m.msg_id NOT GLOB '*[^0-9]*'
       AND CAST(m.msg_id AS INTEGER) > CAST(t.last_read_msg_id AS INTEGER)
       AND length(t.last_read_msg_id) BETWEEN 1 AND 18 AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
     GROUP BY t.thread_id ORDER BY MAX(m.ts) DESC, t.thread_id LIMIT 50";

/// Variant B: a per-thread counter row kept by triggers (insert path only in this prototype).
const COUNTER_SCHEMA: &str = "CREATE TABLE thread_unread (
         thread_id TEXT PRIMARY KEY, unread_count INTEGER NOT NULL, latest_ts INTEGER NOT NULL
     ) WITHOUT ROWID;
     CREATE INDEX idx_thread_unread_ts ON thread_unread(latest_ts) WHERE unread_count > 0;
     CREATE TRIGGER thread_unread_ai AFTER INSERT ON messages
     WHEN COALESCE(NEW.is_outgoing, 0) = 0 AND NEW.msg_id != '' AND NEW.msg_id NOT GLOB '*[^0-9]*'
     BEGIN
         INSERT INTO thread_unread (thread_id, unread_count, latest_ts)
         SELECT NEW.thread_id, 1, COALESCE(NEW.ts, 0) FROM threads t
          WHERE t.thread_id = NEW.thread_id
            AND t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
            AND (length(NEW.msg_id), NEW.msg_id) > (length(t.last_read_msg_id), t.last_read_msg_id)
         ON CONFLICT(thread_id) DO UPDATE SET unread_count = unread_count + 1,
             latest_ts = MAX(latest_ts, excluded.latest_ts);
     END;";

#[test]
#[ignore = "Run explicitly in release mode: prints the Đợt 4 unread measurements"]
fn dot4_unread_measurements() {
    let store = large_store();
    for profile in ["worst_all_unread", "realistic_10pct_threads"] {
        if profile == "realistic_10pct_threads" {
            realistic_read_points(&store);
        }
        let unread_rows = count(
            &store,
            &format!("SELECT COALESCE(SUM(n), 0) FROM (SELECT COUNT(*) AS n FROM ({}))", UNREAD_NOW_CORE.replace(" LIMIT 50", "")),
            &[],
        );
        let full_us = median_us(|| {
            store.list_unread_threads(50).unwrap();
        });
        let core_us = median_us(|| {
            ids(&store, UNREAD_NOW_CORE, &[]);
        });
        eprintln!("unread[{profile}]_threads={unread_rows},list_unread_threads_us={full_us},core_us={core_us}");
    }
    eprintln!("unread_now_plan={}", plan(&store, UNREAD_NOW_CORE, &[]));

    let started = Instant::now();
    store.conn.execute_batch(UNREAD_INDEX_SQL).unwrap();
    eprintln!("unread_index_build_us={}", started.elapsed().as_micros());
    eprintln!("unread_indexed_plan={}", plan(&store, UNREAD_INDEXED_CORE, &[]));
    eprintln!("unread_cross_plan={}", plan(&store, UNREAD_CROSS_CORE, &[]));
    let check = |label: &str| {
        let a = rows3(&store, UNREAD_NOW_CORE);
        let b = rows3(&store, UNREAD_INDEXED_CORE);
        assert_eq!(a, b, "{label}: indexed variant must give the same threads");
        let us = median_us(|| {
            ids(&store, UNREAD_INDEXED_CORE, &[]);
        });
        eprintln!("unread[{label}]_indexed_core_us={us}");
        let c = rows3(&store, UNREAD_CROSS_CORE);
        assert_eq!(a, c, "{label}: cross-join variant must give the same threads");
        let us = median_us(|| {
            ids(&store, UNREAD_CROSS_CORE, &[]);
        });
        eprintln!("unread[{label}]_cross_core_us={us}");
        let d = rows3(&store, UNREAD_NUM_CORE);
        assert_eq!(a, d, "{label}: numeric-index variant must give the same threads");
        let us = median_us(|| {
            ids(&store, UNREAD_NUM_CORE, &[]);
        });
        eprintln!("unread[{label}]_num_core_us={us}");
    };
    let started = Instant::now();
    store.conn.execute_batch(UNREAD_NUM_INDEX_SQL).unwrap();
    eprintln!("unread_num_index_build_us={}", started.elapsed().as_micros());
    for (name, bytes) in object_sizes(&store) {
        if name.starts_with("idx_messages_unread") {
            eprintln!("size[{name}]={bytes}");
        }
    }
    eprintln!("unread_num_plan={}", plan(&store, UNREAD_NUM_CORE, &[]));
    check("realistic_10pct_threads");
    store
        .conn
        .execute("UPDATE threads SET last_read_msg_id = '7000000000'", [])
        .unwrap();
    check("worst_all_unread");
    realistic_read_points(&store);

    // Write cost, interleaved: each round runs every variant once; medians of 5 rounds.
    store.conn.execute_batch("DROP INDEX idx_messages_unread_num; DROP INDEX idx_messages_unread;").unwrap();
    let variants: [(&str, &str, &str); 4] = [
        ("baseline", "", ""),
        ("a3_unread_index", UNREAD_NUM_INDEX_SQL, "DROP INDEX idx_messages_unread_num;"),
        ("fa_sender_names", FA_SCHEMA, FA_DROP),
        ("a3_plus_fa", "", ""),
    ];
    let mut samples: Vec<Vec<u128>> = vec![Vec::new(); variants.len()];
    for _ in 0..5 {
        for (i, (name, setup, teardown)) in variants.iter().enumerate() {
            if *name == "a3_plus_fa" {
                store.conn.execute_batch(UNREAD_NUM_INDEX_SQL).unwrap();
                store.conn.execute_batch(FA_SCHEMA).unwrap();
            } else if !setup.is_empty() {
                store.conn.execute_batch(setup).unwrap();
            }
            samples[i].push(insert_10k_us(&store, 1).0);
            if *name == "a3_plus_fa" {
                store.conn.execute_batch("DROP INDEX idx_messages_unread_num;").unwrap();
                store.conn.execute_batch(FA_DROP).unwrap();
            } else if !teardown.is_empty() {
                store.conn.execute_batch(teardown).unwrap();
            }
        }
    }
    for (i, (name, _, _)) in variants.iter().enumerate() {
        let mut v = samples[i].clone();
        v.sort_unstable();
        eprintln!("insert_10k[{name}]_us_median={},min={},max={}", v[2], v[0], v[4]);
    }
    store.conn.execute_batch(COUNTER_SCHEMA).unwrap();
    let started = Instant::now();
    store
        .conn
        .execute_batch(
            "INSERT INTO thread_unread (thread_id, unread_count, latest_ts)
             SELECT thread_id, n, mts FROM (SELECT t.thread_id, COUNT(m.msg_id) AS n, MAX(m.ts) AS mts
               FROM threads t JOIN messages m ON m.thread_id = t.thread_id
              WHERE t.last_read_msg_id != '' AND t.last_read_msg_id NOT GLOB '*[^0-9]*'
                AND COALESCE(m.is_outgoing, 0) = 0
                AND m.msg_id != '' AND m.msg_id NOT GLOB '*[^0-9]*'
                AND (length(m.msg_id) > length(t.last_read_msg_id)
                     OR (length(m.msg_id) = length(t.last_read_msg_id) AND m.msg_id > t.last_read_msg_id))
              GROUP BY t.thread_id);",
        )
        .unwrap();
    eprintln!("counter_backfill_us={}", started.elapsed().as_micros());
    let (med, lo, hi) = insert_10k_us(&store, 5);
    eprintln!("insert_10k[counter_trigger]_us_median={med},min={lo},max={hi}");
    let counter_read = "SELECT thread_id, unread_count, latest_ts FROM thread_unread
         WHERE unread_count > 0 ORDER BY latest_ts DESC LIMIT 50";
    let us = median_us(|| {
        ids(&store, counter_read, &[]);
    });
    eprintln!("counter_read_us={us},plan={}", plan(&store, counter_read, &[]));
}

/// Insert `count` synthetic rows with 18-digit numeric ids from `id_base` (inside the unread
/// index range, clear of Zalo's ~13-digit ids), spread over 100 synthetic threads.
fn insert_rows(store: &MessageStore, id_base: i64, count: i64) {
    let mut stmt = store
        .conn
        .prepare(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES (?1, ?2, ?3, ?4, ?5, 'webchat', ?6, ?7, '{}')",
        )
        .unwrap();
    for i in 0..count {
        stmt.execute(rusqlite::params![
            (id_base + i).to_string(),
            format!("dot4_bench_t{}", i % 100),
            format!("dot4_bench_u{}", i % 97),
            format!("Người thử {}", i % 97),
            format!("Tin thử {i} đường Nguyễn Huệ hẹn cà phê báo cáo tuần"),
            BASE_TS + i,
            i % 3 == 0,
        ])
        .unwrap();
    }
}

fn insert_rows_us(store: &MessageStore) -> u128 {
    let started = Instant::now();
    store.conn.execute_batch("BEGIN").unwrap();
    insert_rows(store, 900_000_000_000_000_000, 10_000);
    store.conn.execute_batch("ROLLBACK").unwrap();
    started.elapsed().as_micros()
}

/// Opt-in measurement on a copy of a real history database (Đợt 4, lát L1d).
///
/// Set `DOT4_BENCH_DB` to an `accounts/<uin>_history.db`. The file is opened read-only and copied
/// with the SQLite backup API into a temporary directory; every measurement runs on the copy,
/// opened like the app does (`MessageStore::open`: WAL, 2 MB cache), and the copy is deleted at
/// the end. Only timings, sizes and counts are printed: no text, names or ids. Without the
/// variable the test prints a skip line and passes.
#[test]
#[ignore = "Opt-in: set DOT4_BENCH_DB to a history database; runs on a temporary copy"]
fn dot4_real_db_measurements() {
    let Some(source) = std::env::var_os("DOT4_BENCH_DB") else {
        eprintln!("skip: DOT4_BENCH_DB is not set");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("dot4_copy.db");
    let started = Instant::now();
    {
        let src = rusqlite::Connection::open_with_flags(
            &source,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .expect("DOT4_BENCH_DB must name a readable SQLite file");
        let mut dst = rusqlite::Connection::open(&copy).unwrap();
        let backup = rusqlite::backup::Backup::new(&src, &mut dst).unwrap();
        backup
            .run_to_completion(1024, std::time::Duration::ZERO, None)
            .unwrap();
    }
    eprintln!("copy_us={}", started.elapsed().as_micros());
    let started = Instant::now();
    let store = MessageStore::open(copy.to_str().unwrap()).unwrap();
    eprintln!("open_and_migrate_us={}", started.elapsed().as_micros());
    for line in zalo_rust::storage_stats::read(&store.conn).unwrap().report_lines() {
        eprintln!("stats.{line}");
    }
    for (name, bytes) in object_sizes(&store).iter().take(8) {
        // Table and index names of the app schema only; no data.
        eprintln!("size[{name}]={bytes}");
    }

    // Unread: today's call, then A3 against today's query with the same tie-break.
    let us = median_us(|| {
        store.list_unread_threads(50).unwrap();
    });
    let now_rows = rows3(&store, UNREAD_NOW_CORE);
    let core_us = median_us(|| {
        rows3(&store, UNREAD_NOW_CORE);
    });
    eprintln!("unread_now_us={us},unread_now_core_us={core_us},unread_threads_listed={}", now_rows.len());
    let started = Instant::now();
    store.conn.execute_batch(UNREAD_NUM_INDEX_SQL).unwrap();
    eprintln!("a3_index_build_us={}", started.elapsed().as_micros());
    let a3_rows = rows3(&store, UNREAD_NUM_CORE);
    let differing = now_rows.iter().zip(&a3_rows).filter(|(a, b)| a != b).count()
        + now_rows.len().abs_diff(a3_rows.len());
    let us = median_us(|| {
        rows3(&store, UNREAD_NUM_CORE);
    });
    eprintln!("a3_core_us={us},a3_rows_differing={differing},a3_plan={}", plan(&store, UNREAD_NUM_CORE, &[]));
    for (name, bytes) in object_sizes(&store) {
        if name == "idx_messages_unread_num" {
            eprintln!("size[{name}]={bytes}");
        }
    }
    store.conn.execute_batch("DROP INDEX idx_messages_unread_num;").unwrap();

    // Search as the GUI runs it today (limit 25). The `from:` fragment is cut from the most
    // frequent sender name and never printed.
    let fragment: Option<String> = store
        .conn
        .query_row(
            "SELECT sender_name FROM messages WHERE COALESCE(sender_name, '') != ''
             GROUP BY sender_name ORDER BY COUNT(*) DESC LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|name| {
            let token = name.split_whitespace().max_by_key(|t| t.chars().count())?.to_string();
            let chars: Vec<char> = token.chars().collect();
            let take = chars.len().min(3);
            Some(chars[chars.len() - take..].iter().collect())
        });
    let mut queries: Vec<(&str, String)> = vec![
        ("mid_word_ung", "ung".into()),
        ("no_match", "zzqxwvk".into()),
        ("from_no_match", "from:zzqxwvk".into()),
    ];
    if let Some(f) = &fragment {
        queries.push(("from_top_sender_fragment", format!("from:{f}")));
    }
    for (label, raw) in &queries {
        let q = parse_search_query(raw);
        let hits = store.search_messages_advanced(&q, GUI_LIMIT).unwrap().len();
        let us = median_us(|| {
            store.search_messages_advanced(&q, GUI_LIMIT).unwrap();
        });
        eprintln!("search_now[{label}]_us={us},hits={hits}");
    }

    // F-A: build, size, and the `from:` statement against today's filter.
    let started = Instant::now();
    store.conn.execute_batch(FA_SCHEMA).unwrap();
    eprintln!("fa_build_us={}", started.elapsed().as_micros());
    for (name, bytes) in object_sizes(&store) {
        if name == "sender_names" || name == "idx_messages_sender_name_ts" {
            eprintln!("size[{name}]={bytes}");
        }
    }
    let fa_sql = format!(
        "SELECT msg_id FROM messages WHERE sender_name IN
             (SELECT name FROM sender_names WHERE LOWER(name) LIKE LOWER(?1) ESCAPE '\\')
         ORDER BY ts DESC LIMIT {GUI_LIMIT}"
    );
    let like_sql = format!(
        "SELECT msg_id FROM messages WHERE LOWER(sender_name) LIKE LOWER(?1) ESCAPE '\\'
         ORDER BY ts DESC LIMIT {GUI_LIMIT}"
    );
    let mut fragments = vec![("from_no_match", "zzqxwvk".to_string())];
    if let Some(f) = &fragment {
        fragments.push(("from_top_sender_fragment", f.clone()));
    }
    for (label, frag) in &fragments {
        let pattern = format!("%{frag}%");
        let same = ids(&store, &fa_sql, &[&pattern]) == ids(&store, &like_sql, &[&pattern]);
        let us = median_us(|| {
            ids(&store, &fa_sql, &[&pattern]);
        });
        eprintln!("fa[{label}]_us={us},same_as_like={same}");
    }
    store.conn.execute_batch(FA_DROP).unwrap();

    // Write cost on the WAL file, interleaved, medians of 5 rounds.
    let variants = ["baseline", "a3", "fa", "a3_plus_fa"];
    let mut samples: Vec<Vec<u128>> = vec![Vec::new(); variants.len()];
    for _ in 0..5 {
        for (i, name) in variants.iter().enumerate() {
            let a3 = name.starts_with("a3");
            let fa = name.ends_with("fa");
            if a3 {
                store.conn.execute_batch(UNREAD_NUM_INDEX_SQL).unwrap();
            }
            if fa {
                store.conn.execute_batch(FA_SCHEMA).unwrap();
            }
            samples[i].push(insert_rows_us(&store));
            if a3 {
                store.conn.execute_batch("DROP INDEX idx_messages_unread_num;").unwrap();
            }
            if fa {
                store.conn.execute_batch(FA_DROP).unwrap();
            }
        }
    }
    for (i, name) in variants.iter().enumerate() {
        let mut v = samples[i].clone();
        v.sort_unstable();
        eprintln!("insert_10k[{name}]_us_median={},min={},max={}", v[2], v[0], v[4]);
    }
    drop(store);
    eprintln!("done: temporary copy removed");
}
