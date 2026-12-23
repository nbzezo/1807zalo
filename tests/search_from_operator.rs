//! `from:` search through the `sender_names` table (schema step 14): same hits, in the same
//! order, as the old substring scan on `sender_name`, without scanning `messages`.

use zalo_rust::store::{parse_search_query, MessageStore, StoredMessage};

fn msg(id: &str, thread: &str, sender_id: &str, sender: &str, text: &str, ts: i64) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: sender_id.into(),
        sender_name: sender.into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: false,
        raw_json: "{}".into(),
    }
}

fn seeded() -> MessageStore {
    let mut store = MessageStore::open(":memory:").unwrap();
    let rows = [
        msg("1", "t1", "u1", "Nguyễn Văn Hùng", "chào buổi sáng", 1_000),
        msg("2", "t1", "u2", "Người gửi 42", "báo cáo nguyen hue", 2_000),
        msg("3", "t2", "u3", "Người gửi 142", "nguyen hue quận 1", 3_000),
        msg("4", "t2", "u1", "Hùng (mới)", "đổi tên rồi", 4_000),
        msg("5", "t3", "", "Khách 50%_off\\x", "tin lạ", 5_000),
        msg("6", "t3", "", "", "không tên", 6_000),
        msg("7", "t1", "u4", "ĐỨC ANH", "chữ hoa", 7_000),
        msg("8", "t1", "u2", "Người gửi 42", "#hop tuần sau", 8_000),
    ];
    for row in &rows {
        store.upsert_message(row).unwrap();
    }
    store
}

fn ids(hits: &[StoredMessage]) -> Vec<String> {
    hits.iter().map(|m| m.msg_id.clone()).collect()
}

const QUERIES: &[&str] = &[
    "from:42",
    "from:gửi",
    "from:hùng",
    "from:hung",
    "from:HÙNG",
    "from:Đức",
    "from:đức",
    "from:50%",
    "from:%",
    "from:_",
    "from:off\\x",
    "from:\\",
    "from:khongcoai",
    "from:42 nguyen",
    "from:gửi nguyen hue",
    "from:gửi in:t2",
    "from:gửi before:1970-01-01",
    "from:42 #hop",
    "from:gửi \"quận 1\"",
];

#[test]
fn from_matches_the_old_substring_scan_exactly() {
    let store = seeded();
    assert!(store.has_sender_names());
    let new: Vec<Vec<String>> = QUERIES
        .iter()
        .map(|q| ids(&store.search_messages_advanced(&parse_search_query(q), 25).unwrap()))
        .collect();
    store.conn.execute_batch("DROP TABLE sender_names").unwrap();
    assert!(!store.has_sender_names());
    for (query, fast) in QUERIES.iter().zip(&new) {
        let old = ids(&store.search_messages_advanced(&parse_search_query(query), 25).unwrap());
        assert_eq!(fast, &old, "{query}");
    }
    assert_eq!(new[0], ["8", "3", "2"], "a substring, newest first");
    assert_eq!(new[12], Vec::<String>::new());
}

#[test]
fn from_reads_the_sender_index_not_the_whole_table() {
    let store = seeded();
    let plan: Vec<String> = {
        let mut stmt = store
            .conn
            .prepare(
                "EXPLAIN QUERY PLAN SELECT msg_id FROM messages WHERE 1 = 1 \
                 AND sender_name IN (SELECT name FROM sender_names WHERE LOWER(name) LIKE LOWER(?) ESCAPE '\\') \
                 ORDER BY ts DESC LIMIT 25",
            )
            .unwrap();
        stmt.query_map(["%42%"], |row| row.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert!(plan.iter().any(|step| step.contains("idx_messages_sender_name_ts")), "{plan:?}");
    assert!(!plan.iter().any(|step| step.starts_with("SCAN messages")), "{plan:?}");
}

fn names(store: &MessageStore) -> Vec<String> {
    let mut stmt = store.conn.prepare("SELECT name FROM sender_names ORDER BY name").unwrap();
    stmt.query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn triggers_keep_the_names_current_and_skip_unchanged_rows() {
    let mut store = MessageStore::open(":memory:").unwrap();
    store.upsert_message(&msg("1", "t1", "u1", "Lan", "a", 1_000)).unwrap();
    store.upsert_message(&msg("2", "t1", "", "", "b", 2_000)).unwrap();
    assert_eq!(names(&store), ["Lan"], "empty names stay out");

    store.conn.execute("UPDATE messages SET sender_name = 'Lan Anh' WHERE msg_id = '1'", []).unwrap();
    assert_eq!(names(&store), ["Lan", "Lan Anh"], "a rename adds the new name, the old one stays");
    let hits = store.search_messages_advanced(&parse_search_query("from:anh"), 25).unwrap();
    assert_eq!(ids(&hits), ["1"]);
    assert!(store.search_messages_advanced(&parse_search_query("from:lan"), 25).unwrap().len() == 1);

    store.conn.execute("UPDATE messages SET text = 'c' WHERE msg_id = '1'", []).unwrap();
    store.conn.execute("UPDATE messages SET sender_name = 'Lan Anh' WHERE msg_id = '1'", []).unwrap();
    assert_eq!(names(&store), ["Lan", "Lan Anh"], "an unchanged name adds nothing");
}

#[test]
fn step_14_backfills_names_of_an_older_database() {
    let store = seeded();
    store
        .conn
        .execute_batch(
            "DROP TRIGGER sender_names_ai; DROP TRIGGER sender_names_au;
             DROP INDEX idx_messages_sender_name_ts; DROP TABLE sender_names;
             DROP INDEX idx_messages_unread_num;
             PRAGMA user_version = 13;",
        )
        .unwrap();
    let report = store.migrate().unwrap();
    assert_eq!((report.from, report.to), (13, zalo_rust::store_migration::SCHEMA_VERSION));
    assert!(report.backup.is_none());
    assert_eq!(names(&store).len(), 6, "every distinct non-empty name");
    let unread_index: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'idx_messages_unread_num'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(unread_index, 1, "step 14 also adds the unread index");
    let hits = store.search_messages_advanced(&parse_search_query("from:42"), 25).unwrap();
    assert_eq!(ids(&hits), ["8", "3", "2"]);
}
