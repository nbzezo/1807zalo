//! Reminders a whole conversation shares ("nhắc hẹn chung"), kept on the board of the group or of
//! two friends: the requests, the lists Zalo answers with, the card in a chat and the word that one
//! is due. Pure logic; where the shapes come from is in `docs/re-notes/55_chat_tools.md`.

use serde_json::{json, Value};

use crate::group_events::{control_items, object_or_json, str_field};

/// Beginning of the text of a message with a shared reminder.
pub const REMINDER_TEXT_PREFIX: &str = "[Nhắc hẹn]";
const SIGN: &str = "⏰";
/// Color of the calendar tile Zalo draws on phones.
const COLOR: i64 = -16_245_706;
/// `actionId` in a card that is about a reminder.
const OPEN_ACTION: &str = "action.open.reminder";
/// Reminders asked for at once.
const PAGE: usize = 50;

/// How often a reminder comes back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Weekly,
    Monthly,
}

impl Repeat {
    pub const ALL: [Self; 4] = [Self::Never, Self::Daily, Self::Weekly, Self::Monthly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Không",
            Self::Daily => "Hằng ngày",
            Self::Weekly => "Hằng tuần",
            Self::Monthly => "Hằng tháng",
        }
    }

    fn code(self) -> i64 {
        match self {
            Self::Never => 0,
            Self::Daily => 1,
            Self::Weekly => 2,
            Self::Monthly => 3,
        }
    }

    fn of(code: i64) -> Self {
        Self::ALL.into_iter().find(|repeat| repeat.code() == code).unwrap_or_default()
    }
}

/// What the user typed for a reminder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReminderDraft {
    pub title: String,
    /// In milliseconds since the epoch.
    pub start_ms: i64,
    pub repeat: Repeat,
}

/// A reminder as Zalo keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedReminder {
    pub id: String,
    pub title: String,
    /// The first time, in milliseconds since the epoch.
    pub start_ms: i64,
    #[serde(default)]
    pub repeat: Repeat,
    /// Account of the person who made it. Empty when it was not told.
    #[serde(default)]
    pub creator: String,
}

/// The conversation a reminder is for, as the board names it, and the signed-in account.
#[derive(Debug, Clone, Copy)]
pub struct Board<'a> {
    pub id: &'a str,
    pub is_group: bool,
    pub own_id: &'a str,
    pub imei: &'a str,
}

/// A request to the board: its path and parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub path: &'static str,
    pub body: Value,
}

impl Board<'_> {
    pub fn create(&self, draft: &ReminderDraft) -> Ask {
        let title = draft.title.trim();
        if self.is_group {
            let body = json!({
                "grid": self.id,
                "type": 0,
                "color": COLOR,
                "emoji": SIGN,
                "startTime": draft.start_ms,
                "duration": -1,
                "params": json!({ "title": title }).to_string(),
                "repeat": draft.repeat.code(),
                "src": 1,
                "imei": self.imei,
                "pinAct": 0,
            });
            return Ask { path: "/api/board/topic/createv2", body };
        }
        let reminder = json!({
            "toUid": self.id,
            "type": 0,
            "color": COLOR,
            "emoji": SIGN,
            "startTime": draft.start_ms,
            "duration": -1,
            "params": { "title": title },
            "needPin": false,
            "repeat": draft.repeat.code(),
            "creatorUid": self.own_id,
            "src": 1,
        });
        let body = json!({ "objectData": reminder.to_string(), "imei": self.imei });
        Ask { path: "/api/board/oneone/create", body }
    }

    pub fn change(&self, reminder: &str, draft: &ReminderDraft) -> Ask {
        let title = draft.title.trim();
        if self.is_group {
            let body = json!({
                "grid": self.id,
                "type": 0,
                "color": COLOR,
                "emoji": SIGN,
                "startTime": draft.start_ms,
                "duration": -1,
                "params": json!({ "title": title }).to_string(),
                "topicId": reminder,
                "repeat": draft.repeat.code(),
                "imei": self.imei,
                "pinAct": 2,
            });
            return Ask { path: "/api/board/topic/updatev2", body };
        }
        let changed = json!({
            "toUid": self.id,
            "type": 0,
            "color": COLOR,
            "emoji": SIGN,
            "startTime": draft.start_ms,
            "duration": -1,
            "params": { "title": title },
            "needPin": false,
            "reminderId": reminder,
            "repeat": draft.repeat.code(),
        });
        Ask { path: "/api/board/oneone/update", body: json!({ "objectData": changed.to_string() }) }
    }

    pub fn remove(&self, reminder: &str) -> Ask {
        if self.is_group {
            let body = json!({ "grid": self.id, "topicId": reminder, "imei": self.imei });
            return Ask { path: "/api/board/topic/remove", body };
        }
        Ask { path: "/api/board/oneone/remove", body: json!({ "uid": self.id, "reminderId": reminder }) }
    }

    pub fn list(&self) -> Ask {
        let whose = if self.is_group { "group_id" } else { "uid" };
        let page = json!({
            whose: self.id,
            "board_type": 1,
            "page": 1,
            "count": PAGE,
            "last_id": 0,
            "last_type": 0,
        });
        let mut body = json!({ "objectData": page.to_string() });
        if self.is_group {
            body["imei"] = json!(self.imei);
        }
        Ask { path: if self.is_group { "/api/board/listReminder" } else { "/api/board/oneone/list" }, body }
    }
}

