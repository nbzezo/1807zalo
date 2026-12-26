//! The PIN of hidden conversations: set, changed, taken away or forgotten.

use zeroize::Zeroizing;

use crate::app_core::settings::AppSettings;
use crate::app_lock::{create_hidden_pin_digest, validate_passcode, verify_hidden_pin_digest, PasscodeMode};
use crate::chat::Thread;

/// What is done with the PIN itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinTask {
    Set,
    Change,
    Remove,
    /// The PIN is forgotten: take it away and show every hidden conversation.
    Forget,
}

impl PinTask {
    pub fn title(self) -> &'static str {
        match self {
            Self::Set => "Thiết lập mã PIN ẩn trò chuyện",
            Self::Change => "Đổi mã PIN ẩn trò chuyện",
            Self::Remove => "Tắt mã PIN ẩn trò chuyện",
            Self::Forget => "Quên mã PIN ẩn trò chuyện?",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Set => "Nhập mã PIN gồm 4 chữ số để khoá riêng các cuộc trò chuyện đã ẩn.",
            Self::Change => "Xác nhận mã PIN hiện tại rồi nhập mã PIN 4 chữ số mới.",
            Self::Remove => "Nhập mã PIN hiện tại để tắt bảo vệ mã PIN cho các cuộc trò chuyện ẩn.",
            Self::Forget => "Thao tác này sẽ xoá mã PIN hiện tại và bỏ ẩn toàn bộ các cuộc trò chuyện đang ẩn trên thiết bị. Lịch sử tin nhắn vẫn được giữ nguyên.",
        }
    }

    pub fn button(self) -> &'static str {
        match self {
            Self::Set => "Lưu mã PIN",
            Self::Change => "Đổi mã PIN",
            Self::Remove => "Tắt mã PIN",
            Self::Forget => "Xoá PIN & bỏ ẩn tất cả",
        }
    }

    pub fn asks_current(self) -> bool {
        matches!(self, Self::Change | Self::Remove)
    }

    pub fn asks_new(self) -> bool {
        matches!(self, Self::Set | Self::Change)
    }

    pub fn told(self) -> &'static str {
        match self {
            Self::Set => "🔒 Đã bật mã PIN bảo vệ cuộc trò chuyện ẩn",
            Self::Change => "✅ Đã đổi mã PIN ẩn trò chuyện",
            Self::Remove => "Đã tắt mã PIN bảo vệ trò chuyện ẩn",
            Self::Forget => "Đã xoá mã PIN và bỏ ẩn tất cả cuộc trò chuyện",
        }
    }
}

/// What was typed. Not `Debug`: it holds the PIN.
#[derive(Default)]
pub struct TypedPins {
    pub current: Zeroizing<String>,
    pub new: Zeroizing<String>,
    pub confirm: Zeroizing<String>,
}

/// Whether `pin` opens the hidden conversations.
pub fn is_right(pin: &str, settings: &AppSettings) -> bool {
    verify_hidden_pin_digest(pin, &settings.hidden_chat_pin_salt, &settings.hidden_chat_pin_hash)
}

/// Do `task` in `settings`, or say why not. The caller stores the settings and locks what was open.
pub fn apply(task: PinTask, typed: &TypedPins, settings: &mut AppSettings) -> Result<(), String> {
    if task.asks_current() && !is_right(&typed.current, settings) {
        return Err("Mã PIN hiện tại không đúng".into());
    }
    if task.asks_new() {
        validate_passcode(PasscodeMode::Pin4, &typed.new)?;
        if typed.new != typed.confirm {
            let differs = if task == PinTask::Set {
                "Mã PIN xác nhận không khớp"
            } else {
                "Mã PIN mới xác nhận không khớp"
            };
            return Err(differs.into());
        }
        let (salt, hash) = create_hidden_pin_digest(&typed.new).map_err(|err| err.to_string())?;
        settings.hidden_chat_pin_enabled = true;
        settings.hidden_chat_pin_salt = salt;
        settings.hidden_chat_pin_hash = hash;
    } else {
        settings.hidden_chat_pin_enabled = false;
        settings.hidden_chat_pin_salt.clear();
        settings.hidden_chat_pin_hash.clear();
    }
    Ok(())
}

/// Show every hidden conversation again. Returns their ids and whether each is a group, to tell the server.
pub fn show_all(settings: &mut AppSettings, threads: &mut [Thread]) -> Vec<(String, bool)> {
    let is_hidden = |thread: &Thread| super::inbox::is_hidden(settings, &thread.id, thread.presentation.hidden);
    let hidden = threads.iter().filter(|thread| is_hidden(thread)).map(|thread| (thread.id.clone(), thread.is_group));
    let hidden = hidden.collect();
    settings.hidden_threads.clear();
    for thread in threads {
        thread.presentation.hidden = false;
    }
    hidden
}
