//! Jump to a stored message that is not in RAM (wave 4c.2): target lookup by every id kind,
//! duplicate ids, missing targets, the 3 000-row cap, late replies, and the merged block.

use std::collections::HashSet;

use zalo_rust::chat::Thread;
use zalo_rust::history_jump::{
    anchor_ids, collapse_candidates, count_between, find_target, load_around, plan_block,
    BlockPlan, JumpOutcome, JumpState, TargetLookup, TargetRow, COUNT_BETWEEN_SQL,
    FIND_TARGET_SQL, JUMP_CONTEXT_ROWS, JUMP_MAX_ROWS,
};
use zalo_rust::store::{HistoryCursor, MessageStore};

const BASE_TS: i64 = 1_700_000_000_000;

/// `(msg_id, thread_id, cli_msg_id, ts)`.
type Row<'a> = (String, &'a str, &'a str, i64);

fn insert(store: &MessageStore, rows: &[Row<'_>]) {
    store.conn.execute_batch("BEGIN").unwrap();
    {
        let mut stmt = store
            .conn
            .prepare(
                "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json, cli_msg_id)
                 VALUES (?1, ?2, 'u1', 'Alice', ?3, 'webchat', ?4, 0, '{}', ?5)",
            )
            .unwrap();
        for (id, thread, cli, ts) in rows {
            stmt.execute(rusqlite::params![id, thread, format!("tin {id}"), ts, cli])
                .unwrap();
        }
    }
    store.conn.execute_batch("COMMIT").unwrap();
}

/// `count` rows of `thread`, ids `7000000 + i`, one second apart, oldest first.
fn seed(store: &MessageStore, thread: &str, count: usize) {
    let rows: Vec<Row<'_>> = (0..count)
        .map(|i| (id(i), thread, "", BASE_TS + i as i64 * 1000))
        .collect();
    insert(store, &rows);
}

fn id(i: usize) -> String {
    format!("{}", 7_000_000 + i)
}

/// The GUI after opening a thread: its newest `n` stored rows.
fn gui_with_newest(store: &MessageStore, thread: &str, n: usize) -> Thread {
    let mut t = Thread {
        id: thread.into(),
        is_group: true,
        ..Default::default()
    };
    store.hydrate_history_page(&mut t, None, n).unwrap();
    t
}

fn ids(thread: &Thread) -> Vec<String> {
    thread.messages.iter().map(|m| m.id.clone()).collect()
}

fn found_rowid(lookup: TargetLookup) -> i64 {
    match lookup {
        TargetLookup::Found(row) => row.cursor.rowid,
        other => panic!("expected one target, got {other:?}"),
    }
}

fn rowid_of(store: &MessageStore, msg_id: &str) -> i64 {
    store
        .conn
        .query_row("SELECT rowid FROM messages WHERE msg_id = ?1", [msg_id], |r| r.get(0))
        .unwrap()
}

#[test]
fn target_is_found_by_msg_id_client_id_and_local_echo() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            ("9001".into(), "g1", "", BASE_TS),
            ("9002".into(), "g1", "555", BASE_TS + 1000),
            ("out_777".into(), "g1", "", BASE_TS + 2000),
        ],
    );
    assert_eq!(found_rowid(find_target(&store, "g1", "9001").unwrap()), rowid_of(&store, "9001"));
    assert_eq!(found_rowid(find_target(&store, "g1", "555").unwrap()), rowid_of(&store, "9002"));
    assert_eq!(found_rowid(find_target(&store, "g1", "777").unwrap()), rowid_of(&store, "out_777"));
}

#[test]
fn echo_and_server_row_of_one_message_count_once() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            ("out_555".into(), "g1", "", BASE_TS),
            ("9002".into(), "g1", "555", BASE_TS + 1000),
        ],
    );
    match find_target(&store, "g1", "555").unwrap() {
        TargetLookup::Found(row) => assert_eq!(row.msg_id, "out_555", "the block starts at the oldest row"),
        other => panic!("expected one message, got {other:?}"),
    }
    let row = TargetRow {
        msg_id: "9002".into(),
        cli_msg_id: "555".into(),
        cursor: HistoryCursor { ts: 5, rowid: 2 },
    };
    assert!(
        matches!(collapse_candidates(vec![row.clone(), row]), TargetLookup::Found(_)),
        "the same row read twice is one candidate"
    );
}