fn number(from: &Value, key: &str) -> i64 {
    str_field(from, key).parse().unwrap_or(0)
}

fn first(from: &Value, keys: &[&str]) -> String {
    keys.iter().map(|key| str_field(from, key)).find(|text| !text.is_empty() && text != "0").unwrap_or_default()
}

/// What a reminder is called: in `params`, or in the words sent with it.
fn title_in(from: &Value) -> Option<String> {
    let named = |value: &Value| {
        let object = object_or_json(value)?;
        Some(str_field(&object, "title")).filter(|title| !title.is_empty())
    };
    let title = ["params", "msg"].iter().find_map(|key| from.get(*key).and_then(named));
    title.or_else(|| Some(str_field(from, "title")).filter(|title| !title.is_empty()))
}

/// One reminder of an answer. `None` when it has no number or no time.
pub fn reminder_of(from: &Value) -> Option<SharedReminder> {
    let id = first(from, &["reminderId", "topicId", "id"]);
    let start_ms = crate::clock::normalize_ts_ms(number(from, "startTime"));
    if id.is_empty() || start_ms <= 0 {
        return None;
    }
    Some(SharedReminder {
        id,
        title: title_in(from).unwrap_or_default(),
        start_ms,
        repeat: Repeat::of(number(from, "repeat")),
        creator: first(from, &["creatorId", "creatorUid"]),
    })
}

/// What an answer is about. Zalo writes some of them as text inside the text.
fn answer_data(answer: &Value) -> Value {
    let mut data = answer.get("data").cloned().unwrap_or(Value::Null);
    for _ in 0..2 {
        match &data {
            Value::String(text) => data = serde_json::from_str(text).unwrap_or(Value::Null),
            Value::Object(object) if object.len() == 1 && object.contains_key("data") => data = data["data"].take(),
            _ => break,
        }
    }
    data
}

/// The reminder that was made or changed.
pub fn made(answer: &Value) -> Option<SharedReminder> {
    reminder_of(&answer_data(answer))
}

/// The reminders of a conversation, those that come first at the top.
pub fn listed(answer: &Value) -> Vec<SharedReminder> {
    let data = answer_data(answer);
    let items = data.as_array().or_else(|| ["reminders", "items", "topics"].iter().find_map(|key| data.get(*key)?.as_array()));
    let mut all: Vec<_> = items.into_iter().flatten().filter_map(reminder_of).collect();
    all.sort_by_key(|reminder| reminder.start_ms);
    all
}

impl SharedReminder {
    /// Text of a message with this reminder.
    pub fn text(&self) -> String {
        format!("{REMINDER_TEXT_PREFIX} {}", self.title)
    }

