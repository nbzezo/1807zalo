//! Regressions for REST Bearer authentication and the MCP scheduled-message tools.

use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::Mutex;
use zalo_rust::api_mcp::{handle_mcp_request, handle_mcp_request_bound, is_authorized_bearer};
use zalo_rust::session::{LoginInfo, Session};
use zalo_rust::store::MessageStore;

const REQ: &str = "GET /api/v1/status HTTP/1.1\r\nHost: 127.0.0.1\r\n";

#[test]
fn bearer_auth_accepts_only_the_exact_token() {
    let ok = format!("{REQ}Authorization: Bearer s3cret-token\r\n");
    assert!(is_authorized_bearer(&ok, "s3cret-token"));

    let lower = format!("{REQ}authorization: bearer s3cret-token\r\n");
    assert!(is_authorized_bearer(&lower, "s3cret-token"));

    for bad in [
        format!("{REQ}Authorization: Bearer s3cret-toke\r\n"),
        format!("{REQ}Authorization: Bearer s3cret-token-extra\r\n"),
        format!("{REQ}Authorization: Basic s3cret-token\r\n"),
        format!("{REQ}Authorization: s3cret-token\r\n"),
        format!("{REQ}X-Authorization: Bearer s3cret-token\r\n"),
        REQ.to_string(),
    ] {
        assert!(!is_authorized_bearer(&bad, "s3cret-token"), "{bad:?}");
    }
}

#[test]
fn bearer_auth_ignores_the_request_line_and_empty_tokens() {
    let smuggled = "GET /x Authorization: Bearer t HTTP/1.1\r\nHost: a\r\n";
    assert!(!is_authorized_bearer(smuggled, "t"));
    let empty = format!("{REQ}Authorization: Bearer \r\n");
    assert!(!is_authorized_bearer(&empty, ""));
}

fn logged_in_session(uin: &str) -> Arc<Mutex<Session>> {
    let mut session = Session::new(false, false, false).unwrap();
    session.login = Some(LoginInfo {
        uin: uin.into(),
        display_name: "Owner".into(),
        zpw_sek: format!("sek_{uin}"),
        ..Default::default()
    });
    session.zpw_sek = Some(format!("sek_{uin}"));
    Arc::new(Mutex::new(session))
}

fn tool_call(name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
}

fn tool_payload(response: &Value) -> Value {
    let text = response["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[tokio::test]
async fn mcp_lists_the_scheduled_message_tools() {
    let session = Arc::new(Mutex::new(Session::new(false, false, false).unwrap()));
    let req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let response = handle_mcp_request(&session, &req, "").await.unwrap();
    let names: Vec<&str> = response["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"zalo_list_scheduled"));
    assert!(names.contains(&"zalo_cancel_scheduled"));
}

#[tokio::test]
async fn mcp_scheduled_tools_list_cancel_and_respect_thread_binding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let db = path.to_str().unwrap();
    MessageStore::open(db)
        .unwrap()
        .ensure_profile_owner("owner-1")
        .unwrap();
    let session = logged_in_session("owner-1");

    let mut ids = Vec::new();
    for thread in ["thread-a", "thread-b"] {
        let req = tool_call(
            "zalo_schedule_message",
            json!({ "to_id": thread, "text": format!("hi {thread}"), "when": "+30m" }),
        );
        let before = zalo_rust::due_gate::writes();
        let response = handle_mcp_request(&session, &req, db).await.unwrap();
        assert_eq!(response["result"]["isError"], false, "{response}");
        assert!(zalo_rust::due_gate::writes() > before, "the scheduler loop looks again");
        ids.push(tool_payload(&response)["scheduled"]["id"].as_i64().unwrap());
    }

    let all = handle_mcp_request(&session, &tool_call("zalo_list_scheduled", json!({})), db)
        .await
        .unwrap();
    assert_eq!(tool_payload(&all)["scheduled"].as_array().unwrap().len(), 2);

    let only_a = handle_mcp_request(
        &session,
        &tool_call("zalo_list_scheduled", json!({ "thread_id": "thread-a" })),
        db,
    )
    .await
    .unwrap();
    let only_a = tool_payload(&only_a);
    assert_eq!(only_a["scheduled"].as_array().unwrap().len(), 1);
    assert_eq!(only_a["scheduled"][0]["thread_id"], "thread-a");

    let bound: Option<String> = Some("thread-a".into());
    let bound_list = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_list_scheduled", json!({})),
        db,
        &bound,
    )
    .await
    .unwrap();
    let bound_list = tool_payload(&bound_list);
    assert_eq!(bound_list["scheduled"].as_array().unwrap().len(), 1);
    assert_eq!(bound_list["scheduled"][0]["thread_id"], "thread-a");

    let wrong = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_list_scheduled", json!({ "thread_id": "thread-b" })),
        db,
        &bound,
    )
    .await
    .unwrap();
    assert_eq!(wrong["result"]["isError"], true);
    assert!(tool_payload(&wrong)["error"]
        .as_str()
        .unwrap()
        .contains("wrong_thread"));

    let foreign_cancel = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_cancel_scheduled", json!({ "id": ids[1] })),
        db,
        &bound,
    )
    .await
    .unwrap();
    assert_eq!(foreign_cancel["result"]["isError"], true);

    let own_cancel = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_cancel_scheduled", json!({ "id": ids[0].to_string() })),
        db,
        &bound,
    )
    .await
    .unwrap();
    assert_eq!(own_cancel["result"]["isError"], false, "{own_cancel}");
    assert_eq!(tool_payload(&own_cancel)["cancelled"], true);

    let remaining = handle_mcp_request(&session, &tool_call("zalo_list_scheduled", json!({})), db)
        .await
        .unwrap();
    let remaining = tool_payload(&remaining);
    assert_eq!(remaining["scheduled"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["scheduled"][0]["id"], ids[1]);

    let invalid = handle_mcp_request(
        &session,
        &tool_call("zalo_cancel_scheduled", json!({ "id": "abc" })),
        db,
    )
    .await
    .unwrap();
    assert_eq!(invalid["result"]["isError"], true);
}