#[test]
fn two_messages_sharing_an_id_are_ambiguous() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            ("4242".into(), "g1", "", BASE_TS),
            ("9002".into(), "g1", "4242", BASE_TS + 1000),
        ],
    );
    assert_eq!(find_target(&store, "g1", "4242").unwrap(), TargetLookup::Ambiguous);
    assert!(matches!(load_around(&store, "g1", "4242", &[]), JumpOutcome::Ambiguous));
}

#[test]
fn missing_targets_and_other_conversations_do_not_match() {
    let store = MessageStore::open(":memory:").unwrap();
    insert(
        &store,
        &[
            ("9001".into(), "g2", "555", BASE_TS),
            ("9003".into(), "g1", "", BASE_TS),
        ],
    );
    assert_eq!(find_target(&store, "g1", "9001").unwrap(), TargetLookup::Missing);
    assert_eq!(find_target(&store, "g1", "555").unwrap(), TargetLookup::Missing);
    assert_eq!(find_target(&store, "g1", "").unwrap(), TargetLookup::Missing);
    assert_eq!(find_target(&store, "g1", "000").unwrap(), TargetLookup::Missing);
    assert!(matches!(load_around(&store, "g1", "123", &[]), JumpOutcome::Missing));
}

#[test]
fn block_joins_the_target_to_the_gui_rows_without_gaps_or_duplicates() {
    let store = MessageStore::open(":memory:").unwrap();
    seed(&store, "g1", 5_000);
    seed_other(&store);
    let mut gui = gui_with_newest(&store, "g1", 300);
    let anchors = anchor_ids(&gui.messages);
    assert_eq!(anchors.first(), Some(&id(4_700)), "oldest GUI message first");

    let target = 3_000;
    let JumpOutcome::Loaded { thread, rows } = load_around(&store, "g1", &id(target), &anchors) else {
        panic!("expected a block");
    };
    assert_eq!(rows, (4_700 - target) + JUMP_CONTEXT_ROWS);
    zalo_rust::chat::merge_thread_into(&mut gui, *thread, true);

    let got = ids(&gui);
    let unique: HashSet<&String> = got.iter().collect();
    assert_eq!(unique.len(), got.len(), "no duplicate messages");
    let expected: Vec<String> = (target - JUMP_CONTEXT_ROWS..5_000).map(id).collect();
    assert_eq!(got, expected, "contiguous from the newest row to the target minus context");
}

fn seed_other(store: &MessageStore) {
    let rows: Vec<Row<'_>> = (0..200)
        .map(|i| (format!("other{i}"), "g2", "", BASE_TS + i as i64 * 1000))
        .collect();
    insert(store, &rows);
}

#[test]
fn the_block_is_capped_at_3000_rows() {
    let store = MessageStore::open(":memory:").unwrap();
    seed(&store, "g1", 5_000);
    let gui = gui_with_newest(&store, "g1", 300);
    let anchors = anchor_ids(&gui.messages);

    let reachable = 4_700 - JUMP_MAX_ROWS;
    let JumpOutcome::Loaded { rows, thread } = load_around(&store, "g1", &id(reachable), &anchors) else {
        panic!("a target exactly 3 000 rows away still loads");
    };
    assert_eq!(rows, JUMP_MAX_ROWS, "context below the target is cut to stay within the cap");
    assert_eq!(thread.messages.first().map(|m| m.id.clone()), Some(id(reachable)));

    match load_around(&store, "g1", &id(reachable - 1), &anchors) {
        JumpOutcome::TooFar { target_ts } => assert_eq!(target_ts, BASE_TS + (reachable as i64 - 1) * 1000),
        other => panic!("expected too far, got {other:?}"),
    }
    let msg = zalo_rust::history_jump::too_far_message(BASE_TS);
    assert!(msg.starts_with("Tin nhắn gốc gửi ngày ") && msg.contains("/2023"), "{msg}");
}

#[test]
fn block_plan_sizes() {
    let t = HistoryCursor { ts: 10, rowid: 5 };
    let up = Some(HistoryCursor { ts: 20, rowid: 9 });
    assert_eq!(plan_block(t, up, 0), BlockPlan::Load { before: up, limit: 1 + JUMP_CONTEXT_ROWS });
    assert_eq!(plan_block(t, up, JUMP_MAX_ROWS - 1), BlockPlan::Load { before: up, limit: JUMP_MAX_ROWS });
    assert_eq!(plan_block(t, up, JUMP_MAX_ROWS), BlockPlan::TooFar { target_ts: 10 });
    assert_eq!(
        plan_block(HistoryCursor { ts: 0, rowid: 5 }, up, 7),
        BlockPlan::Load { before: None, limit: 1 },
        "an undated target comes with the newest page"
    );
}