    /// When it comes next after `now_ms`. One that is over keeps its last time.
    pub fn next_ms(&self, now_ms: i64) -> i64 {
        use chrono::{Days, Months};
        let Some(start) = crate::clock::local_datetime(self.start_ms) else { return self.start_ms };
        if self.repeat == Repeat::Never || self.start_ms > now_ms {
            return self.start_ms;
        }
        let Some(now) = crate::clock::local_datetime(now_ms) else { return self.start_ms };
        let days = (now.date_naive() - start.date_naive()).num_days().max(0).unsigned_abs();
        let step = |count: u64| match self.repeat {
            Repeat::Never => None,
            Repeat::Daily => start.checked_add_days(Days::new(count)),
            Repeat::Weekly => start.checked_add_days(Days::new(7 * count)),
            Repeat::Monthly => start.checked_add_months(Months::new(u32::try_from(count).ok()?)),
        };
        let from = match self.repeat {
            Repeat::Never | Repeat::Daily => days,
            Repeat::Weekly => days / 7,
            Repeat::Monthly => days / 31,
        };
        let next = (from..from + 4).filter_map(step).map(|at| at.timestamp_millis()).find(|at| *at > now_ms);
        next.unwrap_or(self.start_ms)
    }
}

/// The reminder in the content of a card message.
pub fn card_of(content: &Value) -> Option<SharedReminder> {
    let params = content.get("params").and_then(object_or_json)?;
    let actions = params.get("actions").and_then(Value::as_array)?;
    let action = actions.iter().find(|action| action.get("actionId").and_then(Value::as_str) == Some(OPEN_ACTION))?;
    let data = action.get("data").and_then(object_or_json)?;
    let inner = data.get("data").and_then(object_or_json);
    let mut reminder = reminder_of(inner.as_deref().unwrap_or(&data))?;
    if reminder.title.is_empty() {
        reminder.title = str_field(content, "title").trim_start_matches([' ', '⏰']).trim().to_owned();
    }
    (!reminder.title.is_empty()).then_some(reminder)
}

/// A reminder whose time came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderDue {
    pub is_group: bool,
    /// The group, or the two people of a conversation. No prefix.
    places: Vec<String>,
    pub title: String,
    pub start_ms: i64,
    /// How long before its time Zalo tells of it. Empty when it is time.
    pub ahead: &'static str,
}

impl ReminderDue {
    /// Bare id of the conversation, for the account `own_id`.
    pub fn place(&self, own_id: &str) -> Option<&str> {
        self.places.iter().map(String::as_str).find(|id| self.is_group || *id != own_id)
    }
}

/// The reminders that `controls` say are due.
pub fn extract_due(controls: &Value) -> Vec<ReminderDue> {
    control_items(controls).into_iter().filter_map(due_of).collect()
}

fn due_of(item: &Value) -> Option<ReminderDue> {
    let content = object_or_json(item.get("content").unwrap_or(item))?;
    let is_group = match str_field(&content, "act").as_str() {
        "remind_topic" => true,
        "remind_reminder11" => false,
        _ => return None,
    };
    let data = content.get("data").and_then(object_or_json)?;
    let keys: &[&str] = if is_group { &["group_id", "groupId"] } else { &["toUid", "creatorUid", "uid", "fromUid"] };
    let places = keys.iter().map(|key| crate::chat::canonical_group_id(&str_field(&data, key)));
    let places: Vec<String> = places.filter(|id| !id.is_empty()).collect();
    let title = title_in(&data).unwrap_or_else(|| str_field(&data, "msg"));
    let title = title.trim_start_matches([' ', '⏰']).trim().to_owned();
    if places.is_empty() || title.is_empty() {
        return None;
    }
    let ahead = match str_field(&data, "remindType").as_str() {
        "0" => "Còn 30 phút",
        "2" => "Còn 1 ngày",
        _ => "",
    };
    let start_ms = crate::clock::normalize_ts_ms(number(&data, "startTime"));
    Some(ReminderDue { is_group, places, title, start_ms, ahead })
}
