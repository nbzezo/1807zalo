//! Contact cards ("danh thiếp"): Zalo sends one when a phone number or a friend is shared.
//!
//! On the wire the card looks like a link: `title` is the name, `thumb` the avatar, and
//! `description` a JSON string `{"phone":…,"qrCodeUrl":…,"gUid":…}`. Without this step the avatar
//! is taken for a photo and the JSON for its caption.

use serde_json::{json, Value};

use crate::chat::ChatMessage;
use crate::message_model::MessageKind;

/// `link_src` of a normalized card; it also marks the row as a contact in SQLite.
pub const CONTACT_LINK_SRC: &str = "Danh thiếp Zalo";
/// Prefix of the display text of a contact card.
pub const CONTACT_TEXT_PREFIX: &str = "[Danh thiếp]";
const RECALLED_PREFIX: &str = "[Đã thu hồi] ";
/// `msgType` of a contact card that is sent.
const CONTACT_FORWARD: i64 = 6;
/// Digits of an account id.
const ACCOUNT_DIGITS: std::ops::RangeInclusive<usize> = 6..=20;

/// Someone whose card is sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SharedPerson {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Only when it is meant to be sent along.
    pub phone: Option<String>,
}

impl SharedPerson {
    /// The request that sends the card to the bare id `to`: its path and parameters. `code` is the
    /// address of the person's QR code. Where the shape comes from is in
    /// `docs/re-notes/55_chat_tools.md`.
    pub fn request(&self, to: &str, is_group: bool, client_id: u64, code: &str, imei: &str) -> (&'static str, Value) {
        let mut card = json!({ "contactUid": self.id, "qrCodeUrl": code });
        if let Some(phone) = &self.phone {
            card["phone"] = json!(phone);
        }
        let mut body = json!({
            "ttl": 0,
            "msgType": CONTACT_FORWARD,
            "clientId": client_id.to_string(),
            "msgInfo": card.to_string(),
        });
        if is_group {
            body["visibility"] = json!(0);
            body["grid"] = json!(to);
            return ("/api/group/forward", body);
        }
        body["toId"] = json!(to);
        body["imei"] = json!(imei);
        ("/api/message/forward", body)
    }

    /// Make `message` show this card.
    pub fn show_in(&self, message: &mut ChatMessage) {
        message.kind = MessageKind::Contact;
        message.link_src = Some(CONTACT_LINK_SRC.to_owned());
        message.link_title = Some(self.name.clone());
        message.link_desc = self.phone.clone();
        message.link_thumb = self.avatar.clone();
        message.contact_uid = Some(self.id.clone());
        message.text = match &self.phone {
            Some(phone) => format!("{CONTACT_TEXT_PREFIX} {} · {phone}", self.name),
            None => format!("{CONTACT_TEXT_PREFIX} {}", self.name),
        };
    }

    /// The person on the card `message` shows, to send it again.
    pub fn on(message: &ChatMessage) -> Option<Self> {
        if message.link_src.as_deref() != Some(CONTACT_LINK_SRC) {
            return None;
        }
        Some(Self {
            id: message.contact_uid.clone()?,
            name: message.link_title.clone().unwrap_or_default(),
            avatar: message.link_thumb.clone(),
            phone: message.link_desc.clone().filter(|phone| !phone.is_empty()),
        })
    }
}

/// Return `true` for the attachment actions Zalo uses for a shared contact.
pub fn is_contact_action(action: &str) -> bool {
    matches!(
        action.trim().to_ascii_lowercase().as_str(),
        "recommened.user"
            | "recommened.vip"
            | "recommened.contact"
            | "recommended.user"
            | "recommended.vip"
            | "recommended.contact"
    )
}

/// Phone number inside a contact `description`; the inner value is empty when the owner hides it.
/// `None` when `description` is not a contact payload.
fn payload_phone(description: &str) -> Option<String> {
    let trimmed = description.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(trimmed).ok()?;
    let is_contact = ["gUid", "qrCodeUrl"]
        .iter()
        .any(|key| value.get(*key).is_some_and(Value::is_string));
    if !is_contact {
        return None;
    }
    Some(match value.get("phone") {
        Some(Value::String(phone)) => phone.trim().to_string(),
        Some(Value::Number(phone)) => phone.to_string(),
        _ => String::new(),
    })
}

