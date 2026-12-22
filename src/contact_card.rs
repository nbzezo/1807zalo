//! Contact cards ("danh thiếp"): Zalo sends one when a phone number or a friend is shared.
//!
//! On the wire the card looks like a link: `title` is the name, `thumb` the avatar, and
//! `description` a JSON string `{"phone":…,"qrCodeUrl":…,"gUid":…}`. Without this step the avatar
//! is taken for a photo and the JSON for its caption.

use serde_json::Value;

use crate::chat::ChatMessage;
use crate::message_model::MessageKind;

/// `link_src` of a normalized card; it also marks the row as a contact in SQLite.
pub const CONTACT_LINK_SRC: &str = "Danh thiếp Zalo";
/// Prefix of the display text of a contact card.
pub const CONTACT_TEXT_PREFIX: &str = "[Danh thiếp]";
const RECALLED_PREFIX: &str = "[Đã thu hồi] ";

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

fn is_readable(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('{')
        && !text.starts_with("http://")
        && !text.starts_with("https://")
}

/// Turn `msg` into a contact card when it carries one: name in `link_title`, phone in `link_desc`,
/// avatar in `link_thumb`. `known_contact` is set when the message type already says so.
/// Safe to call again on a normalized message. Returns `true` when `msg` is a contact card.
pub fn normalize(msg: &mut ChatMessage, known_contact: bool) -> bool {
    if crate::chat::is_location_tombstone_text(&msg.text) {
        return false;
    }
    if msg.link_src.as_deref() == Some(CONTACT_LINK_SRC) {
        msg.kind = MessageKind::Contact;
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
