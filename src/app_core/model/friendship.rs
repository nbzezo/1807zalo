//! Becoming friends and ending requests: what the user is told, and what the server's answer means.

use serde_json::Value;

use crate::chat::FriendshipStatus;

/// What the user does about somebody's friendship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FriendStep {
    /// Send a request.
    Ask,
    Accept,
    Reject,
    /// Take the request back.
    Undo,
}

impl FriendStep {
    /// How the other one stands to the user once it is done.
    pub fn leads_to(self) -> FriendshipStatus {
        match self {
            Self::Ask => FriendshipStatus::OutgoingPending,
            Self::Accept => FriendshipStatus::Friend,
            Self::Reject | Self::Undo => FriendshipStatus::Stranger,
        }
    }

    pub fn done(self, name: &str) -> String {
        match self {
            Self::Ask => format!("Đã gửi lời mời kết bạn tới {name}."),
            Self::Accept => format!("Đã đồng ý kết bạn với {name}!"),
            Self::Reject => format!("Đã từ chối lời mời kết bạn của {name}."),
            Self::Undo => format!("Đã hủy lời mời kết bạn tới {name}."),
        }
    }

    pub fn failed(self, name: &str, why: &str) -> String {
        match self {
            Self::Ask => format!("Không thể gửi lời mời kết bạn tới {name}: {why}"),
            Self::Accept => format!("Không thể đồng ý kết bạn với {name}: {why}"),
            Self::Reject => format!("Không thể từ chối lời mời kết bạn của {name}: {why}"),
            Self::Undo => format!("Không thể hủy lời mời kết bạn tới {name}: {why}"),
        }
    }
}

/// Told when a request goes to the server. What came of it follows, see [`FriendStep::done`].
pub fn asking(name: &str) -> String {
    format!("Đang gửi lời mời kết bạn tới {name}…")
}

/// An answer of the server that names an error is a failure.
///
/// # Errors
/// Returns the words of the server, or its code when it gives none.
pub fn checked(answer: anyhow::Result<Value>) -> Result<(), String> {
    let answer = answer.map_err(|error| error.to_string())?;
    let code = answer.get("error_code").and_then(|code| code.as_i64().or_else(|| code.as_str()?.trim().parse().ok()));
    match code.filter(|code| *code != 0) {
        None => Ok(()),
        Some(code) => {
            let words = answer.get("error_message").and_then(Value::as_str).filter(|words| !words.trim().is_empty());
            Err(words.map_or_else(|| format!("mã {code}"), str::to_owned))
        }
    }
}
