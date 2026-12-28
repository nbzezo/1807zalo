//! Group membership notices ("X joined", "X left", "X was removed", "X was added").
//!
//! Zalo does not deliver these as chat messages. They arrive as control events
//! (`act_type: "group"`) over the WebSocket control frames and `lp_control`, and the client
//! builds the centred notice itself. This module parses the membership acts and turns each
//! into a `MessageKind::System` row with a deterministic id, so the same event received over
//! both channels, or replayed after a reconnect, merges into one row.
//!
//! Group events also carry the group's current name ([`extract_group_name_controls`]);
//! [`GroupNameBook`] decides when that is a rename.

use serde_json::Value;
use std::borrow::Cow;

use crate::chat::{ChatMessage, Thread};

/// Membership change carried by a group control event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMemberAct {
    /// `act: "join"`: members joined by link or were added by `actor_id`.
    Join,
    /// `act: "leave"`: members left on their own.
    Leave,
    /// `act: "remove_member"`: members were removed by `actor_id`.
    Remove,
    /// `act: "block_member"`: members were removed and blocked by `actor_id`.
    Block,
}

impl GroupMemberAct {
    fn from_wire(act: &str) -> Option<Self> {
        Some(match act {
            "join" => Self::Join,
            "leave" => Self::Leave,
            "remove_member" => Self::Remove,
            "block_member" => Self::Block,
            _ => return None,
        })
    }

    fn id_tag(self) -> &'static str {
        match self {
            Self::Join => "join",
            Self::Leave => "leave",
            Self::Remove => "remove",
            Self::Block => "block",
        }
    }
}

/// One member named by a group control event (`updateMembers[]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupEventMember {
    pub id: String,
    pub name: String,
}

/// Parsed `act_type: "group"` membership control event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupMemberEvent {
    pub act: GroupMemberAct,
    /// Bare group id (no `g` prefix), as used for thread ids.
    pub group_id: String,
    pub group_name: String,
    /// `sourceId`: the member who triggered the change; may be empty.
    pub actor_id: String,
    pub members: Vec<GroupEventMember>,
    /// Event time in milliseconds; `0` when the event carries none.
    pub ts_ms: i64,
    /// Control `actionId`, used for the row id only when the event has no time.
    pub action_id: String,
}

/// Prefix of the row ids built by [`GroupMemberEvent::message_id`].
const NOTICE_ID_PREFIX: &str = "sys_grp_";

/// Prefix of the row ids of [`crate::friend_events`].
pub(crate) const FRIEND_NOTICE_PREFIX: &str = "sys_fr_";

/// What a notice row tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Joined,
    Left,
    Renamed,
    Friend,
    Other,
}

/// What the notice row `id` tells of, as its id says.
pub fn notice_kind(id: &str) -> NoticeKind {
    if id.starts_with(FRIEND_NOTICE_PREFIX) {
        return NoticeKind::Friend;
    }
    match id.strip_prefix(NOTICE_ID_PREFIX).and_then(|rest| rest.split('_').next()) {
        Some("join") => NoticeKind::Joined,
        Some("leave" | "remove" | "block") => NoticeKind::Left,
        Some("rename") => NoticeKind::Renamed,
        _ => NoticeKind::Other,
    }
}

/// True when `id` names a notice row built from a control event. The stored message type
/// is not enough: v0.28.1 and earlier saved these rows as `chat.text`.
pub fn is_notice_id(id: &str) -> bool {
    id.starts_with(NOTICE_ID_PREFIX) || id.starts_with(FRIEND_NOTICE_PREFIX)
}

pub(crate) fn object_or_json(v: &Value) -> Option<Cow<'_, Value>> {
    match v {
        Value::Object(_) => Some(Cow::Borrowed(v)),
        Value::String(s) if s.trim_start().starts_with('{') => serde_json::from_str::<Value>(s.trim())
            .ok()
            .filter(Value::is_object)
            .map(Cow::Owned),
        _ => None,
    }
}

