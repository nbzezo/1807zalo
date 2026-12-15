//! Regressions for the FTS5 message index, unread summaries and MCP file-send path checks.

use std::path::PathBuf;
use zalo_rust::api_mcp::resolve_mcp_send_file;
use zalo_rust::store::{
    fts_match_expression, parse_search_query, MessageStore, StoredMessage, StoredThread,
};

fn memory_store() -> MessageStore {
    MessageStore::open(":memory:").unwrap()
}

fn msg(id: &str, thread: &str, sender: &str, text: &str, ts: i64, outgoing: bool) -> StoredMessage {
    StoredMessage {
        msg_id: id.into(),
        thread_id: thread.into(),
        sender_id: format!("{sender}_id"),
        sender_name: sender.into(),
        text: text.into(),
        msg_type: "webchat".into(),
        ts,
        is_outgoing: outgoing,
        raw_json: "{}".into(),
    }
}

fn texts(hits: &[StoredMessage]) -> Vec<&str> {
    hits.iter().map(|m| m.text.as_str()).collect()
}

#[test]
fn match_expression_folds_d_and_quotes_prefix_terms() {
    assert_eq!(
        fts_match_expression("Đường  phố!", None).as_deref(),
        Some("\"dường\"* AND \"phố\"*")
    );
    assert_eq!(
        fts_match_expression("hop \"OR\" 1", Some("body")).as_deref(),
        Some("body : (\"hop\"* AND \"OR\"* AND \"1\"*)")
    );
    assert_eq!(fts_match_expression("  ?? -- ", None), None);
}

#[test]
fn fts_index_is_created_backfilled_and_kept_in_sync() {
    let mut store = memory_store();
    assert!(store.has_fts_index());

    store
        .upsert_message(&msg("1001", "t1", "Lan", "Hẹn gặp ở đường Nguyễn Huệ nhé", 1_000, false))
        .unwrap();
    store
        .upsert_message(&msg("1002", "t1", "Minh", "Báo cáo quý ba đã xong", 2_000, true))
        .unwrap();
    store
        .upsert_message(&msg("1003", "t2", "Đức", "ok", 3_000, false))
        .unwrap();

    // Diacritic-insensitive, word-prefix and multi-word AND matching.
    assert_eq!(texts(&store.search_messages("duong nguyen", 10).unwrap()), ["Hẹn gặp ở đường Nguyễn Huệ nhé"]);
    assert_eq!(texts(&store.search_messages("bao cao", 10).unwrap()), ["Báo cáo quý ba đã xong"]);
    assert_eq!(texts(&store.search_messages("ngu", 10).unwrap()), ["Hẹn gặp ở đường Nguyễn Huệ nhé"]);
    // Sender names are indexed too (with `đ` folding).
    assert_eq!(texts(&store.search_messages("duc", 10).unwrap()), ["ok"]);

    // Mid-word substrings still match through the LIKE fallback.
    assert_eq!(texts(&store.search_messages("áo cá", 10).unwrap()), ["Báo cáo quý ba đã xong"]);

    // Edits re-index; deletes drop the row.
    store
        .conn
        .execute("UPDATE messages SET text = 'Đã đổi lịch họp' WHERE msg_id = '1002'", [])
        .unwrap();
    assert!(store.search_messages("bao cao", 10).unwrap().is_empty());
    assert_eq!(texts(&store.search_messages("doi lich", 10).unwrap()), ["Đã đổi lịch họp"]);
    store
        .conn
        .execute("DELETE FROM messages WHERE msg_id = '1001'", [])
        .unwrap();
    assert!(store.search_messages("nguyen hue", 10).unwrap().is_empty());
    let fts_rows: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM messages_fts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fts_rows, 2);

    store.rebuild_fts().unwrap();
    assert_eq!(texts(&store.search_messages("doi lich", 10).unwrap()), ["Đã đổi lịch họp"]);
}

