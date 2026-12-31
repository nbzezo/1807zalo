//! Adding friends to a group (`/api/group/invite/v2`, commandId 12444): request body, reading
//! the answer, and the friends the picker offers. Pure logic; wire evidence is in
//! `docs/re-notes/46_group_invite.md`.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::chat::{canonical_group_id, SidebarMember, Thread};
use crate::vn_search::NameQuery;

/// `memberType` the Zalo client sends when the caller names no type.
pub(crate) const DEFAULT_MEMBER_TYPE: i64 = -1;

/// A friend the picker can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// What became of each invited person.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InviteOutcome {
    pub added: Vec<String>,
    /// Refused by the server: user id and error code (empty when it sent none).
    pub rejected: Vec<(String, String)>,
    /// Accepted by the server but not seen in the member list (approval pending, or the list
    /// could not be read back).
    pub unconfirmed: Vec<String>,
}

/// User ids without blanks or repeats, in the order picked.
pub(crate) fn clean_ids(user_ids: &[String]) -> Vec<&str> {
    let mut seen = HashSet::new();
    user_ids.iter().map(|id| id.trim()).filter(|id| !id.is_empty() && seen.insert(*id)).collect()
}

/// Plain request body, or `None` when the group or the people are missing.
pub fn invite_body(group_id: &str, user_ids: &[String], imei: &str) -> Option<Value> {
    let grid = canonical_group_id(group_id);
    let members = clean_ids(user_ids);
    if grid.is_empty() || members.is_empty() {
        return None;
    }
    Some(json!({
        "grid": grid,
        "members": members,
        "memberTypes": vec![DEFAULT_MEMBER_TYPE; members.len()],
        "imei": imei,
        "clientLang": "vi",
    }))
}

fn id_text(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// People the server refused, read from `errorMembers` and `error_data` (`{code: [ids]}`).
pub fn rejected_members(resp: &Value) -> Vec<(String, String)> {
    let data = resp.get("data").filter(|data| data.is_object()).unwrap_or(resp);
    let mut rejected: Vec<(String, String)> = Vec::new();
    for (code, ids) in data.get("error_data").and_then(Value::as_object).into_iter().flatten() {
        for id in ids.as_array().into_iter().flatten().filter_map(id_text) {
            if !rejected.iter().any(|(known, _)| *known == id) {
                rejected.push((id, code.clone()));
            }
        }
    }
    for id in data.get("errorMembers").and_then(Value::as_array).into_iter().flatten().filter_map(id_text) {
        if !rejected.iter().any(|(known, _)| *known == id) {
            rejected.push((id, String::new()));
        }
    }
    rejected
}

/// Every member id in a `getmg-v2` group info object.
pub fn member_ids(info: &Value) -> HashSet<String> {
    info.get("memVerList")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|entry| entry.split('_').next())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

/// Sort the invited people by result. `members` is the list read back after the invite; only
/// people in it count as added.
pub fn classify(user_ids: &[String], rejected: &[(String, String)], members: Option<&HashSet<String>>) -> InviteOutcome {
    let mut outcome = InviteOutcome::default();
    for id in clean_ids(user_ids) {
        if members.is_some_and(|members| members.contains(id)) {
            outcome.added.push(id.to_string());
        } else if let Some(refused) = rejected.iter().find(|(known, _)| known == id) {
            outcome.rejected.push(refused.clone());
        } else {
            outcome.unconfirmed.push(id.to_string());
        }
    }
    outcome
}

impl InviteOutcome {
    /// Message for the user; `name_of` turns an id into a display name.
    pub fn summary(&self, name_of: impl Fn(&str) -> String) -> String {
        let names = |ids: &mut dyn Iterator<Item = &str>| ids.map(&name_of).collect::<Vec<_>>().join(", ");
        let mut parts = Vec::new();
        if !self.added.is_empty() {
            parts.push(format!("Đã thêm vào nhóm: {}.", names(&mut self.added.iter().map(String::as_str))));
        }
        if !self.unconfirmed.is_empty() {
            parts.push(format!(
                "Đã gửi yêu cầu, chưa thấy trong nhóm (có thể đang chờ duyệt): {}.",
                names(&mut self.unconfirmed.iter().map(String::as_str))
            ));
        }
        if !self.rejected.is_empty() {
            let refused: Vec<String> = self
                .rejected
                .iter()
                .map(|(id, code)| if code.is_empty() { name_of(id) } else { format!("{} (mã {code})", name_of(id)) })
                .collect();
            parts.push(format!("Không thêm được: {}.", refused.join(", ")));
        }
        parts.join(" ")
    }
}

/// Friends who can still be added, by name. Groups, strangers, the account itself, its Cloud,
/// official accounts and people already in the group are left out.
pub fn candidates(
    threads: &[Thread],
    friend_ids: &HashSet<String>,
    members: &[SidebarMember],
    own_id: &str,
    send2me_id: &str,
    query: &str,
) -> Vec<Candidate> {
    let present: HashSet<&str> = members.iter().map(|member| member.id.as_str()).collect();
    let query = NameQuery::new(query);
    let mut found: Vec<Candidate> = threads
        .iter()
        .filter(|t| !t.is_group && t.id != own_id && !present.contains(t.id.as_str()))
        .filter(|t| friend_ids.contains(&t.id) || (friend_ids.is_empty() && t.presentation.is_friend == Some(true)))
        .filter(|t| !crate::chat::is_cloud_thread(t, send2me_id) && !crate::chat::is_oa_or_system_thread(t))
        .filter(|t| query.matches(&t.name))
        .map(|t| Candidate { id: t.id.clone(), name: t.name.clone(), avatar: t.avatar.clone() })
        .collect();
    found.sort_by_cached_key(|c| (crate::vn_search::fold_vn_search(&c.name), c.id.clone()));
    found
}
