//! "Seen" receipts: which message to report, and the `seenv2` request body.
//!
//! The server clears the unread badge on the account's other devices from this receipt, so it
//! must name the messages somebody else sent, with their own wire fields. See
//! `docs/re-notes/51_seen_receipt.md`.
use crate::chat::ChatMessage;
use crate::message_model::MessageKind;
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;

/// How many of the newest rows are searched for an incoming message.
const SCAN_LIMIT: usize = 200;

/// Most messages one request reports.
pub const MAX_PER_REQUEST: usize = 50;

/// Seconds before each try to send a receipt. The later ones outlast a lost connection.
const WAITS: [u64; 6] = [0, 3, 15, 60, 300, 900];

/// Tries of a receipt that the server refuses.
const REFUSED_TRIES: usize = 3;

/// What came of one try to send a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Accepted,
    /// The server answered with an error code, so the same request seldom helps later.
    Refused,
    /// There was no usable answer.
    Unreachable,
    /// The account changed, so nothing may be sent for it any more.
    Stale,
}

/// Send a receipt until the server takes it or no try is left. Returns whether it took it.
pub async fn deliver<F, Fut>(mut send: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Sent>,
{
    for (tries, secs) in (1..).zip(WAITS) {
        tokio::time::sleep(Duration::from_secs(secs)).await;
        match send().await {
            Sent::Accepted => return true,
            Sent::Stale => return false,
            Sent::Refused if tries >= REFUSED_TRIES => return false,
            Sent::Refused | Sent::Unreachable => {}
        }
    }
    false
}

/// Wire identity of the message a receipt reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenTarget {
    /// Server `msgId`.
    pub msg_id: String,
    /// The sender's `cliMsgId`; empty when unknown.
    pub cli_msg_id: String,
    /// Uid of the sender; empty when unknown.
    pub sender_id: String,
    /// Wire `msgType`; empty when unknown.
    pub msg_type: String,
    /// Wire `ts` in milliseconds; `None` when unknown, like the fields below.
    pub ts: Option<i64>,
    pub st: Option<i64>,
    pub at: Option<i64>,
    pub cmd: Option<i64>,
}

fn wire_int(value: Option<&Value>) -> Option<i64> {
    value.and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))
}

fn wire_type(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Photo => "chat.photo",
        MessageKind::Video => "chat.video.msg",
        MessageKind::Voice => "chat.voice",
        MessageKind::Sticker => "chat.sticker",
        MessageKind::File => "share.file",
        MessageKind::Link => "chat.link",
        MessageKind::Location => "chat.location.new",
        MessageKind::Contact => "chat.recommended",
        MessageKind::Gif => "chat.gif",
        _ => "webchat",
    }
}

fn target_of(m: &ChatMessage) -> Option<SeenTarget> {
    if m.is_outgoing || m.kind == MessageKind::System || !m.unread_policy.counts_unread() {
        return None;
    }
    let msg_id = crate::chat::server_message_id(m)?;
    if !msg_id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let msg_type = m
        .wire_ref
        .original_type
        .as_ref()
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| wire_type(m.kind));
    let ts = wire_int(m.wire_ref.ts.as_ref()).or(Some(m.ts)).filter(|ts| *ts > 0);
    Some(SeenTarget {
        msg_id,
        cli_msg_id: crate::chat::client_message_id(m)
            .or_else(|| ts.map(|ts| ts.to_string()))
            .unwrap_or_default(),
        sender_id: crate::chat::sidebar_sender_id(m).unwrap_or_default(),
        msg_type: msg_type.to_owned(),
        ts,
        st: wire_int(m.wire_ref.st.as_ref()),
        at: wire_int(m.wire_ref.at.as_ref()),
        cmd: wire_int(m.wire_ref.cmd.as_ref()),
    })
}

/// Messages received from someone else after `sent`, oldest first, at most
/// [`MAX_PER_REQUEST`]. Empty when the newest one is already reported. Own messages, system
/// lines and local rows are not reported.
pub fn targets(messages: &[ChatMessage], sent: Option<&str>) -> Vec<SeenTarget> {
    let mut found: Vec<SeenTarget> = messages
        .iter()
        .rev()
        .take(SCAN_LIMIT)
        .filter_map(target_of)
        .take_while(|t| is_newer(&t.msg_id, sent))
        .take(MAX_PER_REQUEST)
        .collect();
    found.reverse();
    found
}

/// Whether a receipt for `msg_id` is still needed after one for `sent`.
pub fn is_newer(msg_id: &str, sent: Option<&str>) -> bool {
    sent.is_none_or(|sent| crate::unread::compare_ids(msg_id, sent).is_some_and(|o| o.is_gt()))
}

fn entry(thread_id: &str, is_group: bool, target: &SeenTarget) -> Value {
    let or = |value: &str, fallback: &str| {
        if value.is_empty() { fallback.to_owned() } else { value.to_owned() }
    };
    json!({
        "cmi": or(&target.cli_msg_id, &target.msg_id),
        "gmi": target.msg_id,
        "si": or(&target.sender_id, if is_group { "0" } else { thread_id }),
        "di": if is_group { thread_id } else { "0" },
        "mt": or(&target.msg_type, "webchat"),
        "st": target.st.unwrap_or(-1),
        "at": target.at.unwrap_or(-1),
        "cmd": target.cmd.unwrap_or(-1),
        "ts": target.ts.unwrap_or(-1),
    })
}

/// Body of `/api/message/seenv2` or `/api/group/seenv2`. `thread_id` is the bare wire id: the
/// peer's uid, or the group id without its `g` prefix.
pub fn body(thread_id: &str, is_group: bool, targets: &[SeenTarget], imei: &str) -> Value {
    let data: Vec<Value> = targets.iter().map(|t| entry(thread_id, is_group, t)).collect();
    let owner = if is_group { "grid" } else { "senderId" };
    json!({ "msgInfos": json!({ "data": data, owner: thread_id }).to_string(), "imei": imei })
}