#[test]
fn fts_backfills_existing_rows_on_upgrade() {
    let store = memory_store();
    store
        .conn
        .execute_batch(
            "DROP TRIGGER messages_fts_ai; DROP TRIGGER messages_fts_ad; DROP TRIGGER messages_fts_au;
             DROP TABLE messages_fts;
             INSERT INTO messages (msg_id, thread_id, sender_name, text, ts, is_outgoing, raw_json)
             VALUES ('7', 't', 'An', 'Tiền điện tháng này', 1, 0, '{}');",
        )
        .unwrap();
    assert!(!store.has_fts_index());
    // Without the index, search keeps working through LIKE.
    assert_eq!(store.search_messages("điện", 5).unwrap().len(), 1);
    drop(store);

    // A store opened on an existing database picks the index up again (file-backed here
    // because `:memory:` cannot be reopened).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.db");
    let db = path.to_str().unwrap();
    {
        let store = MessageStore::open(db).unwrap();
        store
            .conn
            .execute_batch(
                "DROP TRIGGER messages_fts_ai; DROP TRIGGER messages_fts_ad; DROP TRIGGER messages_fts_au;
                 DROP TABLE messages_fts;
                 INSERT INTO messages (msg_id, thread_id, sender_name, text, ts, is_outgoing, raw_json)
                 VALUES ('7', 't', 'An', 'Tiền điện tháng này', 1, 0, '{}');",
            )
            .unwrap();
    }
    let store = MessageStore::open(db).unwrap();
    assert!(store.has_fts_index());
    assert_eq!(texts(&store.search_messages("tien dien", 5).unwrap()), ["Tiền điện tháng này"]);
}

#[test]
fn advanced_search_uses_fts_for_words_and_keeps_operators() {
    let mut store = memory_store();
    store.upsert_message(&msg("1", "t1", "Lan", "Gửi hóa đơn tiền nước", 10, false)).unwrap();
    store.upsert_message(&msg("2", "t2", "Minh", "Hóa đơn điện đã trả", 20, false)).unwrap();

    let hits = store
        .search_messages_advanced(&parse_search_query("hoa don"), 10)
        .unwrap();
    assert_eq!(texts(&hits), ["Hóa đơn điện đã trả", "Gửi hóa đơn tiền nước"]);

    let hits = store
        .search_messages_advanced(&parse_search_query("hoa don from:Lan"), 10)
        .unwrap();
    assert_eq!(texts(&hits), ["Gửi hóa đơn tiền nước"]);

    let hits = store
        .search_messages_advanced(&parse_search_query("ước"), 10)
        .unwrap();
    assert_eq!(texts(&hits), ["Gửi hóa đơn tiền nước"], "substring fallback");
}

#[test]
fn unread_threads_follow_numeric_read_points() {
    let mut store = memory_store();
    for (tid, name, group, read) in [
        ("u1", "Lan", false, "1000"),
        ("nhomA", "Nhóm dự án", true, "99"),
        ("u3", "Không mốc đọc", false, ""),
        ("u4", "Đã đọc hết", false, "5000"),
    ] {
        store
            .upsert_thread(&StoredThread {
                thread_id: tid.into(),
                name: name.into(),
                is_group: group,
                last_read_msg_id: read.into(),
                ..Default::default()
            })
            .unwrap();
    }
    store.upsert_message(&msg("999", "u1", "Lan", "cũ", 1, false)).unwrap();
    store.upsert_message(&msg("1000", "u1", "Lan", "đã đọc", 2, false)).unwrap();
    store.upsert_message(&msg("1001", "u1", "Lan", "mới 1", 3, false)).unwrap();
    store.upsert_message(&msg("1002", "u1", "Tôi", "tôi trả lời", 4, true)).unwrap();
    store.upsert_message(&msg("1003", "u1", "Lan", "mới 2", 5, false)).unwrap();
    // `100` > `99` numerically even though "100" < "99" as text.
    store.upsert_message(&msg("100", "nhomA", "Hà", "họp lúc 9h", 9, false)).unwrap();
    store.upsert_message(&msg("2000", "u3", "X", "không tính", 7, false)).unwrap();
    store.upsert_message(&msg("4999", "u4", "Y", "đã đọc", 8, false)).unwrap();

    let unread = store.list_unread_threads(10).unwrap();
    let ids: Vec<&str> = unread.iter().map(|u| u.thread_id.as_str()).collect();
    assert_eq!(ids, ["nhomA", "u1"]);
    assert_eq!(unread[0].unread_count, 1);
    assert!(unread[0].is_group);
    assert_eq!(unread[0].latest_text, "họp lúc 9h");
    assert_eq!(unread[1].unread_count, 2);
    assert_eq!(unread[1].latest_text, "mới 2");
    assert_eq!(unread[1].latest_sender, "Lan");

    assert_eq!(store.list_unread_threads(1).unwrap().len(), 1);

    store.set_thread_read("u1", "1003").unwrap();
    let ids: Vec<String> = store
        .list_unread_threads(10)
        .unwrap()
        .into_iter()
        .map(|u| u.thread_id)
        .collect();
    assert_eq!(ids, ["nhomA"]);

    assert_eq!(
        store.latest_server_message("u1").unwrap(),
        Some(("1003".to_string(), false))
    );
    assert_eq!(
        store.latest_server_message("nhomA").unwrap(),
        Some(("100".to_string(), true))
    );
    assert_eq!(store.latest_server_message("missing").unwrap(), None);
}

