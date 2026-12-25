//! Regression tests: reading in the app must clear the unread badge on the phone. The receipt
//! names an incoming message with its real client id, and is sent however the thread was read.

use serde_json::{json, Value};
use zalo_rust::chat::ChatMessage;
use zalo_rust::message_model::{MessageKind, WireMessageRef};
use zalo_rust::seen_receipt::{body, is_newer, target, SeenTarget};
use zalo_rust::store::{MessageStore, StoredMessage};

fn incoming(id: &str, cli: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        client_message_id: cli.into(),
        kind: MessageKind::Text,
        ts: 1_780_000_000_000,
        ..Default::default()
    }
}

fn infos(body: &Value) -> Value {
    serde_json::from_str(body["msgInfos"].as_str().unwrap()).unwrap()
}

#[test]
fn target_is_the_newest_incoming_message() {
    let own = ChatMessage { is_outgoing: true, ..incoming("300", "3") };
    let system = ChatMessage { kind: MessageKind::System, ..incoming("400", "4") };
    let local = incoming("local_5", "");
    let rows = [incoming("100", "1"), incoming("200", "2"), own.clone(), system, local];
    let t = target(&rows).unwrap();
    assert_eq!((t.msg_id.as_str(), t.cli_msg_id.as_str()), ("200", "2"));
    assert_eq!(target(&[own]), None);
    assert_eq!(target(&[]), None);
}

#[test]
fn target_uses_wire_fields_when_present() {
    let mut m = incoming("200", "");
    m.wire_ref = WireMessageRef::from_raw(&json!({
        "msgId": "200", "cliMsgId": "1780000000123", "uidFrom": "77", "msgType": "chat.photo"
    }));
    assert_eq!(
        target(&[m]),
        Some(SeenTarget {
            msg_id: "200".into(),
            cli_msg_id: "1780000000123".into(),
            sender_id: "77".into(),
            msg_type: "chat.photo".into(),
        })
    );
}

#[test]
fn direct_body_names_the_peer_and_the_real_client_id() {
    let t = SeenTarget { msg_id: "200".into(), cli_msg_id: "2".into(), ..Default::default() };
    let b = body("55", false, &t, "imei-x");
    assert!(b.get("imei").is_none());
    assert_eq!(
        infos(&b),
        json!({"senderId": "55", "data": [{
            "cmi": "2", "gmi": "200", "si": "55", "di": "0", "mt": "webchat",
            "st": 0, "at": 0, "cmd": 0, "ts": 0
        }]})
    );
}

#[test]
fn group_body_names_the_group_and_the_sender() {
    let t = SeenTarget {
        msg_id: "200".into(),
        cli_msg_id: "2".into(),
        sender_id: "77".into(),
        msg_type: "chat.sticker".into(),
    };
    let b = body("900", true, &t, "imei-x");
    assert_eq!(b["imei"], "imei-x");
    assert_eq!(
        infos(&b),
        json!({"grid": "900", "data": [{
            "cmi": "2", "gmi": "200", "si": "77", "di": "900", "mt": "chat.sticker",
            "st": 0, "at": 0, "cmd": 0, "ts": 0
        }]})
    );
}

#[test]
fn one_receipt_per_newer_message() {
    assert!(is_newer("100", None));
    assert!(is_newer("1000", Some("999")));
    assert!(!is_newer("100", Some("100")));
    assert!(!is_newer("99", Some("100")));
}

#[test]
fn stored_target_skips_own_messages() {
    let mut db = MessageStore::open(":memory:").unwrap();
    let row = |id: &str, ts: i64, own: bool| StoredMessage {
        msg_id: id.into(),
        thread_id: "55".into(),
        sender_id: if own { "1".into() } else { "55".into() },
        sender_name: "User A".into(),
        text: "hello".into(),
        msg_type: "chat.text".into(),
        ts,
        is_outgoing: own,
        raw_json: json!({"cli_msg_id": format!("9{id}")}).to_string(),
    };
    db.upsert_sync_batch(&[], &[row("100", 1, false), row("200", 2, false), row("300", 3, true)])
        .unwrap();
    let t = db.seen_target("55", None).unwrap().unwrap();
    assert_eq!((t.msg_id.as_str(), t.cli_msg_id.as_str(), t.sender_id.as_str()), ("200", "9200", "55"));
    assert_eq!(db.seen_target("55", Some("100")).unwrap().unwrap().msg_id, "100");
    assert_eq!(db.seen_target("55", Some("300")).unwrap(), None);
    assert_eq!(db.seen_target("66", None).unwrap(), None);
}

#[test]
fn the_open_thread_is_checked_every_frame_not_on_click() {
    let src = |rel: &str| {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
            .unwrap()
            .replace("\r\n", "\n")
    };
    let gui = src("src/gui.rs");
    assert!(gui.contains("self.mark_active_thread_read_if_focused(ctx);\n            self.send_seen_for_active_thread(ctx);"));
    let at = gui.find("fn send_seen_for_active_thread(").unwrap();
    let f = &gui[at..at + gui[at..].find("\n    }\n").unwrap()];
    for guard in ["block_seen", "Page::Messages", "effective_window_focused(ctx)", "is_thread_hidden_locked("] {
        assert!(f.contains(guard), "missing guard {guard}");
    }
    assert!(!src("src/gui/workspace.rs").contains("WorkerCmd::SendSeen"));
}
