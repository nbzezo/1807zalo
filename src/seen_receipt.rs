//! "Seen" receipts: which message to report, and the `seenv2` request body.
//!
//! The server clears the unread badge on the account's other devices from this receipt, so it
//! must name a message somebody else sent, with that message's own client id. See
//! `docs/re-notes/51_seen_receipt.md`.
use crate::chat::ChatMessage;
use crate::message_model::MessageKind;
use serde_json::{json, Value};

/// How many of the newest rows are searched for an incoming message.
const SCAN_LIMIT: usize = 200;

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

/// Newest message received from someone else, or `None` when there is nothing to report.
/// Own messages, system lines and local rows are not reported.
pub fn target(messages: &[ChatMessage]) -> Option<SeenTarget> {
    messages.iter().rev().take(SCAN_LIMIT).find_map(|m| {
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
        Some(SeenTarget {
            msg_id,
            cli_msg_id: crate::chat::client_message_id(m)
                .or_else(|| (m.ts > 0).then(|| m.ts.to_string()))
                .unwrap_or_default(),
            sender_id: crate::chat::sidebar_sender_id(m).unwrap_or_default(),
            msg_type: msg_type.to_owned(),
        })
    })
}

/// Whether a receipt for `msg_id` is still needed after one for `sent`.
pub fn is_newer(msg_id: &str, sent: Option<&str>) -> bool {
    sent.is_none_or(|sent| crate::unread::compare_ids(msg_id, sent).is_some_and(|o| o.is_gt()))
}

/// Body of `/api/message/seenv2` or `/api/group/seenv2`. `thread_id` is the bare wire id: the
/// peer's uid, or the group id without its `g` prefix.
pub fn body(thread_id: &str, is_group: bool, target: &SeenTarget, imei: &str) -> Value {
    let or = |value: &str, fallback: &str| {
        if value.is_empty() { fallback.to_owned() } else { value.to_owned() }
    };
    let entry = json!({
        "cmi": or(&target.cli_msg_id, &target.msg_id),
        "gmi": target.msg_id,
        "si": or(&target.sender_id, if is_group { "0" } else { thread_id }),
        "di": if is_group { thread_id } else { "0" },
        "mt": or(&target.msg_type, "webchat"),
        "st": 0,
        "at": 0,
        "cmd": 0,
        "ts": 0,
    });
    if is_group {
        json!({
            "msgInfos": json!({ "data": [entry], "grid": thread_id }).to_string(),
            "imei": imei,
        })
    } else {
        json!({ "msgInfos": json!({ "data": [entry], "senderId": thread_id }).to_string() })
    }
}