#[tokio::test]
async fn mcp_unread_mark_read_and_send_file_tools_validate_before_network() {
    use zalo_rust::store::{StoredMessage, StoredThread};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let db = path.to_str().unwrap();
    {
        let mut store = MessageStore::open(db).unwrap();
        store.ensure_profile_owner("owner-1").unwrap();
        for (tid, read) in [("thread-a", "10"), ("thread-b", "10")] {
            store
                .upsert_thread(&StoredThread {
                    thread_id: tid.into(),
                    name: tid.into(),
                    last_read_msg_id: read.into(),
                    ..Default::default()
                })
                .unwrap();
            store
                .upsert_message(&StoredMessage {
                    msg_id: if tid == "thread-a" { "11".into() } else { "12".into() },
                    thread_id: tid.into(),
                    sender_id: "lan".into(),
                    sender_name: "Lan".into(),
                    text: format!("chưa đọc {tid}"),
                    msg_type: "webchat".into(),
                    ts: if tid == "thread-a" { 2 } else { 1 },
                    is_outgoing: false,
                    raw_json: "{}".into(),
                })
                .unwrap();
        }
    }
    let session = logged_in_session("owner-1");

    let req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let listed = handle_mcp_request(&session, &req, db).await.unwrap();
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for tool in ["zalo_list_unread", "zalo_mark_read", "zalo_send_file"] {
        assert!(names.contains(&tool), "{tool}");
    }

    let unread = handle_mcp_request(&session, &tool_call("zalo_list_unread", json!({})), db)
        .await
        .unwrap();
    let unread = tool_payload(&unread);
    assert_eq!(unread["total_unread"], 2);
    assert_eq!(unread["threads"][0]["thread_id"], "thread-a");

    let bound: Option<String> = Some("thread-b".into());
    let scoped = handle_mcp_request_bound(&session, &tool_call("zalo_list_unread", json!({})), db, &bound)
        .await
        .unwrap();
    let scoped = tool_payload(&scoped);
    assert_eq!(scoped["threads"].as_array().unwrap().len(), 1);
    assert_eq!(scoped["threads"][0]["thread_id"], "thread-b");

    let wrong = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_mark_read", json!({ "thread_id": "thread-a" })),
        db,
        &bound,
    )
    .await
    .unwrap();
    assert!(tool_payload(&wrong)["error"].as_str().unwrap().contains("wrong_thread"));

    let bad_id = handle_mcp_request(
        &session,
        &tool_call("zalo_mark_read", json!({ "thread_id": "thread-a", "msg_id": "abc" })),
        db,
    )
    .await
    .unwrap();
    assert_eq!(bad_id["result"]["isError"], true);

    let no_history = handle_mcp_request(
        &session,
        &tool_call("zalo_mark_read", json!({ "thread_id": "thread-zzz" })),
        db,
    )
    .await
    .unwrap();
    assert!(tool_payload(&no_history)["error"]
        .as_str()
        .unwrap()
        .contains("Không tìm thấy"));

    let logged_out = Arc::new(Mutex::new(Session::new(false, false, false).unwrap()));
    let need_login = handle_mcp_request(
        &logged_out,
        &tool_call("zalo_mark_read", json!({ "thread_id": "thread-a" })),
        "",
    )
    .await
    .unwrap();
    assert_eq!(need_login["result"]["isError"], true);

    let wrong_file = handle_mcp_request_bound(
        &session,
        &tool_call("zalo_send_file", json!({ "to_id": "thread-a", "file_path": "C:\\x.pdf" })),
        db,
        &bound,
    )
    .await
    .unwrap();
    assert!(tool_payload(&wrong_file)["error"].as_str().unwrap().contains("wrong_thread"));

    if std::env::var_os(zalo_rust::api_mcp::MCP_FILE_ROOTS_ENV).is_none() {
        let disabled = handle_mcp_request(
            &session,
            &tool_call("zalo_send_file", json!({ "to_id": "thread-a", "file_path": db })),
            db,
        )
        .await
        .unwrap();
        assert_eq!(disabled["result"]["isError"], true);
        assert!(tool_payload(&disabled)["error"]
            .as_str()
            .unwrap()
            .contains("CTDOZLITE_MCP_FILE_ROOTS"));
    }
}

