//! Changes of friendship told by the server: `act_type: "fr"` control events.
//!
//! See `docs/re-notes/53_friend_events.md` for the data and where it is known from.

use serde_json::Value;

use crate::chat::{ChatMessage, FriendshipStatus, Thread};
use crate::group_events::{control_items, object_or_json, str_field};

/// What happened between the user and somebody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendAct {
    /// They are friends now, whoever asked.
    Befriended,
    Unfriended,
    /// One asked the other to become friends.
    Asked,
    /// The request was taken back or turned down.
    RequestEnded,
}

/// One change of friendship.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendEvent {
    pub act: FriendAct,
    /// Who asked, or the other one when the event names nobody else.
    pub from: String,
    /// Who was asked; empty when the event names one person only.
    pub to: String,
    /// What was written with a request.
    pub greeting: String,
    pub action_id: String,
}

/// The changes of friendship in a control payload (WebSocket `cmd 601`/`602`/`603` or `lp_control`).
/// A request comes twice, as `req` and as `req_v2`: only the second counts.
pub fn extract_friend_controls(data_node: &Value) -> Vec<FriendEvent> {
    control_items(data_node).into_iter().filter_map(friend_control).collect()
}

fn friend_control(item: &Value) -> Option<FriendEvent> {
    let content = object_or_json(item.get("content").unwrap_or(item))?;
    if content.get("act_type").and_then(Value::as_str) != Some("fr") {
        return None;
    }
    let act = match content.get("act").and_then(Value::as_str)? {
        "add" => FriendAct::Befriended,
        "remove" => FriendAct::Unfriended,
        "req_v2" => FriendAct::Asked,
        "reject" | "undo_req" => FriendAct::RequestEnded,
        _ => return None,
    };
    let (from, to, greeting) = match act {
        FriendAct::Befriended | FriendAct::Unfriended => {
            (str_field(&content, "data").trim_matches('"').to_owned(), String::new(), String::new())
        }
        FriendAct::Asked | FriendAct::RequestEnded => {
            let data = content.get("data").and_then(object_or_json)?;
            (str_field(&data, "fromUid"), str_field(&data, "toUid"), str_field(&data, "message"))
        }
    };
    let is_id = |id: &str| id.len() > 1 && id.bytes().all(|b| b.is_ascii_digit());
    if !is_id(&from) || !(to.is_empty() || is_id(&to)) {
        return None;
    }
    let mut action_id = str_field(item, "actionId");
    if action_id.is_empty() {
        action_id = str_field(&content, "actionId");
    }
    Some(FriendEvent { act, from, to, greeting, action_id })
}

impl FriendEvent {
    /// A friendship that began in this app, which the user was told of already.
    pub fn begun(user_id: &str) -> Self {
        Self {
            act: FriendAct::Befriended,
            from: user_id.to_owned(),
            to: String::new(),
            greeting: String::new(),
            action_id: String::new(),
        }
    }

    /// The other person, seen from the account `own_id`.
    pub fn person(&self, own_id: &str) -> &str {
        if self.from == own_id {
            &self.to
        } else {
            &self.from
        }
    }

    /// How the other person stands to `own_id` from now on.
    pub fn status(&self, own_id: &str) -> FriendshipStatus {
        match self.act {
            FriendAct::Befriended => FriendshipStatus::Friend,
            FriendAct::Asked if self.from == own_id => FriendshipStatus::OutgoingPending,
            FriendAct::Asked => FriendshipStatus::IncomingPending,
            FriendAct::Unfriended | FriendAct::RequestEnded => FriendshipStatus::Stranger,
        }
    }

    /// What the user is told, if it is worth telling: a new friend, or a request of `name`.
    pub fn notice(&self, own_id: &str, name: &str) -> Option<String> {
        match self.act {
            FriendAct::Befriended => Some(format!("Bạn và {name} đã trở thành bạn bè")),
            FriendAct::Asked if self.from != own_id && self.greeting.is_empty() => {
                Some(format!("{name} muốn kết bạn với bạn"))
            }
            FriendAct::Asked if self.from != own_id => {
                Some(format!("{name} muốn kết bạn với bạn: “{}”", self.greeting))
            }
            _ => None,
        }
    }

    /// Id of the line in the conversation. The same for every repetition of the event.
    fn notice_id(&self, own_id: &str) -> String {
        format!("{}{}_{}", crate::group_events::FRIEND_NOTICE_PREFIX, self.person(own_id), self.action_id)
    }

    /// Whether the user was told of this event before. The server repeats events after each
    /// connection without the time they happened, so a repetition would look like news.
    ///
    /// # Errors
    /// Returns an error if the database cannot be read.
    pub fn was_told(&self, own_id: &str, store: &crate::store::MessageStore) -> anyhow::Result<bool> {
        if self.action_id.is_empty() {
            return Ok(false);
        }
        let befriended = self.act == FriendAct::Befriended;
        store.friend_notice_told(self.person(own_id), &self.notice_id(own_id), befriended)
    }

    /// The conversation with the other person as the event leaves it, with its notice as a line.
    /// An event without an id gives no line, because it could not be told from its repetition.
    pub fn thread(&self, own_id: &str, name: &str, avatar: Option<String>, now_ms: i64) -> Thread {
        let mut thread =
            Thread { id: self.person(own_id).to_owned(), name: name.to_owned(), avatar, ..Thread::default() };
        if self.act == FriendAct::Befriended {
            thread.presentation.is_friend = Some(true);
        }
        if let Some(text) = self.notice(own_id, name).filter(|_| !self.action_id.is_empty()) {
            thread.messages.push(ChatMessage {
                kind: crate::message_model::MessageKind::System,
                id: self.notice_id(own_id),
                text,
                time: crate::clock::message_time(now_ms),
                ts: now_ms,
                ..Default::default()
            });
        }
        thread
    }
}
