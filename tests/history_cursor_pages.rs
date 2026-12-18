//! Keyset ("cursor") paging of stored chat history (wave 4c.1): `MessageStore::history_page`,
//! `hydrate_history_page`, and the worker's cursor decisions in `history_sync`.

use std::collections::HashSet;

use zalo_rust::chat::Thread;
use zalo_rust::history_sync::{
    next_history_cursor_state, plan_history_db_read, HistoryCursorState, HistoryDbRead,
    HistoryReadDelivery, HISTORY_PAGE_ROWS,
};
use zalo_rust::store::{
    HistoryCursor, MessageStore, CLI_ALIAS_LOOKUP_SQL, CLI_EXACT_LOOKUP_SQL,
    HISTORY_PAGE_BEFORE_SQL, HISTORY_PAGE_NEWEST_SQL, HISTORY_UNDATED_SQL,
};

const BASE_TS: i64 = 1_700_000_000_000;

fn query_plan(store: &MessageStore, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<String> {
    let mut stmt = store
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let rows = stmt
        .query_map(params, |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows
}

/// Insert raw rows in one transaction; `ts = None` stores SQL NULL.
fn insert_rows(store: &MessageStore, rows: &[(String, &str, Option<i64>)]) {
    store.conn.execute_batch("BEGIN").unwrap();
    {
        let mut stmt = store
            .conn
            .prepare(
                "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
                 VALUES (?1, ?2, 'u1', 'Alice', ?3, 'webchat', ?4, 0, '{}')",
            )
            .unwrap();
        for (id, thread, ts) in rows {
            stmt.execute(rusqlite::params![id, thread, format!("tin {id}"), ts])
                .unwrap();
        }
    }
    store.conn.execute_batch("COMMIT").unwrap();
}

/// Walk a thread to its start; returns pages in read order (newest page first).
fn walk(store: &MessageStore, thread: &str, limit: usize) -> Vec<zalo_rust::store::HistoryPage> {
    let mut pages = Vec::new();
    let mut cursor: Option<HistoryCursor> = None;
    loop {
        let page = store.history_page(thread, cursor.as_ref(), limit).unwrap();
        let done = page.reached_start;
        if let Some(next) = page.next_cursor {
            if let Some(prev) = &cursor {
                assert!(next < *prev, "cursor must strictly move back");
            }
            cursor = Some(next);
        }
        pages.push(page);
        if done {
            return pages;
        }
        assert!(pages.len() < 10_000, "walk did not terminate");
    }
}

#[test]
fn history_page_queries_use_thread_index_without_temp_sort() {
    let store = MessageStore::open(":memory:").unwrap();
    let before = query_plan(
        &store,
        HISTORY_PAGE_BEFORE_SQL,
        &[&"t1", &BASE_TS, &500_i64, &300_i64],
    );
    let newest = query_plan(&store, HISTORY_PAGE_NEWEST_SQL, &[&"t1", &300_i64]);
    let undated = query_plan(&store, HISTORY_UNDATED_SQL, &[&"t1"]);
    eprintln!("before={before:?}\nnewest={newest:?}\nundated={undated:?}");
    for plan in [&before, &newest] {
        assert!(
            plan.iter().any(|l| l.contains("USING INDEX") && l.contains("thread_id=?")),
            "page read must search a thread index: {plan:?}"
        );
        assert!(
            !plan.iter().any(|l| l.contains("TEMP B-TREE")),
            "page read must not sort in a temp b-tree: {plan:?}"
        );
    }
    assert!(
        before.iter().any(|l| l.contains("ts<?")),
        "cursor page must range-scan below the cursor, not walk the whole thread: {before:?}"
    );
    assert!(
        undated
            .iter()
            .filter(|l| l.contains("SEARCH"))
            .all(|l| l.contains("ts=?") || l.contains("ts<?")),
        "undated rows must be index ranges, not a walk over the thread: {undated:?}"
    );
}

#[test]
fn cli_msg_id_lookups_use_partial_index() {
    let store = MessageStore::open(":memory:").unwrap();
    let exact = query_plan(&store, CLI_EXACT_LOOKUP_SQL, &[&"t1", &"123"]);
    let alias = query_plan(&store, CLI_ALIAS_LOOKUP_SQL, &[&"t1", &"123", &"456"]);
    let old_exact = query_plan(
        &store,
        "SELECT msg_id FROM messages WHERE thread_id = ?1 AND cli_msg_id = ?2 LIMIT 1",
        &[&"t1", &"123"],
    );
    let old_alias = query_plan(
        &store,
        "SELECT msg_id FROM messages WHERE thread_id = ?1
           AND (cli_msg_id = ?2 OR msg_id = ?2 OR msg_id = ('out_' || ?2) OR cli_msg_id = ?3) LIMIT 1",
        &[&"t1", &"123", &"456"],
    );
    eprintln!("old_exact={old_exact:?}\nold_alias={old_alias:?}");
    eprintln!("exact={exact:?}\nalias={alias:?}");
    assert!(
        !old_exact.iter().any(|l| l.contains("idx_messages_thread_cli")),
        "without `<> ''` SQLite cannot prove the partial index applies: {old_exact:?}"
    );
    assert!(
        exact.iter().any(|l| l.contains("idx_messages_thread_cli")),
        "exact cli lookup must use idx_messages_thread_cli: {exact:?}"
    );
    assert!(
        alias.iter().any(|l| l.contains("idx_messages_thread_cli")),
        "alias cli lookup must use idx_messages_thread_cli: {alias:?}"
    );
}

#[test]
fn walking_30000_rows_in_pages_of_297_reads_each_row_once_in_order() {
    let store = MessageStore::open(":memory:").unwrap();
    let total = 30_000usize;
    let limit = 297usize;
    let mut rows: Vec<(String, &str, Option<i64>)> = (0..total)
        .map(|i| (format!("m{i:06}"), "t1", Some(BASE_TS + i as i64 * 1000)))
        .collect();
    let newest_index = |k: usize| total - 1 - k;
    let tie_ts = rows[newest_index(limit - 2)].2;
    for (k, id) in ((limit - 2)..(limit + 2)).zip(["tie_a", "tie_b", "tie_c", "tie_d"]) {
        let row = &mut rows[newest_index(k)];
        row.0 = id.into();
        row.2 = tie_ts;
    }
    let mut other: Vec<(String, &str, Option<i64>)> = (0..500)
        .map(|i| (format!("o{i:06}"), "t2", Some(BASE_TS + i as i64 * 1000)))
        .collect();
    other.push(("tie_e".into(), "t2", tie_ts));
    insert_rows(&store, &rows);
    insert_rows(&store, &other);

    let pages = walk(&store, "t1", limit);
    assert_eq!(pages.len(), total / limit + 1);
    let (last, full) = pages.split_last().unwrap();
    assert!(full.iter().all(|p| p.dated_rows == limit && !p.reached_start));
    assert_eq!(last.dated_rows, total % limit);
    assert!(last.reached_start, "a short page means the start was reached");

    let first_boundary: Vec<&str> = pages[0].rows[..2]
        .iter()
        .chain(pages[1].rows[pages[1].rows.len() - 2..].iter())
        .map(|m| m.msg_id.as_str())
        .collect();
    assert!(
        pages[0].rows[..2].iter().all(|m| m.ts == pages[1].rows.last().unwrap().ts),
        "the 4 same-ts rows must straddle the first page boundary: {first_boundary:?}"
    );

    let mut seen = HashSet::new();
    let mut ordered = Vec::new();
    for page in pages.iter().rev() {
        for m in &page.rows {
            assert_eq!(m.thread_id, "t1", "rows of another thread leaked into the walk");
            assert!(seen.insert(m.msg_id.clone()), "row {} read twice", m.msg_id);
            ordered.push((m.ts, m.msg_id.clone()));
        }
    }
    assert_eq!(seen.len(), total, "every row exactly once");
    assert!(
        ordered.windows(2).all(|w| w[0].0 <= w[1].0),
        "concatenated pages must be ascending by ts"
    );
    let ties: Vec<&str> = ordered
        .iter()
        .filter(|(ts, _)| Some(*ts) == tie_ts)
        .map(|(_, id)| id.as_str())
        .collect();
    assert_eq!(
        ties,
        ["tie_d", "tie_c", "tie_b", "tie_a"],
        "same-ts rows keep their storage order (rowid), whatever their msg_id"
    );
}

#[test]
fn exact_multiple_ends_with_an_empty_reached_start_page() {
    let store = MessageStore::open(":memory:").unwrap();
    let rows: Vec<(String, &str, Option<i64>)> = (0..594)
        .map(|i| (format!("m{i:04}"), "t1", Some(BASE_TS + i as i64)))
        .collect();
    insert_rows(&store, &rows);
    let pages = walk(&store, "t1", 297);
    assert_eq!(pages.len(), 3);
    assert!(!pages[1].reached_start);
    assert!(pages[2].rows.is_empty() && pages[2].reached_start);
    assert_eq!(pages[2].next_cursor, None);
}

#[test]
fn undated_rows_come_once_with_the_first_page_only() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut rows: Vec<(String, &str, Option<i64>)> = (0..700)
        .map(|i| (format!("m{i:04}"), "t1", Some(BASE_TS + i as i64)))
        .collect();
    rows.push(("z_null".into(), "t1", None));
    rows.push(("z_zero".into(), "t1", Some(0)));
    rows.push(("z_negative".into(), "t1", Some(-5)));
    rows.push(("other_null".into(), "t2", None));
    insert_rows(&store, &rows);

    let undated: i64 = store
        .conn
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE thread_id = 't1' AND (ts IS NULL OR ts <= 0)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(undated, 3);

    let pages = walk(&store, "t1", 300);
    let first_ids: Vec<&str> = pages[0].rows[..3].iter().map(|m| m.msg_id.as_str()).collect();
    assert_eq!(first_ids, ["z_null", "z_negative", "z_zero"]);
    assert!(pages[0].rows[..3].iter().all(|m| m.ts <= 0));
    assert_eq!(pages[0].dated_rows, 300, "undated rows do not count against the limit");
    for page in &pages[1..] {
        assert!(page.rows.iter().all(|m| m.ts > 0), "undated rows only on the first page");
    }
    let all: Vec<&str> = pages
        .iter()
        .flat_map(|p| p.rows.iter().map(|m| m.msg_id.as_str()))
        .collect();
    assert_eq!(all.len(), 703);
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), 703);
    assert!(!all.contains(&"other_null"));
}

