//! Creating a group (`/api/group/create/v2`) and renaming one for all its members
//! (`/api/group/updateinfo`): request bodies and reading the answer. Pure logic; where the shapes come
//! from is in `docs/re-notes/52_group_create_rename.md`.

use serde_json::{json, Value};

use crate::chat::canonical_group_id;
use crate::group_invite::{clean_ids, rejected_members, DEFAULT_MEMBER_TYPE};
use crate::text_norm::nfc;

/// Where the request is said to come from.
const SOURCE: i64 = 601;

/// A group the server made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreatedGroup {
    pub id: String,
    pub name: String,
    /// Refused by the server: user id and error code (empty when it sent none).
    pub rejected: Vec<(String, String)>,
}

/// Request body for a new group, or `None` without a name or people. `now_ms` tells requests apart.
pub fn create_body(name: &str, user_ids: &[String], imei: &str, now_ms: i64) -> Option<Value> {
    let members = clean_ids(user_ids);
    let name = nfc(name.trim());
    if name.is_empty() || members.is_empty() {
        return None;
    }
    Some(json!({
        "clientId": now_ms,
        "gname": name,
        "gdesc": null,
        "members": members,
        "membersTypes": vec![DEFAULT_MEMBER_TYPE; members.len()],
        "nameChanged": 1,
        "createLink": 1,
        "clientLang": "vi",
        "imei": imei,
        "zsource": SOURCE,
    }))
}

/// The group in the answer to [`create_body`], or `None` when it names none.
pub fn created_group(resp: &Value, name: &str) -> Option<CreatedGroup> {
    let data = resp.get("data").filter(|data| data.is_object()).unwrap_or(resp);
    let id = match data.get("groupId")? {
        Value::String(id) => canonical_group_id(id),
        Value::Number(id) => canonical_group_id(&id.to_string()),
        _ => return None,
    };
    let name = nfc(name.trim()).into_owned();
    (!id.is_empty()).then(|| CreatedGroup { id, name, rejected: rejected_members(resp) })
}

/// Request body that renames a group for everybody, or `None` when the group or the name is missing.
pub fn rename_body(group_id: &str, name: &str, imei: &str) -> Option<Value> {
    let grid = canonical_group_id(group_id);
    let name = nfc(name.trim());
    (!grid.is_empty() && !name.is_empty()).then(|| json!({ "grid": grid, "gname": name, "imei": imei }))
}
