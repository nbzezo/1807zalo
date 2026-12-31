//! Regression tests: reading in the app must clear the unread badge on the phone. The receipt
//! names an incoming message with its real client id, and is sent however the thread was read.

use serde_json::{json, Value};
use zalo_rust::chat::ChatMessage;
use zalo_rust::message_model::{MessageKind, WireMessageRef};
use zalo_rust::seen_receipt::{body, deliver, is_newer, targets, SeenTarget, Sent, MAX_PER_REQUEST};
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

fn ids(found: &[SeenTarget]) -> Vec<&str> {
    found.iter().map(|t| t.msg_id.as_str()).collect()
}

#[test]
fn targets_are_the_incoming_messages_not_reported_yet() {
    let own = ChatMessage { is_outgoing: true, ..incoming("300", "3") };
    let system = ChatMessage { kind: MessageKind::System, ..incoming("400", "4") };
    let local = incoming("local_5", "");
    let rows = [incoming("100", "1"), incoming("200", "2"), own.clone(), system, local];
    assert_eq!(ids(&targets(&rows, None)), ["100", "200"]);
    assert_eq!(ids(&targets(&rows, Some("100"))), ["200"]);
    assert!(targets(&rows, Some("200")).is_empty());
    assert!(targets(&[own], None).is_empty());
    let many: Vec<_> = (1000..1100).map(|n| incoming(&n.to_string(), "1")).collect();
    let found = targets(&many, None);
    assert_eq!(found.len(), MAX_PER_REQUEST);
    assert_eq!(found.last().unwrap().msg_id, "1099");
}

#[test]
fn target_keeps_the_wire_fields() {
    let mut m = incoming("200", "");
    m.wire_ref = WireMessageRef::from_raw(&json!({
        "msgId": "200", "cliMsgId": "1780000000123", "uidFrom": "77", "msgType": "chat.photo",
        "ts": "1780000000456", "st": 3, "at": 5, "cmd": 501
    }));
    assert_eq!(
        targets(&[m], None),
        [SeenTarget {
            msg_id: "200".into(),
            cli_msg_id: "1780000000123".into(),
            sender_id: "77".into(),
            msg_type: "chat.photo".into(),
            ts: Some(1_780_000_000_456),
            st: Some(3),
            at: Some(5),
            cmd: Some(501),
        }]
    );
}

#[test]
fn direct_body_names_the_peer_and_the_device() {
    let t = SeenTarget { msg_id: "200".into(), cli_msg_id: "2".into(), ts: Some(9), ..Default::default() };
    let b = body("55", false, &[t], "imei-x");
    assert_eq!(b["imei"], "imei-x");
    assert_eq!(
        infos(&b),
        json!({"senderId": "55", "data": [{
            "cmi": "2", "gmi": "200", "si": "55", "di": "0", "mt": "webchat",
            "st": -1, "at": -1, "cmd": -1, "ts": 9
        }]})
    );
}

#[test]
fn group_body_lists_every_message_with_its_sender() {
    let t = |id: &str, si: &str| SeenTarget {
        msg_id: id.into(),
        cli_msg_id: "2".into(),
        sender_id: si.into(),
        msg_type: "chat.sticker".into(),
        ts: Some(9),
        st: Some(0),
        at: Some(0),
        cmd: Some(521),
    };
    let b = body("900", true, &[t("200", "77"), t("201", "78")], "imei-x");
    assert_eq!(b["imei"], "imei-x");
    let infos = infos(&b);
    assert_eq!(infos["grid"], "900");
    assert_eq!(infos["data"].as_array().unwrap().len(), 2);
    assert_eq!(
        infos["data"][1],
        json!({
            "cmi": "2", "gmi": "201", "si": "78", "di": "900", "mt": "chat.sticker",
            "st": 0, "at": 0, "cmd": 521, "ts": 9
        })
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

/// Whether a receipt got through when its tries end like `answers`, the last one again and again;
/// the number of tries, and the seconds they took.
async fn tries(answers: &[Sent]) -> (bool, usize, u64) {
    let (count, start) = (std::cell::Cell::new(0), tokio::time::Instant::now());
    let sent = deliver(|| {
        let answer = answers.get(count.get()).or(answers.last()).copied().unwrap();
        count.set(count.get() + 1);
        async move { answer }
    })
    .await;
    (sent, count.get(), start.elapsed().as_secs())
}

#[tokio::test(start_paused = true)]
async fn a_receipt_outlasts_a_lost_connection() {
    use Sent::{Accepted, Refused, Stale, Unreachable};
    assert_eq!(tries(&[Accepted]).await, (true, 1, 0));
    assert_eq!(tries(&[Unreachable, Unreachable, Unreachable, Unreachable, Accepted]).await, (true, 5, 378));
    assert_eq!(tries(&[Unreachable]).await, (false, 6, 1278), "it gives up at last");
    assert_eq!(tries(&[Refused]).await, (false, 3, 18), "the server is not asked in vain for long");
    assert_eq!(tries(&[Unreachable, Refused, Accepted]).await, (true, 3, 18));
    assert_eq!(tries(&[Unreachable, Stale]).await, (false, 2, 3), "nothing is sent for another account");
}
