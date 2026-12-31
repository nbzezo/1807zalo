//! People Zalo suggests as friends and people who asked to be one ("lời mời và gợi ý"). Pure
//! logic; where the shapes come from is in `docs/re-notes/56_own_account.md`.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::group_events::{object_or_json, str_field};

const SUGGESTED: i64 = 1;
const ASKED: i64 = 2;

/// Someone who could become a friend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Acquaintance {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Their message, or where Zalo knows them from. Can be empty.
    pub about: String,
}

/// What Zalo answers when it is asked for people.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Acquaintances {
    /// They asked the account to be a friend.
    pub invites: Vec<Acquaintance>,
    pub suggestions: Vec<Acquaintance>,
}

/// Parameters of `/api/friend/recommendsv2/list`.
pub fn list_body(imei: &str) -> Value {
    json!({ "imei": imei })
}

fn person(info: &Value) -> Option<Acquaintance> {
    let first = |keys: &[&str]| keys.iter().map(|key| str_field(info, key)).find(|text| !text.trim().is_empty());
    let id = first(&["userId", "uid"]).filter(|id| id != "0")?;
    let why = info.get("recommInfo").and_then(object_or_json);
    let said = |key: &str| why.as_deref().map(|why| str_field(why, key)).filter(|text| !text.trim().is_empty());
    Some(Acquaintance {
        name: first(&["displayName", "zaloName"]).unwrap_or_else(|| id.clone()),
        id,
        avatar: first(&["avatar"]).filter(|url| url.starts_with("https://")),
        about: said("message").or_else(|| said("customText")).unwrap_or_default().trim().to_owned(),
    })
}

impl Acquaintances {
    /// Read an answer to `/api/friend/recommendsv2/list`. Nobody is named twice.
    pub fn of(answer: &Value) -> Option<Self> {
        let data = answer.get("data").and_then(object_or_json);
        let items = data.as_deref().unwrap_or(answer).get("recommItems").and_then(Value::as_array)?;
        let (mut found, mut seen) = (Self::default(), HashSet::new());
        for item in items {
            let info = item.get("dataInfo").and_then(object_or_json);
            let info = info.as_deref().unwrap_or(item);
            let Some(person) = person(info) else { continue };
            let into = match info.get("recommType").and_then(Value::as_i64) {
                Some(SUGGESTED) => &mut found.suggestions,
                Some(ASKED) => &mut found.invites,
                _ => continue,
            };
            if seen.insert(person.id.clone()) {
                into.push(person);
            }
        }
        Some(found)
    }
}