/// The account in `params` of a contact, which is a bare id. Anything else is not one.
fn account_of(params: &Value) -> Option<String> {
    let id = match params {
        Value::String(id) => id.trim().to_string(),
        Value::Number(id) => id.to_string(),
        _ => return None,
    };
    is_account(&id).then_some(id)
}

fn is_account(id: &str) -> bool {
    ACCOUNT_DIGITS.contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The account a card is about, from the message as the server sent it. Messages read from the
/// store come without that part, except those restored from a backup.
fn sent_account(msg: &ChatMessage) -> Option<String> {
    let fields = &msg.wire_ref.fields;
    let content = fields.get("content").or_else(|| fields.get("message")).or_else(|| fields.get("msg"))?;
    let parsed: Value;
    let content = match content {
        Value::String(text) => {
            parsed = serde_json::from_str(text).ok()?;
            &parsed
        }
        content => content,
    };
    content.get("action").and_then(Value::as_str).filter(|action| is_contact_action(action))?;
    account_of(content.get("params")?)
}

/// Fill in the account of the card `msg`. What a sync from the phone stored was not checked.
fn find_account(msg: &mut ChatMessage) {
    let known = msg.contact_uid.take().filter(|id| is_account(id));
    msg.contact_uid = known.or_else(|| sent_account(msg));
}

/// Take over `account`, which another copy of the card `kept` tells.
pub(crate) fn keep_account(kept: &mut ChatMessage, account: Option<String>) {
    if kept.contact_uid.is_none() && kept.link_src.as_deref() == Some(CONTACT_LINK_SRC) {
        kept.contact_uid = account;
    }
}

fn is_readable(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('{')
        && !text.starts_with("http://")
        && !text.starts_with("https://")
}

/// Turn `msg` into a contact card when it carries one: name in `link_title`, phone in `link_desc`,
/// avatar in `link_thumb`, account in `contact_uid` when the message tells it. `known_contact` is
/// set when the message type already says so.
/// Safe to call again on a normalized message. Returns `true` when `msg` is a contact card.
pub fn normalize(msg: &mut ChatMessage, known_contact: bool) -> bool {
    if crate::chat::is_location_tombstone_text(&msg.text) {
        return false;
    }
    if msg.link_src.as_deref() == Some(CONTACT_LINK_SRC) {
        msg.kind = MessageKind::Contact;
        find_account(msg);
        return true;
    }
    let phone = msg.link_desc.as_deref().and_then(payload_phone);
    let labelled = msg
        .text
        .strip_prefix(RECALLED_PREFIX)
        .unwrap_or(&msg.text)
        .trim_start()
        .starts_with(CONTACT_TEXT_PREFIX);
    if phone.is_none() && !known_contact && !labelled {
        return false;
    }
    let readable = |value: Option<&str>| {
        value.map(str::trim).filter(|v| is_readable(v)).map(str::to_string)
    };
    let name = readable(msg.link_title.as_deref());
    let detail = readable(phone.as_deref().or(msg.link_desc.as_deref()));

    let (recalled, body) = match msg.text.strip_prefix(RECALLED_PREFIX) {
        Some(rest) => (RECALLED_PREFIX, rest.trim()),
        None => ("", msg.text.trim()),
    };
    let label = match (&name, &detail) {
        (Some(name), Some(detail)) if name != detail => format!("{name} · {detail}"),
        (Some(one), _) | (None, Some(one)) => one.clone(),
        (None, None) => {
            let rest = body.strip_prefix(CONTACT_TEXT_PREFIX).unwrap_or(body).trim();
            if is_readable(rest) { rest.to_string() } else { String::new() }
        }
    };
    msg.text = format!("{recalled}{CONTACT_TEXT_PREFIX} {label}").trim_end().to_string();
    msg.kind = MessageKind::Contact;
    find_account(msg);
    msg.link_title = name;
    msg.link_desc = detail;
    // The only URLs a card carries are the avatar and the QR image; neither is a link to open.
    msg.link_url = None;
    msg.link_src = Some(CONTACT_LINK_SRC.to_string());
    msg.oa_card = None;
    msg.media_group = None;
    msg.media_size = None;
    true
}

/// Return `true` when `value` can be offered as a phone number to copy.
pub fn is_phone_number(value: &str) -> bool {
    let digits = value.chars().filter(char::is_ascii_digit).count();
    (8..=15).contains(&digits)
        && value.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '.' | '-' | '(' | ')'))
}
