//! The computers an account is linked to ("thiết bị đang đăng nhập"). Pure logic; where the
//! shapes come from is in `docs/re-notes/56_own_account.md`.

use serde_json::{json, Value};

use crate::group_events::{object_or_json, str_field};

/// Zalo asks to try again later.
pub const ERR_WAIT: i64 = 221;
/// Longest name of a device that is shown.
const NAME_LIMIT: usize = 40;

/// A device that is linked besides the phone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkedDevice {
    /// What Zalo calls its kind. Empty when it does not tell.
    pub name: String,
    /// When the link ends, in milliseconds since the epoch; `0` when it is not told.
    pub until_ms: i64,
}

/// What Zalo tells about the devices of an account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkedDevices {
    /// Whether the account has a main phone.
    pub has_phone: bool,
    pub others: Vec<LinkedDevice>,
}

/// Parameters of `/api/devices/linked`.
pub fn list_body(imei: &str) -> Value {
    json!({ "imei": imei })
}

/// The kind of a device in words, when Zalo's word for it says something.
fn kind_of(platform: &str) -> String {
    let said = platform.trim();
    let lower = said.to_lowercase();
    let known = [
        ("windows", "Máy tính Windows"),
        ("win32", "Máy tính Windows"),
        ("macos", "Máy Mac"),
        ("darwin", "Máy Mac"),
        ("ipad", "iPad"),
        ("tablet", "Máy tính bảng"),
        ("web", "Trình duyệt (Zalo Web)"),
        ("pc", "Máy tính"),
    ];
    if let Some((_, name)) = known.iter().find(|(word, _)| lower.contains(word)) {
        return (*name).to_owned();
    }
    let is_name = said.chars().any(char::is_alphabetic) && said.chars().count() <= NAME_LIMIT;
    if is_name { said.to_owned() } else { String::new() }
}

impl LinkedDevices {
    /// Read an answer to `/api/devices/linked`.
    pub fn of(answer: &Value) -> Option<Self> {
        let data = answer.get("data").and_then(object_or_json);
        let devices = data.as_deref().unwrap_or(answer).get("devices").and_then(object_or_json)?;
        let others = devices.get("companions").and_then(Value::as_array).into_iter().flatten();
        let read = |device: &Value| LinkedDevice {
            name: kind_of(&str_field(device, "platform")),
            until_ms: crate::clock::normalize_ts_ms(str_field(device, "expireTs").parse().unwrap_or(0)),
        };
        Some(Self {
            has_phone: !matches!(str_field(&devices, "masterId").as_str(), "" | "0"),
            others: others.map(read).collect(),
        })
    }

    /// The devices Zalo names, and how many it does not.
    pub fn named(&self) -> (Vec<&LinkedDevice>, usize) {
        let (named, unnamed): (Vec<_>, Vec<_>) = self.others.iter().partition(|device| !device.name.is_empty());
        (named, unnamed.len())
    }
}