pub(crate) fn str_field(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn control_items(data_node: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    if let Some(arr) = data_node.get("controls").and_then(Value::as_array) {
        out.extend(arr.iter());
    } else if let Some(arr) = data_node.as_array() {
        for item in arr {
            match item.get("controls").and_then(Value::as_array) {
                Some(sub) => out.extend(sub.iter()),
                None => out.push(item),
            }
        }
    } else {
        out.push(data_node);
    }
    out
}

/// Fields every `act_type: "group"` control event shares.
struct GroupControl {
    act: String,
    group_id: String,
    data: Value,
    ts_ms: i64,
    action_id: String,
}

/// Parse one control item as a group event; `None` for any other kind of control.
fn group_control(item: &Value) -> Option<GroupControl> {
    let content = object_or_json(item.get("content").unwrap_or(item))?;
    if content.get("act_type").and_then(Value::as_str) != Some("group") {
        return None;
    }
    let act = content.get("act").and_then(Value::as_str)?.to_string();
    let data = content.get("data").and_then(object_or_json)?.into_owned();
    let group_id = crate::chat::canonical_group_id(&str_field(&data, "groupId"));
    if group_id.is_empty() {
        return None;
    }
    let raw_ts = str_field(&data, "time").parse::<i64>().unwrap_or(0);
    let ts_ms = if raw_ts > 0 && raw_ts < 100_000_000_000 {
        raw_ts.saturating_mul(1000)
    } else {
        raw_ts.max(0)
    };
    let mut action_id = str_field(item, "actionId");
    if action_id.is_empty() {
        action_id = str_field(&content, "actionId");
    }
    Some(GroupControl { act, group_id, data, ts_ms, action_id })
}

/// Extract membership events (`join`, `leave`, `remove_member`, `block_member`) from a control
/// payload (WebSocket `cmd 601`/`602`/`603` or `lp_control`). Other group acts are ignored.
pub fn extract_group_member_controls(data_node: &Value) -> Vec<GroupMemberEvent> {
    let mut out = Vec::new();
    for control in control_items(data_node).into_iter().filter_map(group_control) {
        let Some(act) = GroupMemberAct::from_wire(&control.act) else {
            continue;
        };
        let members: Vec<GroupEventMember> = control
            .data
            .get("updateMembers")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|m| GroupEventMember {
                        id: str_field(m, "id"),
                        name: str_field(m, "dName"),
                    })
                    .filter(|m| !m.id.is_empty() || !m.name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if members.is_empty() {
            continue;
        }
        out.push(GroupMemberEvent {
            act,
            group_name: str_field(&control.data, "groupName"),
            actor_id: str_field(&control.data, "sourceId"),
            group_id: control.group_id,
            members,
            ts_ms: control.ts_ms,
            action_id: control.action_id,
        });
    }
    out
}

/// Name of a group as carried by any `act_type: "group"` control event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupNameEvent {
    /// Bare group id (no `g` prefix), as used for thread ids.
    pub group_id: String,
    pub name: String,
    /// `act: "update"`: the group's own details (name, avatar) were changed by `actor_id`.
    pub is_info_update: bool,
    pub actor_id: String,
    /// Event time in milliseconds; `0` when the event carries none.
    pub ts_ms: i64,
    pub action_id: String,
}

/// Extract the group name carried by each group control event that has a real one.
pub fn extract_group_name_controls(data_node: &Value) -> Vec<GroupNameEvent> {
    control_items(data_node)
        .into_iter()
        .filter_map(group_control)
        .filter_map(|control| {
            let name = str_field(&control.data, "groupName");
            Some(GroupNameEvent {
                name: crate::chat::server_group_name(&control.group_id, &name)?,
                is_info_update: control.act == "update",
                actor_id: str_field(&control.data, "sourceId"),
                group_id: control.group_id,
                ts_ms: control.ts_ms,
                action_id: control.action_id,
            })
        })
        .collect()
}

impl GroupNameEvent {
    /// Stable id of the rename row, like [`GroupMemberEvent::message_id`].
    pub fn message_id(&self) -> Option<String> {
        let stamp = if self.ts_ms > 0 {
            self.ts_ms.to_string()
        } else if !self.action_id.is_empty() {
            format!("a{}", self.action_id)
        } else {
            return None;
        };
        Some(format!("{NOTICE_ID_PREFIX}rename_{}_{stamp}", self.group_id))
    }

    /// Vietnamese rename line; passive when the acting member's name is unknown.
    pub fn notice_text(&self, self_uin: &str, resolve_name: impl Fn(&str) -> Option<String>) -> String {
        let name = &self.name;
        if !self_uin.is_empty() && self.actor_id == self_uin {
            return format!("Bạn đã đổi tên nhóm thành “{name}”");
        }
        match resolve_name(&self.actor_id).filter(|actor| !actor.trim().is_empty()) {
            Some(actor) if !self.actor_id.is_empty() => {
                format!("{} đã đổi tên nhóm thành “{name}”", actor.trim())
            }
            _ => format!("Tên nhóm đã được đổi thành “{name}”"),
        }
    }
}