#[test]
fn undated_target_loads_with_the_newest_page() {
    let store = MessageStore::open(":memory:").unwrap();
    seed(&store, "g1", 100);
    insert(&store, &[("old1".into(), "g1", "", 0)]);
    let JumpOutcome::Loaded { thread, .. } = load_around(&store, "g1", "old1", &[]) else {
        panic!("expected a block");
    };
    assert!(thread.messages.iter().any(|m| m.id == "old1"));
}

#[test]
fn without_a_stored_anchor_the_block_starts_at_the_newest_row() {
    let store = MessageStore::open(":memory:").unwrap();
    seed(&store, "g1", 1_000);
    let mut gui = gui_with_newest(&store, "g1", 100);
    let JumpOutcome::Loaded { thread, .. } = load_around(&store, "g1", &id(500), &["not-stored".into()]) else {
        panic!("expected a block");
    };
    zalo_rust::chat::merge_thread_into(&mut gui, *thread, true);
    let got = ids(&gui);
    let unique: HashSet<&String> = got.iter().collect();
    assert_eq!(unique.len(), got.len(), "rows the GUI held are merged, not duplicated");
    assert_eq!(got, (500 - JUMP_CONTEXT_ROWS..1_000).map(id).collect::<Vec<_>>());
}

#[test]
fn late_replies_are_dropped() {
    let mut state = JumpState::default();
    let first = state.begin("acc", "g1", 3, 7, "555", Some("from1".into()));
    let second = state.begin("acc", "g1", 3, 7, "556", None);
    assert!(state.finish(&first, "acc", "g1", 3, 7).is_none(), "a newer jump replaced it");
    let done = state.finish(&second, "acc", "g1", 3, 7).expect("current reply");
    assert_eq!(done.request.reference, "556");
    assert!(state.finish(&second, "acc", "g1", 3, 7).is_none(), "applied once");

    for (account, thread, epoch, coverage, why) in [
        ("acc2", "g1", 3, 7, "account switched"),
        ("acc", "g2", 3, 7, "conversation switched"),
        ("acc", "g1", 4, 7, "account epoch moved"),
        ("acc", "g1", 3, 8, "history cleared or trimmed"),
    ] {
        let r = state.begin("acc", "g1", 3, 7, "555", None);
        assert!(state.finish(&r, account, thread, epoch, coverage).is_none(), "{why}");
        assert!(state.pending().is_none(), "{why}: the jump ended");
    }

    let r = state.begin("acc", "g1", 3, 7, "555", Some("from".into()));
    assert_eq!(state.finish(&r, "acc", "g1", 3, 7).and_then(|d| d.from), Some("from".into()));
    state.set_return_point("g1", "from");
    assert!(state.return_point("g2").is_none());
    assert_eq!(state.take_return_point().map(|p| p.reference), Some("from".into()));
    assert!(state.return_point("g1").is_none());
}

#[test]
fn count_between_is_exclusive_and_per_thread() {
    let store = MessageStore::open(":memory:").unwrap();
    seed(&store, "g1", 50);
    seed_other(&store);
    let at = |i: usize| HistoryCursor {
        ts: BASE_TS + i as i64 * 1000,
        rowid: rowid_of(&store, &id(i)),
    };
    assert_eq!(count_between(&store, "g1", at(10), Some(at(20))).unwrap(), 9);
    assert_eq!(count_between(&store, "g1", at(10), None).unwrap(), 39);
}

fn query_plan(store: &MessageStore, sql: &str, params: &[&dyn rusqlite::ToSql]) -> String {
    let mut stmt = store.conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let rows: Vec<String> = stmt
        .query_map(params, |r| r.get::<_, String>(3))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows.join(" | ")
}

#[test]
fn lookups_use_indexes() {
    let store = MessageStore::open(":memory:").unwrap();
    let find = query_plan(&store, FIND_TARGET_SQL, &[&"g1", &"555"]);
    assert!(!find.contains("SCAN messages"), "{find}");
    assert!(find.contains("idx_messages_thread_cli"), "{find}");
    let count = query_plan(&store, COUNT_BETWEEN_SQL, &[&"g1", &1_i64, &1_i64, &2_i64, &2_i64]);
    assert!(count.contains("idx_thread_ts"), "{count}");
    assert!(!count.contains("SCAN messages"), "{count}");
}