fn message_fingerprints(thread: &Thread) -> Vec<(String, String, i64, String, bool)> {
    let mut v: Vec<_> = thread
        .messages
        .iter()
        .map(|m| {
            (
                m.id.clone(),
                m.text.clone(),
                m.ts,
                m.sender.clone(),
                m.is_outgoing,
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn paging_to_the_start_hydrates_the_same_messages_as_the_old_window() {
    let store = MessageStore::open(":memory:").unwrap();
    let mut rows: Vec<(String, &str, Option<i64>)> = (0..1_000)
        .map(|i| {
            let ts = BASE_TS + (i as i64 / 3) * 1000;
            (format!("{}", 7_000_000 + i), "g1", Some(ts))
        })
        .collect();
    rows.push(("8000001".into(), "g1", Some(0)));
    rows.push(("x1".into(), "g2", Some(BASE_TS)));
    insert_rows(&store, &rows);

    let mut old = Thread {
        id: "g1".into(),
        is_group: true,
        ..Default::default()
    };
    store.hydrate_single_thread(&mut old, 5_000).unwrap();

    let mut paged = Thread {
        id: "g1".into(),
        is_group: true,
        ..Default::default()
    };
    let mut cursor = None;
    let mut calls = 0;
    loop {
        let info = store
            .hydrate_history_page(&mut paged, cursor.as_ref(), 97)
            .unwrap();
        calls += 1;
        if info.reached_start {
            break;
        }
        cursor = info.next_cursor;
        assert!(calls < 100);
    }
    assert_eq!(calls, 1_000 / 97 + 1);
    assert_eq!(old.messages.len(), 1_001);
    assert_eq!(message_fingerprints(&old), message_fingerprints(&paged));
    assert!(
        paged.messages.windows(2).all(|w| w[0].ts <= w[1].ts),
        "hydrated thread stays sorted by ts"
    );
}

fn cursor(ts: i64, rowid: i64) -> HistoryCursor {
    HistoryCursor { ts, rowid }
}

fn delivery(read: HistoryDbRead, have: usize) -> HistoryReadDelivery {
    HistoryReadDelivery {
        read,
        have,
        coverage: 0,
        read_oldest: None,
        reached_start: false,
        walked_oldest: None,
    }
}

#[test]
fn only_explicit_load_more_with_a_trusted_cursor_reads_a_page() {
    let st = HistoryCursorState {
        cursor: cursor(50, 10),
        gui_have: 400,
        coverage: 0,
    };
    assert_eq!(
        plan_history_db_read(true, true, 420, 0, 0, Some(&st)),
        HistoryDbRead::Page {
            before: cursor(50, 10),
            limit: HISTORY_PAGE_ROWS
        }
    );
    assert_eq!(
        plan_history_db_read(true, false, 420, 0, 0, Some(&st)),
        HistoryDbRead::Window { limit: 720 },
        "opening a thread keeps the window read"
    );
    assert_eq!(
        plan_history_db_read(true, true, 399, 0, 0, Some(&st)),
        HistoryDbRead::Window { limit: 699 },
        "the GUI dropped rows: the cursor is not trusted"
    );
    assert_eq!(
        plan_history_db_read(false, true, 420, 0, 0, Some(&st)),
        HistoryDbRead::Window { limit: 720 },
        "rollback switch restores the window read"
    );
    assert_eq!(
        plan_history_db_read(true, true, 420, 0, 0, None),
        HistoryDbRead::Window { limit: 720 }
    );
}

#[test]
fn cursor_follows_the_last_row_read_not_ram() {
    let page = HistoryDbRead::Page {
        before: cursor(50, 10),
        limit: 300,
    };
    let mut d = delivery(page.clone(), 400);
    d.read_oldest = Some(cursor(20, 3));
    let next = next_history_cursor_state(d).unwrap();
    assert_eq!(
        next,
        HistoryCursorState {
            cursor: cursor(20, 3),
            gui_have: 400,
            coverage: 0
        },
        "advances to the oldest row read, even if merging added fewer messages"
    );

    let mut empty = delivery(page, 400);
    empty.reached_start = true;
    assert_eq!(
        next_history_cursor_state(empty.clone()).map(|s| s.cursor),
        Some(cursor(50, 10)),
        "an empty page keeps the cursor"
    );
    empty.walked_oldest = Some(cursor(5, 1));
    assert_eq!(
        next_history_cursor_state(empty.clone()).map(|s| s.cursor),
        Some(cursor(5, 1)),
        "rows a cloud walk persisted below the start were delivered: skip past them"
    );
    empty.reached_start = false;
    assert_eq!(
        next_history_cursor_state(empty).map(|s| s.cursor),
        Some(cursor(50, 10)),
        "without proof that nothing else is stored below, a walk never lowers the cursor"
    );

    let window = HistoryDbRead::Window { limit: 700 };
    let mut w = delivery(window.clone(), 400);
    w.read_oldest = Some(cursor(60, 20));
    assert_eq!(
        next_history_cursor_state(w).map(|s| s.cursor),
        Some(cursor(60, 20)),
        "a window read restarts the cursor at the window bottom"
    );
    assert_eq!(
        next_history_cursor_state(delivery(window.clone(), 400)),
        None,
        "no dated row read: forget the cursor"
    );
    let mut cloud_only = delivery(window, 0);
    cloud_only.reached_start = true;
    cloud_only.walked_oldest = Some(cursor(7, 2));
    assert_eq!(
        next_history_cursor_state(cloud_only).map(|s| s.cursor),
        Some(cursor(7, 2)),
        "an empty store filled by a cloud walk starts the cursor at the walked rows"
    );

    assert!(cursor(50, 5) < cursor(50, 10), "same ts compares by rowid");
    assert_eq!(cursor(50, 10).older(cursor(50, 5)), cursor(50, 5));
}

/// GUI rows as a set of stored ids, fed by the same plan/read/cursor steps as the worker.
struct SimGui {
    held: std::collections::BTreeSet<String>,
    state: Option<HistoryCursorState>,
}

impl SimGui {
    fn load(&mut self, store: &MessageStore, thread: &str, user_initiated: bool) -> HistoryDbRead {
        let have = self.held.len();
        let coverage = zalo_rust::history_coverage::generation(thread);
        let read = plan_history_db_read(true, user_initiated, have, coverage, 0, self.state.as_ref());
        let page = match &read {
            HistoryDbRead::Window { limit } => store.history_page(thread, None, *limit).unwrap(),
            HistoryDbRead::Page { before, limit } => {
                store.history_page(thread, Some(before), *limit).unwrap()
            }
        };
        self.held.extend(page.rows.iter().map(|r| r.msg_id.clone()));
        self.state = next_history_cursor_state(HistoryReadDelivery {
            read: read.clone(),
            have,
            coverage,
            read_oldest: page.next_cursor,
            reached_start: page.reached_start,
            walked_oldest: None,
        });
        read
    }
}

#[test]
fn a_gui_trim_stops_the_cursor_even_after_new_messages_lift_the_count() {
    let thread = "coverage-gap-g1";
    let store = MessageStore::open(":memory:").unwrap();
    let row = |i: i64| (format!("{}", 5_000_000 + i), thread, Some(BASE_TS + i * 1000));
    insert_rows(&store, &(0..3_000).map(row).collect::<Vec<_>>());
    let mut gui = SimGui {
        held: Default::default(),
        state: None,
    };
    assert!(!gui.load(&store, thread, false).is_page(), "opening reads a window");
    assert!(gui.load(&store, thread, true).is_page());
    assert!(gui.load(&store, thread, true).is_page());
    assert_eq!(gui.held.len(), 1_100);

    let newest_600: std::collections::BTreeSet<String> =
        (2_400..3_000).map(|i| row(i).0).collect();
    gui.held = newest_600;
    zalo_rust::history_coverage::note_changed(thread);

    insert_rows(&store, &(3_000..3_600).map(row).collect::<Vec<_>>());
    gui.held.extend((3_000..3_600).map(|i| row(i).0));
    assert!(gui.held.len() >= gui.state.as_ref().unwrap().gui_have, "the count alone looks safe");
    let stale = plan_history_db_read(
        true,
        true,
        gui.held.len(),
        gui.state.as_ref().unwrap().coverage,
        0,
        gui.state.as_ref(),
    );
    assert!(stale.is_page(), "without the generation the old cursor would be used");

    assert!(!gui.load(&store, thread, true).is_page(), "the trim forces a window read");
    let oldest = (0..3_600)
        .find(|&i| gui.held.contains(&row(i).0))
        .unwrap();
    assert!(
        (oldest..3_600).all(|i| gui.held.contains(&row(i).0)),
        "every stored row from the GUI's oldest to its newest is held"
    );
    assert!(gui.load(&store, thread, true).is_page(), "paging resumes after the window");
}
