//! `storage_stats` (behind the `db_stats` tool) reports page and row figures only, and sees the
//! free pages a delete leaves behind.

use zalo_rust::store::{MessageStore, StoredMessage};

#[test]
fn reports_rows_and_free_pages_without_content() {
    let mut store = MessageStore::open(":memory:").unwrap();
    for i in 0..400 {
        store
            .upsert_message(&StoredMessage {
                msg_id: format!("{}", 7_000_000_000u64 + i),
                thread_id: "bí-mật-thread".into(),
                sender_id: "s".into(),
                sender_name: "Tên riêng".into(),
                text: format!("nội dung riêng tư {i} {}", "x".repeat(400)),
                msg_type: "webchat".into(),
                ts: i as i64,
                is_outgoing: false,
                raw_json: "{}".into(),
            })
            .unwrap();
    }
    let before = zalo_rust::storage_stats::read(&store.conn).unwrap();
    assert!(before.rows.contains(&("messages", 400)));
    assert!(before.rows.contains(&("messages_fts", 400)));
    store.conn.execute("DELETE FROM messages", []).unwrap();
    let after = zalo_rust::storage_stats::read(&store.conn).unwrap();
    assert!(after.rows.contains(&("messages", 0)));
    assert!(after.freelist_count > before.freelist_count, "{before:?} {after:?}");
    assert!(after.free_percent() > 0.0 && after.free_percent() <= 100.0);
    assert_eq!(after.free_bytes(), after.freelist_count * after.page_size);
    for line in after.report_lines() {
        assert!(!line.contains("riêng") && !line.contains("bí-mật"), "{line}");
        let (name, value) = line.split_once('=').unwrap();
        assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{line}");
        assert!(value.parse::<f64>().is_ok(), "{line}");
    }
}

/// The unread design (Đợt 4, A3) leaves numeric ids longer than 18 digits uncounted: the report
/// says how long the stored numeric ids are, and how many exceed 18 digits, without printing any.
#[test]
fn reports_numeric_message_id_lengths_without_ids() {
    let store = MessageStore::open(":memory:").unwrap();
    let ids = ["7100000000001", "0000000000000000000123", "out_cli_99", "", "12345678901234567890"];
    for (i, id) in ids.iter().enumerate() {
        store
            .conn
            .execute(
                "INSERT INTO messages (msg_id, thread_id, text, ts, is_outgoing) VALUES (?1, 't', 'x', ?2, 0)",
                rusqlite::params![id, i as i64],
            )
            .unwrap();
    }
    let stats = zalo_rust::storage_stats::read(&store.conn).unwrap();
    assert_eq!(stats.numeric_msg_id_max_len, 22);
    assert_eq!(stats.numeric_msg_ids_too_long, 2);
    let lines = stats.report_lines();
    assert!(lines.contains(&"numeric_msg_id_max_len=22".to_string()), "{lines:?}");
    assert!(lines.contains(&"numeric_msg_ids_too_long=2".to_string()), "{lines:?}");
    for line in &lines {
        assert!(!line.contains("7100000000001") && !line.contains("out_cli"), "{line}");
    }

    let empty = MessageStore::open(":memory:").unwrap();
    let stats = zalo_rust::storage_stats::read(&empty.conn).unwrap();
    assert_eq!((stats.numeric_msg_id_max_len, stats.numeric_msg_ids_too_long), (0, 0));
}