/// How far the local clock may run ahead of the server before a control event is taken for one
/// that is older than the group list.
const CLOCK_TOLERANCE_MS: i64 = 120_000;

#[derive(Debug, Default)]
struct KnownGroupName {
    name: String,
    /// Server time of the last event applied.
    event_ms: i64,
    /// Local time that event arrived.
    received_ms: i64,
    /// Local time the last group list with this group was requested.
    listed_ms: i64,
}

/// What [`GroupNameBook::observe`] found new.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ObservedNames {
    /// `(group id, name)` to apply to the conversation list.
    pub names: Vec<(String, String)>,
    /// Info updates that really changed a known name; each gets a notice line.
    pub renames: Vec<GroupNameEvent>,
}

/// Last server name of each group of one account. It tells a rename from an avatar-only update
/// (also for groups shown under a local alias), and keeps a replayed old event from undoing a
/// newer name.
#[derive(Debug, Default)]
pub struct GroupNameBook {
    account: String,
    groups: std::collections::HashMap<String, KnownGroupName>,
}

impl GroupNameBook {
    fn select_account(&mut self, account: &str) {
        if self.account != account {
            self.account = account.to_string();
            self.groups.clear();
        }
    }

    /// Record a group list requested at `asked_ms` and return the names to apply: a name set by an
    /// event that arrived while the list was on its way wins over the list.
    pub fn seed(&mut self, account: &str, names: &[(String, String)], asked_ms: i64) -> Vec<(String, String)> {
        self.select_account(account);
        let mut applied = Vec::new();
        for (id, name) in names {
            let known = self.groups.entry(id.clone()).or_default();
            if known.received_ms > asked_ms || known.listed_ms > asked_ms {
                continue;
            }
            known.name.clone_from(name);
            known.listed_ms = asked_ms;
            applied.push((id.clone(), name.clone()));
        }
        applied
    }

    /// Record the names carried by control events received at `now_ms`.
    pub fn observe(&mut self, account: &str, events: &[GroupNameEvent], now_ms: i64) -> ObservedNames {
        self.select_account(account);
        let mut out = ObservedNames::default();
        for event in events {
            let known = self.groups.entry(event.group_id.clone()).or_default();
            let stale = event.ts_ms > 0
                && (event.ts_ms < known.event_ms
                    || event.ts_ms.saturating_add(CLOCK_TOLERANCE_MS) < known.listed_ms);
            if stale {
                continue;
            }
            known.event_ms = known.event_ms.max(event.ts_ms);
            known.received_ms = now_ms;
            if known.name == event.name {
                continue;
            }
            if event.is_info_update && !known.name.is_empty() {
                out.renames.push(event.clone());
            }
            known.name.clone_from(&event.name);
            out.names.push((event.group_id.clone(), event.name.clone()));
        }
        out
    }
}

/// One live thread update per rename, carrying its notice line.
pub fn rename_threads(
    events: &[GroupNameEvent],
    self_uin: &str,
    now_ms: i64,
    resolve_name: impl Fn(&str) -> Option<String>,
) -> Vec<Thread> {
    events
        .iter()
        .filter_map(|event| {
            let ts = if event.ts_ms > 0 { event.ts_ms } else { now_ms };
            let message = ChatMessage {
                kind: crate::message_model::MessageKind::System,
                id: event.message_id()?,
                text: event.notice_text(self_uin, &resolve_name),
                time: crate::clock::message_time(ts),
                ts,
                ..Default::default()
            };
            Some(Thread {
                id: event.group_id.clone(),
                name: event.name.clone(),
                is_group: true,
                messages: vec![message],
                ..Default::default()
            })
        })
        .collect()
}