#[test]
fn send_file_paths_are_confined_to_allowed_roots() {
    let sandbox = tempfile::tempdir().unwrap();
    let allowed = sandbox.path().join("gui_di");
    let outside = sandbox.path().join("rieng_tu");
    let data_dir = sandbox.path().join("data");
    for dir in [&allowed, &outside, &data_dir, &data_dir.join("exports")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let write = |path: PathBuf, bytes: &[u8]| {
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let report = write(allowed.join("bao cao.pdf"), b"%PDF-1.7");
    let empty = write(allowed.join("trong.txt"), b"");
    let session = write(allowed.join("session.json"), b"{}");
    let db = write(allowed.join("backup_history.db"), b"x");
    let secret = write(outside.join("mat_khau.txt"), b"x");
    let in_data = write(data_dir.join("ghi_chu.txt"), b"x");
    let export = write(data_dir.join("exports").join("xuat.csv"), b"a,b");

    let roots = vec![allowed.clone()];
    let ok = resolve_mcp_send_file(report.to_str().unwrap(), &roots, Some(&data_dir)).unwrap();
    assert_eq!(ok, std::fs::canonicalize(&report).unwrap());
    // Quoted paths (as pasted from Windows Explorer "Copy as path") are accepted.
    let quoted = format!("\"{}\"", report.display());
    assert!(resolve_mcp_send_file(&quoted, &roots, Some(&data_dir)).is_ok());

    let reject = |raw: &str, roots: &[PathBuf]| {
        resolve_mcp_send_file(raw, roots, Some(&data_dir)).unwrap_err()
    };
    assert!(reject(report.to_str().unwrap(), &[]).contains("CTDOZLITE_MCP_FILE_ROOTS"));
    assert!(reject("bao cao.pdf", &roots).contains("tuyệt đối"));
    assert!(reject(secret.to_str().unwrap(), &roots).contains("ngoài thư mục"));
    let traversal = allowed.join("..").join("rieng_tu").join("mat_khau.txt");
    assert!(reject(traversal.to_str().unwrap(), &roots).contains("ngoài thư mục"));
    assert!(reject(session.to_str().unwrap(), &roots).contains("nhạy cảm"));
    assert!(reject(db.to_str().unwrap(), &roots).contains("nhạy cảm"));
    assert!(reject(empty.to_str().unwrap(), &roots).contains("rỗng"));
    assert!(reject(allowed.to_str().unwrap(), &roots).contains("không phải là tệp"));
    let missing = allowed.join("khong_co.pdf");
    assert!(reject(missing.to_str().unwrap(), &roots).contains("Không tìm thấy"));
    let stream = format!("{}:an", report.display());
    assert!(reject(&stream, &roots).contains("không hợp lệ"));

    // The data directory is off-limits through a broad root, but a dedicated sub-folder works.
    let broad = vec![sandbox.path().to_path_buf()];
    assert!(reject(in_data.to_str().unwrap(), &broad).contains("ngoài thư mục"));
    assert!(resolve_mcp_send_file(export.to_str().unwrap(), &broad, Some(&data_dir)).is_err());
    let exports_root = vec![data_dir.join("exports")];
    assert!(resolve_mcp_send_file(export.to_str().unwrap(), &exports_root, Some(&data_dir)).is_ok());

    #[cfg(unix)]
    {
        let link = allowed.join("lien_ket.txt");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(reject(link.to_str().unwrap(), &roots).contains("ngoài thư mục"));
    }
}
