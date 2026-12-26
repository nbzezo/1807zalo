//! Finding an account by its phone number.

use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{FriendshipStatus, PhoneLookupResult, Thread, VanishSetting};

/// Digits from which on the text of the search box is taken for a phone number.
const MIN_DIGITS: usize = 8;

/// The dialog that looks a phone number up, and its last answer.
#[derive(Debug, Default)]
pub struct PhoneLookup {
    pub open: bool,
    pub text: String,
    /// Number that is being looked up.
    asked: Option<String>,
    pub found: Option<PhoneLookupResult>,
    pub error: Option<String>,
}

impl PhoneLookup {
    pub fn is_busy(&self) -> bool {
        self.asked.is_some()
    }

    /// Open the dialog, with the number in the search box unless one was typed already.
    pub fn open_with(&mut self, search: &str) {
        self.open = true;
        let digits = search.chars().filter(char::is_ascii_digit).count();
        if digits >= MIN_DIGITS && self.text.is_empty() {
            self.text = search.trim().to_owned();
        }
    }

    /// Look the typed number up. `None` while the box is empty.
    pub fn ask(&mut self, origin: AccountStamp) -> Option<WorkerCmd> {
        let phone = self.text.trim().to_owned();
        if phone.is_empty() {
            return None;
        }
        self.asked = Some(phone.clone());
        (self.found, self.error) = (None, None);
        Some(WorkerCmd::LookupPhone { origin, phone })
    }

    /// The number could not be handed to the worker.
    pub fn not_sent(&mut self) {
        self.asked = None;
        self.error = Some("ứng dụng chưa sẵn sàng, vui lòng thử lại".into());
    }

    /// Take the answer for `phone` and open the dialog again. Returns what the user is told, `None`
    /// when another number was asked for since or nobody was found.
    pub fn answered(&mut self, phone: &str, result: Result<PhoneLookupResult, String>) -> Option<String> {
        if self.asked.as_deref() != Some(phone) {
            return None;
        }
        self.asked = None;
        self.open = true;
        match result {
            Ok(found) => {
                let told = format!("Đã tìm thấy tài khoản: {}", found.display_name);
                self.found = Some(found);
                Some(told)
            }
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// Whether `user_id` is a friend is known now.
    pub fn set_friendship(&mut self, user_id: &str, status: FriendshipStatus) {
        if let Some(found) = self.found.as_mut().filter(|found| found.user_id == user_id) {
            found.friendship = status;
        }
    }
}

/// How the account found stands to the user.
pub fn friendship_name(status: FriendshipStatus) -> &'static str {
    match status {
        FriendshipStatus::Friend => "Bạn bè",
        FriendshipStatus::IncomingPending => "Chờ bạn đồng ý",
        FriendshipStatus::OutgoingPending => "Đã gửi lời mời",
        FriendshipStatus::Stranger => "Chưa kết bạn",
        FriendshipStatus::Unknown => "Đang kiểm tra…",
    }
}

/// When messages with `user_id` delete themselves, as stored on this machine. A new conversation
/// saved without it would turn that off.
pub fn stored_vanish(uin: &str, user_id: &str) -> Option<VanishSetting> {
    let store = crate::store::MessageStore::open(&crate::store::db_path_for_account(uin)).ok()?;
    let (duration_sec, started_at_sec) = store.load_thread_vanish(user_id).filter(|(duration, _)| *duration > 0)?;
    Some(VanishSetting { duration_sec, started_at_sec })
}

/// Empty conversation with the account that was found.
pub fn new_conversation(found: PhoneLookupResult, vanish: Option<VanishSetting>) -> Thread {
    Thread {
        id: found.user_id,
        name: found.display_name,
        preview: format!("SĐT: {}", found.phone),
        time: crate::ui::clock(),
        avatar: Some(found.avatar).filter(|url| !url.is_empty()),
        vanish,
        ..Thread::default()
    }
}

/// Empty conversation with `person`. `vanish`: see [`stored_vanish`].
pub fn new_chat(person: &crate::chat::SidebarMember, vanish: Option<VanishSetting>) -> Thread {
    Thread {
        id: person.id.clone(),
        name: person.name.clone(),
        preview: "Bắt đầu cuộc trò chuyện".to_owned(),
        time: crate::ui::clock(),
        avatar: person.avatar.clone(),
        vanish,
        ..Thread::default()
    }
}

/// Told once the conversation with `name` is open.
pub fn chat_opened(name: &str) -> String {
    format!("Đã mở cuộc trò chuyện với {name}")
}
