//! P1: re-persisting messages that are already stored unchanged must not rewrite rows or the FTS
//! index, while every real change (edit, recall, `backup_wire`, sender upgrade) still lands.

use zalo_rust::store::{MessageStore, StoredMessage};

fn memory_store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn msg(id: &str, text: &str, msg_type: &str, raw: &str, outgoing: bool) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: "t1".into(),
        sender_id: "u1".into(),
        sender_name: "Lan".into(),
        text: text.into(),
        msg_type: msg_type.into(),
        ts: 1_700_000_000_000,
        is_outgoing: outgoing,
        raw_json: raw.into(),
    }
}

fn changes(store: &MessageStore) -> i64 {
    store.conn.query_row("SELECT total_changes()", [], |r| r.get(0)).unwrap()
}

fn row(store: &MessageStore, id: &str) -> (String, String, String) {
    store
        .conn
        .query_row(
            "SELECT raw_json, msg_type, text FROM messages WHERE msg_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

fn fts_row(store: &MessageStore, id: &str) -> Vec<(String, String)> {
    let mut stmt = store
        .conn
        .prepare(
            "SELECT body, sender FROM messages_fts
             WHERE rowid = (SELECT rowid FROM messages WHERE msg_id = ?1)",
        )
        .unwrap();
    stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn au_trigger_sql(store: &MessageStore) -> String {
    store
        .conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = 'messages_fts_au'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn re_upserting_unchanged_messages_changes_no_rows() {
    let mut store = memory_store();
    let batch: Vec<StoredMessage> = (0..50)
        .map(|i| {
            msg(
                &format!("{}", 7_000_000_000i64 + i),
                &format!("Tin nhắn {i} đường phố"),
                "webchat",
                &format!("{{\"msgId\":\"{i}\",\"content\":\"x\"}}"),
                i % 2 == 0,
            )
        })
        .collect();
    for m in &batch {
        assert!(store.upsert_message(m).unwrap());
    }
    let before = changes(&store);
    for m in &batch {
        assert!(!store.upsert_message(m).unwrap());
    }
    assert_eq!(changes(&store) - before, 0, "unchanged rows must not be rewritten");
}

#[test]
fn real_changes_still_land_and_the_index_follows() {
    let mut store = memory_store();
    store.upsert_message(&msg("7000000001", "Hẹn cà phê", "webchat", "{\"a\":1}", false)).unwrap();
    store.upsert_message(&msg("7000000001", "Hẹn trà sữa", "webchat", "{\"a\":2}", false)).unwrap();
    assert_eq!(
        row(&store, "7000000001"),
        ("{\"a\":2}".into(), "webchat".into(), "Hẹn trà sữa".into())
    );
    let fts = fts_row(&store, "7000000001");
    assert_eq!(fts.len(), 1);
    assert_eq!(fts[0].0, "Hẹn trà sữa", "index follows the edit");
    assert_eq!(store.search_messages("tra sua", 5).unwrap().len(), 1);
    assert!(store.search_messages("ca phe", 5).unwrap().is_empty(), "old words leave the index");

    // A same-text re-upsert that only changes raw_json is still written.
    store.upsert_message(&msg("7000000001", "Hẹn trà sữa", "webchat", "{\"a\":3}", false)).unwrap();
    assert_eq!(row(&store, "7000000001").0, "{\"a\":3}");
    assert_eq!(fts_row(&store, "7000000001").len(), 1);
}

#[test]
fn backup_wire_and_recall_rules_give_the_same_final_values() {
    let mut store = memory_store();
    store
        .conn
        .execute(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('7000000002', 't1', 'u1', 'Lan', 'ảnh', 'chat.photo', 1, 0, '{\"backup_wire\":{\"x\":1},\"k\":1}')",
            [],
        )
        .unwrap();
    store.upsert_message(&msg("7000000002", "ảnh mới", "chat.text", "{\"k\":2}", false)).unwrap();
    let (raw, ty, text) = row(&store, "7000000002");
    assert_eq!(ty, "chat.photo", "backup_wire keeps the stored type");
    assert_eq!(text, "ảnh mới");
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["k"], 2);
    assert_eq!(v["backup_wire"]["x"], 1);
    let before = changes(&store);
    store.upsert_message(&msg("7000000002", "ảnh mới", "chat.text", "{\"k\":2}", false)).unwrap();
    assert_eq!(changes(&store) - before, 0, "a merged backup_wire row is stable on re-upsert");

    // Recalled placeholder followed by the real text.
    store
        .upsert_message(&msg("7000000003", "[Tin nhắn đã thu hồi]", "chat.undo", "{}", false))
        .unwrap();
    store.upsert_message(&msg("7000000003", "xin chào", "webchat", "{\"b\":1}", false)).unwrap();
    assert_eq!(row(&store, "7000000003").2, "[Đã thu hồi] xin chào");
    let before = changes(&store);
    store.upsert_message(&msg("7000000003", "xin chào", "webchat", "{\"b\":1}", false)).unwrap();
    assert_eq!(changes(&store) - before, 0);

    // Short recall marker on a normal row prefixes the stored text.
    store.upsert_message(&msg("7000000004", "chào bạn", "webchat", "{\"c\":1}", false)).unwrap();
    store.upsert_message(&msg("7000000004", "[Đã thu hồi]", "webchat", "{\"c\":1}", false)).unwrap();
    assert_eq!(row(&store, "7000000004").2, "[Đã thu hồi] chào bạn");
    assert_eq!(fts_row(&store, "7000000004")[0].0, "[dã thu hồi] chào bạn", "folded đ");

    // Vanished rows are never rewritten by a late copy.
    store
        .conn
        .execute(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('7000000005', 't1', 'u1', 'Lan', 'x', 'webchat', 1, 0, '{\"vanished\":true}')",
            [],
        )
        .unwrap();
    store.upsert_message(&msg("7000000005", "bản cũ", "webchat", "{\"d\":1}", false)).unwrap();
    assert_eq!(row(&store, "7000000005").0, "{\"vanished\":true}");
}

#[test]
fn an_unchanged_recalled_outgoing_row_still_clears_its_backup_media() {
    let mut store = memory_store();
    store
        .conn
        .execute_batch(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('7000000006', 't1', 'me', 'Tôi', 'ảnh', 'chat.undo', 1, 1, '{\"backup_wire\":{\"x\":1}}');
             INSERT INTO backup_media (msg_id, data, extension) VALUES ('7000000006', x'00', 'jpg');",
        )
        .unwrap();
    let mut m = msg("7000000006", "ảnh", "chat.text", "{\"backup_wire\":{\"x\":1}}", true);
    m.sender_name = "Tôi".into();
    store.upsert_message(&m).unwrap();
    let left: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM backup_media WHERE msg_id = '7000000006'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0, "the recalled row's backup media is still cleared");
}

#[test]
fn sender_upgrade_reaches_the_index_and_unchanged_text_skips_it() {
    let mut store = memory_store();
    let mut m = msg("7000000007", "báo cáo tuần", "webchat", "{\"e\":1}", false);
    m.sender_name = String::new();
    store.upsert_message(&m).unwrap();
    m.sender_name = "Nguyễn Văn An".into();
    store.upsert_message(&m).unwrap();
    let fts = fts_row(&store, "7000000007");
    assert_eq!(fts.len(), 1);
    assert_eq!(fts[0].1, "Nguyễn Văn An", "sender change reindexed");

    // A no-op write of the indexed columns leaves the FTS rows alone.
    let before = changes(&store);
    store
        .conn
        .execute("UPDATE messages SET text = text, sender_name = sender_name WHERE msg_id = '7000000007'", [])
        .unwrap();
    assert_eq!(changes(&store) - before, 1, "only the messages row itself, no FTS rewrite");
}

#[test]
fn an_old_fts_update_trigger_is_replaced_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("p1.db");
    let db = path.to_str().unwrap();
    let current = {
        let store = MessageStore::open(db).unwrap();
        let sql = au_trigger_sql(&store);
        assert!(sql.contains("WHEN OLD.text IS NOT NEW.text"), "new databases get the guard: {sql}");
        let old = sql.replace("WHEN OLD.text IS NOT NEW.text OR OLD.sender_name IS NOT NEW.sender_name", "");
        store
            .conn
            .execute_batch(&format!("DROP TRIGGER messages_fts_au; {old};"))
            .unwrap();
        assert!(!au_trigger_sql(&store).contains("WHEN OLD.text"));
        store
            .conn
            .execute(
                "INSERT INTO messages (msg_id, thread_id, sender_name, text, ts, is_outgoing, raw_json)
                 VALUES ('7000000008', 't1', 'An', 'Tiền điện', 1, 0, '{}')",
                [],
            )
            .unwrap();
        sql
    };
    let store = MessageStore::open(db).unwrap();
    assert_eq!(au_trigger_sql(&store), current, "reopening restores the guarded trigger");
    drop(store);
    let store = MessageStore::open(db).unwrap();
    assert_eq!(au_trigger_sql(&store), current, "a second open changes nothing");
    let hits = store.search_messages("tien dien", 5).unwrap();
    assert_eq!(hits.len(), 1, "the index survives the trigger swap");
}

#[test]
fn null_columns_and_raw_only_changes_keep_the_index_consistent() {
    let mut store = memory_store();
    store
        .conn
        .execute(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('7000000009', 't1', 'u1', NULL, NULL, NULL, 1, 0, '{\"f\":1}')",
            [],
        )
        .unwrap();
    store.upsert_message(&msg("7000000009", "đã có chữ", "webchat", "{\"f\":1}", false)).unwrap();
    assert_eq!(
        row(&store, "7000000009"),
        ("{\"f\":1}".into(), "webchat".into(), "đã có chữ".into()),
        "NULL columns are filled"
    );
    assert_eq!(store.search_messages("da co chu", 5).unwrap().len(), 1);

    // Only raw_json changes: the row is written, the FTS row is not rewritten.
    let before = changes(&store);
    store.upsert_message(&msg("7000000009", "đã có chữ", "webchat", "{\"f\":2}", false)).unwrap();
    assert_eq!(changes(&store) - before, 1);
    assert_eq!(row(&store, "7000000009").0, "{\"f\":2}");

    store
        .conn
        .execute("INSERT INTO messages_fts(messages_fts) VALUES('integrity-check')", [])
        .unwrap();
    let fts: i64 = store.conn.query_row("SELECT COUNT(*) FROM messages_fts", [], |r| r.get(0)).unwrap();
    let msgs: i64 = store.conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap();
    assert_eq!(fts, msgs);
}

#[test]
fn the_upsert_path_runs_its_statements_through_the_statement_cache() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/store.rs"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = src.find("    fn upsert_message_on_conn(").unwrap();
    let end = start + src[start..].find("\n    }\n").unwrap();
    let body = &src[start..end];
    assert!(!body.contains("conn.execute("), "compile-per-call execute in the upsert path");
    assert!(!body.contains(".query_row("), "compile-per-call query_row in the upsert path");
    assert!(body.contains("cached_execute(conn,") && body.contains("cached_query_row(conn,"));
}

#[test]
fn a_legacy_outgoing_row_with_null_text_still_upserts() {
    let mut store = memory_store();
    store
        .conn
        .execute(
            "INSERT INTO messages (msg_id, thread_id, sender_id, sender_name, text, msg_type, ts, is_outgoing, raw_json)
             VALUES ('7000000010', 't1', 'me', 'Tôi', NULL, 'webchat', 1, 1, '{\"g\":1}')",
            [],
        )
        .unwrap();
    let mut m = msg("7000000010", "", "webchat", "{\"g\":1}", true);
    m.sender_name = "Tôi".into();
    store.upsert_message(&m).expect("NULL text must not turn the upsert into an error");
    store.upsert_message(&msg("7000000010", "", "webchat", "{\"g\":2}", true)).unwrap();
    assert_eq!(row_raw(&store, "7000000010"), "{\"g\":2}");
}

fn row_raw(store: &MessageStore, id: &str) -> String {
    store
        .conn
        .query_row("SELECT raw_json FROM messages WHERE msg_id = ?1", [id], |r| r.get(0))
        .unwrap()
}
