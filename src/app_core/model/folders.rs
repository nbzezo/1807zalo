//! Folders of the conversation list and the window that manages them.

use crate::app_core::settings::{AppSettings, ChatFolder};
use crate::labels::LabelTarget;

use super::labels::LabelChange;

pub const TITLE: &str = "Quản lý thư mục chat";
pub const ABOUT: &str = "Nhóm hội thoại thành tab lọc kiểu Telegram.";
pub const NEW_NAME: &str = "Tên thư mục mới…";
pub const ADD: &str = "+ Thêm";
pub const DELETE: &str = "Xóa";
pub const NONE_YET: &str = "Chưa có thư mục nào.";
pub const LABELS: &str = "Nhãn (khớp ít nhất một nhãn):";
/// Said when a folder keeps its labels, and so stays too.
pub const NOT_DELETED: &str = "Chưa đọc được phân loại nên chưa xóa được thư mục. Vui lòng thử lại.";

/// Conversations a folder is narrowed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderRule {
    Direct,
    Groups,
    Unread,
}

impl FolderRule {
    pub const ALL: [Self; 3] = [Self::Direct, Self::Groups, Self::Unread];

    pub fn label(self) -> &'static str {
        match self {
            Self::Direct => "Chỉ 1-1",
            Self::Groups => "Chỉ nhóm",
            Self::Unread => "Chỉ chưa đọc",
        }
    }

    pub fn of(self, folder: &ChatFolder) -> bool {
        match self {
            Self::Direct => folder.only_direct,
            Self::Groups => folder.only_groups,
            Self::Unread => folder.only_unread,
        }
    }
}

/// The name of a new folder as stored; `None` while it is empty or taken.
pub fn new_name<'a>(folders: &[ChatFolder], typed: &'a str) -> Option<&'a str> {
    let name = typed.trim();
    (!name.is_empty() && folders.iter().all(|folder| folder.name != name)).then_some(name)
}

/// Add a folder. Returns whether its name could be used.
pub fn add(settings: &mut AppSettings, typed: &str) -> bool {
    let Some(name) = new_name(&settings.chat_folders, typed) else { return false };
    settings.chat_folders.push(ChatFolder { name: name.to_owned(), ..ChatFolder::default() });
    true
}

/// Turn a rule of a folder on or off. Returns whether that changed anything.
pub fn set_rule(settings: &mut AppSettings, name: &str, rule: FolderRule, on: bool) -> bool {
    let Some(folder) = settings.chat_folders.iter_mut().find(|folder| folder.name == name) else { return false };
    let kept = match rule {
        FolderRule::Direct => &mut folder.only_direct,
        FolderRule::Groups => &mut folder.only_groups,
        FolderRule::Unread => &mut folder.only_unread,
    };
    std::mem::replace(kept, on) != on
}

/// What has to be stored before a folder may go: a later one of its name would get its labels.
pub fn unlabel(name: &str) -> LabelChange {
    LabelChange::Unlink { target: LabelTarget::Folder, id: name.to_owned() }
}

/// Take a folder away, and show all conversations when it was open. Returns whether it existed.
pub fn remove(settings: &mut AppSettings, name: &str) -> bool {
    let before = settings.chat_folders.len();
    settings.chat_folders.retain(|folder| folder.name != name);
    if settings.active_chat_folder == name {
        settings.active_chat_folder.clear();
    }
    settings.chat_folders.len() < before
}

/// What a folder takes beside its rules.
pub fn by_hand(folder: &ChatFolder) -> String {
    format!("{} thread gán tay · rule rỗng = hiện tất cả", folder.thread_ids.len())
}