/// A thread-bound MCP client must see its own thread's unread state even when more than 500
/// other threads are unread and newer (Đợt 4, L1b): the tool used to list the newest 500 threads
/// and filter afterwards, so an older bound thread vanished.
#[tokio::test]
async fn mcp_list_unread_bound_thread_survives_more_than_500_newer_unread_threads() {
    use zalo_rust::store::{StoredMessage, StoredThread};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let db = path.to_str().unwrap();
    {
        let mut store = MessageStore::open(db).unwrap();
        store.ensure_profile_owner("owner-1").unwrap();
        store.conn.execute_batch("BEGIN").unwrap();
        for k in 0..=500i64 {
            let tid = format!("thread-{k:03}");
            store
                .upsert_thread(&StoredThread {
                    thread_id: tid.clone(),
                    name: tid.clone(),
                    last_read_msg_id: "10".into(),
                    ..Default::default()
                })
                .unwrap();
            for j in 0..2i64 {
                store
                    .upsert_message(&StoredMessage {
                        msg_id: (1_000 + k * 10 + j).to_string(),
                        thread_id: tid.clone(),
                        sender_id: "lan".into(),
                        sender_name: "Lan".into(),
                        text: format!("chưa đọc {k} {j}"),
                        msg_type: "webchat".into(),
                        // thread-000 is the oldest of the 501 unread threads.
                        ts: 1_000 + k * 10 + j,
                        is_outgoing: false,
                        raw_json: "{}".into(),
                    })
                    .unwrap();
            }
        }
        store.conn.execute_batch("COMMIT").unwrap();
    }
    let session = logged_in_session("owner-1");

    let bound: Option<String> = Some("thread-000".into());
    let scoped = handle_mcp_request_bound(&session, &tool_call("zalo_list_unread", json!({})), db, &bound)
        .await
        .unwrap();
    let scoped = tool_payload(&scoped);
    let threads = scoped["threads"].as_array().unwrap();
    assert_eq!(threads.len(), 1, "{scoped}");
    assert_eq!(threads[0]["thread_id"], "thread-000");
    assert_eq!(threads[0]["unread_count"], 2);
    assert_eq!(scoped["total_unread"], 2);

    let unbound = handle_mcp_request(&session, &tool_call("zalo_list_unread", json!({ "limit": 3 })), db)
        .await
        .unwrap();
    let unbound = tool_payload(&unbound);
    let listed: Vec<&str> = unbound["threads"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["thread_id"].as_str())
        .collect();
    assert_eq!(listed, ["thread-500", "thread-499", "thread-498"]);

    let quiet: Option<String> = Some("thread-without-messages".into());
    let none = handle_mcp_request_bound(&session, &tool_call("zalo_list_unread", json!({})), db, &quiet)
        .await
        .unwrap();
    let none = tool_payload(&none);
    assert_eq!(none["threads"].as_array().unwrap().len(), 0, "{none}");
    assert_eq!(none["total_unread"], 0);
}