impl GroupMemberEvent {
    /// Stable row id: the same event always maps to the same id. `None` when the event has
    /// neither a time nor an action id, because such a row could not be de-duplicated.
    pub fn message_id(&self) -> Option<String> {
        let stamp = if self.ts_ms > 0 {
            self.ts_ms.to_string()
        } else if !self.action_id.is_empty() {
            format!("a{}", self.action_id)
        } else {
            return None;
        };
        let first = self
            .members
            .iter()
            .map(|m| m.id.as_str())
            .find(|id| !id.is_empty())
            .unwrap_or("0");
        Some(format!(
            "{NOTICE_ID_PREFIX}{}_{}_{stamp}_{first}_{}",
            self.act.id_tag(),
            self.group_id,
            self.members.len()
        ))
    }

    /// Vietnamese notice line. `self_uin` marks the signed-in user ("Bạn"/"bạn");
    /// `resolve_name` maps the acting member's id to a display name when one is known.
    pub fn notice_text(&self, self_uin: &str, resolve_name: impl Fn(&str) -> Option<String>) -> String {
        let is_self = |id: &str| !id.is_empty() && !self_uin.is_empty() && id == self_uin;
        let self_is_member = self.members.iter().any(|m| is_self(&m.id));
        let only_self = self_is_member && self.members.len() == 1;
        let names: Vec<String> = self
            .members
            .iter()
            .map(|m| {
                if is_self(&m.id) {
                    "bạn".to_string()
                } else if m.name.is_empty() {
                    "một thành viên".to_string()
                } else {
                    m.name.clone()
                }
            })
            .collect();
        let who = names.join(", ");
        let who_cap = {
            let mut chars = who.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        };
        let actor_is_member = self.members.iter().any(|m| !m.id.is_empty() && m.id == self.actor_id);
        let actor: Option<String> = if self.actor_id.is_empty() || actor_is_member {
            None
        } else if is_self(&self.actor_id) {
            Some("Bạn".to_string())
        } else {
            resolve_name(&self.actor_id)
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
        };
        match self.act {
            GroupMemberAct::Join => match actor {
                Some(a) => format!("{a} đã thêm {who} vào nhóm"),
                None if self.actor_id.is_empty() || actor_is_member => {
                    format!("{who_cap} đã tham gia nhóm")
                }
                None => format!("{who_cap} đã được thêm vào nhóm"),
            },
            GroupMemberAct::Leave => format!("{who_cap} đã rời khỏi nhóm"),
            GroupMemberAct::Remove => match actor {
                Some(a) if !only_self => format!("{a} đã xóa {who} khỏi nhóm"),
                Some(a) => format!("{a} đã xóa bạn khỏi nhóm"),
                None => format!("{who_cap} đã bị xóa khỏi nhóm"),
            },
            GroupMemberAct::Block => match actor {
                Some(a) => format!("{a} đã chặn {who} khỏi nhóm"),
                None => format!("{who_cap} đã bị chặn khỏi nhóm"),
            },
        }
    }

    /// Build the system row for this event. `now_ms` is used only when the event has no time.
    pub fn to_message(
        &self,
        self_uin: &str,
        now_ms: i64,
        resolve_name: impl Fn(&str) -> Option<String>,
    ) -> Option<ChatMessage> {
        let id = self.message_id()?;
        let ts = if self.ts_ms > 0 { self.ts_ms } else { now_ms };
        Some(ChatMessage {
            kind: crate::message_model::MessageKind::System,
            id,
            text: self.notice_text(self_uin, resolve_name),
            time: crate::clock::message_time(ts),
            ts,
            ..Default::default()
        })
    }
}

/// Group the notices of `events` into one live thread update per group.
pub fn notice_threads(
    events: &[GroupMemberEvent],
    self_uin: &str,
    now_ms: i64,
    resolve_name: impl Fn(&str) -> Option<String>,
) -> Vec<Thread> {
    let mut threads: Vec<Thread> = Vec::new();
    for ev in events {
        let Some(msg) = ev.to_message(self_uin, now_ms, &resolve_name) else {
            continue;
        };
        let idx = match threads.iter().position(|t| t.id == ev.group_id) {
            Some(idx) => idx,
            None => {
                threads.push(Thread {
                    id: ev.group_id.clone(),
                    name: ev.group_name.clone(),
                    is_group: true,
                    ..Default::default()
                });
                threads.len() - 1
            }
        };
        let Some(thread) = threads.get_mut(idx) else {
            continue;
        };
        if thread.name.is_empty() {
            thread.name = ev.group_name.clone();
        }
        if !thread.messages.iter().any(|m| m.id == msg.id) {
            thread.messages.push(msg);
        }
    }
    threads
}
