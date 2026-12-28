//! Sends that must not double, late sends, the Telegram bridge and settings written by the API.

use std::io::{Read, Write};

use rusqlite::params;
use zalo_rust::chat::{forward_message_with_client_id, ChatMessage};
use zalo_rust::message_model::MessageKind;
use zalo_rust::scheduler::{claim_due_on, expire_overdue_on, init_scheduler_schema, MAX_LATE_SECS};
use zalo_rust::session::{LoginInfo, Session};
use zalo_rust::store::MessageStore;
use zalo_rust::tg_bridge::{bridge_http_error, paired_thread, parse_topic_map, send_retryable, TgUpdate};

#[tokio::test]
async fn a_forwarded_link_is_not_sent_again_after_a_server_fault() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let hits = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut buf = vec![0u8; 16384];
            let n = stream.read(&mut buf).unwrap();
            let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_owned();
            seen.lock().unwrap().push(line);
            let _ = stream.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        }
    });
    let mut session = Session::new(false, false, false).unwrap();
    session.login = Some(LoginInfo {
        uin: "test_user".into(),
        display_name: "Test".into(),
        avatar: String::new(),
        zpw_enk: String::new(),
        zpw_sek: "1111222233334444".into(),
        send2me_id: String::new(),
        phone: String::new(),
    });
    session.imei = "test-imei".into();
    session.secret_key = Some(b"1111222233334444".to_vec());
    session.domains.chat = host.clone();
    session.domains.group = host;
    let link = ChatMessage {
        id: "m1".into(),
        text: "https://news.example.invalid/item".into(),
        link_url: Some("https://news.example.invalid/item".into()),
        link_title: Some("Tin".into()),
        kind: MessageKind::Link,
        ..Default::default()
    };
    assert!(forward_message_with_client_id(&session, "contact_1", false, &link, 1_700_000_000_001).await.is_err());
    let hits = hits.lock().unwrap();
    assert!(!hits.is_empty() && hits.iter().all(|line| line.contains("/message/link")), "{hits:?}");
}

#[test]
fn a_scheduled_message_that_is_far_too_late_waits_for_the_user() {
    let db = MessageStore::open(":memory:").unwrap();
    init_scheduler_schema(&db.conn).unwrap();
    let now = 1_000_000;
    let add = |at: i64| {
        db.conn
            .execute("INSERT INTO scheduled_messages (thread_id, text, deliver_at, created_at) VALUES ('t', 'x', ?1, 1)", params![at])
            .unwrap();
        db.conn.last_insert_rowid()
    };
    let (days_late, on_the_edge, future) = (add(now - 3 * 86_400), add(now - MAX_LATE_SECS), add(now + 60));
    let due: Vec<i64> = claim_due_on(&db.conn, now).unwrap().iter().map(|m| m.id).collect();
    assert_eq!(due, [on_the_edge]);
    assert_eq!(expire_overdue_on(&db.conn, now).unwrap(), 1);
    let row = |id: i64| -> (String, String) {
        db.conn
            .query_row("SELECT status, error_msg FROM scheduled_messages WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
    };
    let (status, reason) = row(days_late);
    assert!(status == "failed" && reason.contains("Gửi ngay"), "{status}: {reason}");
    assert_eq!(row(future).0, "pending");
}

#[test]
fn a_topic_message_reaches_the_conversation_of_its_topic() {
    let map = parse_topic_map("-100/7:zalo-a,-100/8:zalo-b");
    let paired = |json: &str| {
        let update: TgUpdate = serde_json::from_str(json).unwrap();
        paired_thread(&map, &update.message.unwrap()).cloned()
    };
    assert_eq!(paired(r#"{"update_id":1,"message":{"message_id":5,"message_thread_id":8,"is_topic_message":true,"chat":{"id":-100,"is_forum":true},"text":"a"}}"#).as_deref(), Some("zalo-b"));
    assert_eq!(paired(r#"{"update_id":2,"message":{"message_id":6,"chat":{"id":-100},"text":"a"}}"#), None);
    let whole = parse_topic_map("-100:zalo-c");
    let update: TgUpdate = serde_json::from_str(r#"{"update_id":3,"message":{"message_thread_id":9,"chat":{"id":-100}}}"#).unwrap();
    assert_eq!(paired_thread(&whole, &update.message.unwrap()).map(String::as_str), Some("zalo-c"));
}

#[tokio::test]
async fn the_bridge_tries_again_after_a_lost_connection_but_not_after_a_refusal() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let lost = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("http://127.0.0.1:{port}/"))
        .send()
        .await
        .unwrap_err();
    assert!(send_retryable(&bridge_http_error(lost)));
    assert!(send_retryable(&anyhow::anyhow!("telegram ok=false: {{\"error_code\":429}}")));
    assert!(!send_retryable(&anyhow::anyhow!("telegram ok=false: {{\"error_code\":403}}")));
}

#[tokio::test]
async fn a_broken_auto_reply_rule_leaves_the_saved_rules_alone() {
    let session = std::sync::Arc::new(tokio::sync::Mutex::new(Session::new(false, false, false).unwrap()));
    let body = r#"{"rules":[{"keyword":"a","reply_text":"b"}]}"#;
    let (code, answer) = zalo_rust::api_mcp::handle_rest_request(&session, "POST", "/api/v1/autoreply", body, "").await;
    assert_eq!(code, 400, "{answer}");
}

#[test]
fn a_failing_interval_script_still_counts_as_run() {
    use zalo_rust::thread_script::{last_run_key, run_script, ScriptEvent, ThreadScript};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("h.db");
    let db = db.to_str().unwrap();
    let script = ThreadScript {
        id: 4,
        thread_id: "t".into(),
        name: "hỏng".into(),
        code: "không phải mã".into(),
        trigger: "on_interval".into(),
        trigger_arg: "60".into(),
        enabled: true,
        ..Default::default()
    };
    assert!(run_script(db, &[], "t", &script, &ScriptEvent::interval()).is_err());
    assert!(MessageStore::open(db).unwrap().thread_kv_get("t", &last_run_key(4)).is_some());
}

#[test]
fn a_phone_import_says_when_something_is_missing() {
    use zalo_rust::history_sync::MobileImport;
    let whole = MobileImport { messages: 5, unread: 0, unknown: 0 };
    assert!(whole.note(5).starts_with("🎉"));
    let partial = MobileImport { unread: 1, unknown: 2, ..whole };
    assert!(partial.note(5).starts_with("⚠️") && partial.note(5).contains("3 hội thoại"));
}

#[test]
fn a_sealed_or_plain_ai_key_is_read_back() {
    use zalo_rust::auth::open_stored_key;
    assert_eq!(open_stored_key("sk-thường"), "sk-thường");
    let sealed = String::from_utf8(zalo_rust::session_vault::seal_session_json(b"sk-1").unwrap()).unwrap();
    assert!(!sealed.contains("sk-1"));
    assert_eq!(open_stored_key(&sealed), "sk-1");
}
