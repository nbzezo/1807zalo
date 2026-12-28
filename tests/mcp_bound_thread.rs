//! `--mcp --thread <id>`: neither the resources nor the lists show another thread.
//! Alone in this file, because the list of threads is read from the current directory.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio::sync::Mutex;
use zalo_rust::api_mcp::{handle_mcp_request, handle_mcp_request_bound};
use zalo_rust::chat::Thread;
use zalo_rust::session::{LoginInfo, Session};
use zalo_rust::store::{self, MessageStore, StoredThread};

const UIN: &str = "acc_1";

fn tool(name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

fn read(uri: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": { "uri": uri } })
}

#[tokio::test]
async fn a_bound_client_sees_only_its_thread() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_current_dir(dir.path()).unwrap();
    let threads = ["1000000000000000001", "1000000000000000002"];
    {
        let mut store = MessageStore::open(&store::db_path_for_account(UIN)).unwrap();
        for id in threads {
            let thread =
                StoredThread { thread_id: id.into(), name: format!("Name {id}"), last_ts: 1, ..Default::default() };
            store.upsert_thread(&thread).unwrap();
        }
    }
    let known = threads.map(|id| Thread { id: id.into(), name: format!("Name {id}"), ..Thread::default() });
    let snapshot = zalo_rust::account_manager::threads_snapshot_path(UIN);
    std::fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
    std::fs::write(&snapshot, serde_json::to_string(&known).unwrap()).unwrap();

    let mut session = Session::new(false, false, false).unwrap();
    session.login = Some(LoginInfo { uin: UIN.into(), zpw_sek: "sek".into(), ..Default::default() });
    session.zpw_sek = Some("sek".into());
    let session = Arc::new(Mutex::new(session));
    for id in threads {
        let when = json!({ "to_id": id, "text": format!("hi {id}"), "when": "+30m" });
        handle_mcp_request(&session, &tool("zalo_schedule_message", when), "").await.unwrap();
    }

    let bound = Some("1000000000000000001".to_owned());
    for request in [read("zalo://threads"), read("zalo://scheduled"), tool("zalo_list_threads", json!({}))] {
        let all = handle_mcp_request(&session, &request, "").await.unwrap().to_string();
        assert!(all.contains("1000000000000000001") && all.contains("1000000000000000002"), "{request}: {all}");
        let own = handle_mcp_request_bound(&session, &request, "", &bound).await.unwrap().to_string();
        assert!(own.contains("1000000000000000001") && !own.contains("1000000000000000002"), "{request}: {own}");
    }
    let rules = handle_mcp_request_bound(&session, &read("zalo://autoreply"), "", &bound).await.unwrap();
    assert!(rules["error"]["message"].as_str().is_some_and(|m| m.contains("wrong_thread")), "{rules}");
    assert!(rules.get("result").is_none());
    let status = handle_mcp_request_bound(&session, &tool("zalo_status", json!({})), "", &bound).await.unwrap();
    let status: Value = serde_json::from_str(status["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!((status["threads_in_db"].as_i64(), status["pending_scheduled"].as_i64()), (Some(1), Some(1)));
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
}
