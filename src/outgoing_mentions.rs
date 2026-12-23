//! People tagged in an outgoing group message.
//!
//! The server notifies a tagged member only when the request names their user ID and the range
//! of the visible `@Name` (`mentionInfo`, `docs/re-notes/49_group_mention.md`); the text alone is
//! an ordinary message.
//!
//! A tag is kept as its label and which occurrence of that label it is, not as an offset: the
//! text is trimmed and its Markdown markers are removed before it is sent, which moves offsets.

use serde_json::{json, Value};

/// User ID that stands for the whole group (`@All`).
pub const MENTION_ALL_UID: &str = "-1";

/// One tagged member of an outgoing message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingMention {
    uid: String,
    /// Visible text, with the leading `@`.
    label: String,
    /// How many times `label` occurs in the text before this tag.
    nth: usize,
}

impl OutgoingMention {
    /// The tag of `uid` at the character range `range` of `text`. `None` when the ID is not one
    /// the server knows or the range does not hold an `@Name`.
    pub fn at_chars(text: &str, range: std::ops::Range<usize>, uid: &str) -> Option<Self> {
        let uid = uid.trim();
        let known = uid == MENTION_ALL_UID
            || (!uid.is_empty() && uid != "0" && uid.bytes().all(|b| b.is_ascii_digit()));
        if !known || range.start >= range.end {
            return None;
        }
        let byte_of = |at: usize| {
            text.char_indices()
                .map(|(byte, _)| byte)
                .chain(std::iter::once(text.len()))
                .nth(at)
        };
        let start = byte_of(range.start)?;
        let label = text.get(start..byte_of(range.end)?)?.trim_end();
        if !label.starts_with('@') || label.len() < 2 {
            return None;
        }
        Some(Self {
            uid: uid.to_string(),
            label: label.to_string(),
            nth: text[..start].matches(label).count(),
        })
    }
}

/// The tags still present in `text`, as the server reads them: UTF-16 `pos`/`len`, in text order
/// and without overlaps.
pub fn wire_mentions(text: &str, mentions: &[OutgoingMention]) -> Vec<Value> {
    let mut found: Vec<(usize, usize, &str)> = mentions
        .iter()
        .filter_map(|m| {
            let (byte, _) = text.match_indices(m.label.as_str()).nth(m.nth)?;
            let pos = text[..byte].encode_utf16().count();
            Some((pos, m.label.encode_utf16().count(), m.uid.as_str()))
        })
        .collect();
    found.sort_unstable();
    let mut end = 0;
    found.retain(|(pos, len, _)| {
        let free = *pos >= end;
        if free {
            end = pos + len;
        }
        free
    });
    found
        .into_iter()
        .map(|(pos, len, uid)| {
            json!({ "pos": pos, "len": len, "uid": uid, "type": i32::from(uid == MENTION_ALL_UID) })
        })
        .collect()
}

/// `mentionInfo` for a request that sends `text`, or `None` when it tags nobody.
pub fn mention_info(text: &str, mentions: &[OutgoingMention]) -> Option<String> {
    let items = wire_mentions(text, mentions);
    (!items.is_empty()).then(|| Value::Array(items).to_string())
}

/// The tags recorded on a message, for sending its text again (a retry or an edit). A tag stays while
/// its name does.
pub fn of_message(message: &crate::chat::ChatMessage) -> Vec<OutgoingMention> {
    let Some(raw) = message.wire_ref.fields.get("mentions") else {
        return Vec::new();
    };
    let parsed = match raw {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        other => other.clone(),
    };
    let units: Vec<u16> = message.text.encode_utf16().collect();
    let chars_before = |at: usize| Some(String::from_utf16(units.get(..at)?).ok()?.chars().count());
    parsed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let pos = usize::try_from(item.get("pos")?.as_u64()?).ok()?;
            let len = usize::try_from(item.get("len")?.as_u64()?).ok()?;
            let uid = item.get("uid")?;
            let uid = uid.as_str().map(str::to_owned).unwrap_or_else(|| uid.to_string());
            let range = chars_before(pos)?..chars_before(pos.checked_add(len)?)?;
            OutgoingMention::at_chars(&message.text, range, &uid)
        })
        .collect()
}
