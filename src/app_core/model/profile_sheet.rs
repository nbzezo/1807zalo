//! The sheet of a person met in a conversation: who a name stands for, what can be done from there,
//! and the conversation with that person alone.

use serde_json::Value;

use super::threads::ThreadDataState;
use crate::chat::{sidebar_sender_id, ChatMessage, FriendshipStatus, SidebarMember, Thread, VanishSetting};
use crate::feed::SocialUserProfile;
use crate::message_navigation::message_matches_reference;
use crate::ui_core::media::written_text;

/// Card of a person: its width in a wide window, and how much a narrow one keeps free beside it.
pub const CARD_WIDTH: f32 = 312.0;
const LEAST_WIDTH: f32 = 240.0;
const BESIDE: f32 = 32.0;

/// Width of the card in a window this wide.
pub fn card_width(window: f32) -> f32 {
    CARD_WIDTH.min((window - BESIDE).max(LEAST_WIDTH))
}

/// Told on a sheet that offers nothing, because the account behind the name is not known.
pub const UNKNOWN: &str = "Chưa xác định được tài khoản của người này nên chưa thể nhắn tin hay gọi. Hãy thử bấm vào một tin mới hơn của họ.";
/// Ends the sheet without doing anything.
pub const CANCEL: &str = "Hủy";
/// Told while the call that the sheet asked for is being set up.
pub const CALLING: &str = "Đang kết nối cuộc gọi thoại…";
pub const CALLING_VIDEO: &str = "Đang kết nối cuộc gọi video…";

/// The mark on the picture of who leads a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaderBadge {
    Creator,
    Deputy,
}

impl LeaderBadge {
    fn of(role: &str) -> Option<Self> {
        match role {
            "creator" | "Trưởng nhóm" => Some(Self::Creator),
            "admin" | "Phó nhóm" => Some(Self::Deputy),
            _ => None,
        }
    }
}

/// What the sheet offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetAction {
    /// Show the posts and the profile.
    Profile,
    /// Write to the person alone.
    Chat,
    Call,
    VideoCall,
    /// Put the name into the message box of the group.
    Tag,
    /// Ask a stranger to be friends.
    Befriend,
    /// Say yes to who asked.
    Accept,
}

impl SheetAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Profile => "Xem trang cá nhân",
            Self::Chat => "Nhắn tin",
            Self::Call => "Gọi thoại",
            Self::VideoCall => "Gọi video",
            Self::Tag => "Nhắc tên",
            Self::Befriend => "Kết bạn",
            Self::Accept => "Đồng ý kết bạn",
        }
    }

    /// Whether it stands as a round button under the picture instead of a row of its own.
    pub fn is_quick(self) -> bool {
        matches!(self, Self::Chat | Self::Call | Self::VideoCall | Self::Tag)
    }
}

/// A person met in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSheet {
    /// Empty when nobody is known by the name.
    pub uid: String,
    pub name: String,
    /// The name the user knows the person by. A tag in the group needs the other one.
    pub saved_name: Option<String>,
    pub avatar: Option<String>,
    pub role_label: &'static str,
    pub badge: Option<LeaderBadge>,
    /// Conversation the name stands in, and whether it is a group.
    pub thread_id: String,
    pub in_group: bool,
}

/// Where a name was met.
pub struct Met<'a> {
    pub thread_id: &'a str,
    pub is_group: bool,
    pub message: &'a ChatMessage,
    /// The name as shown, with or without its `@`.
    pub name: &'a str,
    /// The account behind it, when the place itself tells.
    pub uid: Option<String>,
}

/// Everyone the signed-in account knows.
pub struct People<'a> {
    pub data: &'a ThreadDataState,
    pub friends: &'a [SocialUserProfile],
    pub uin: &'a str,
    pub name: &'a str,
    pub avatar: Option<&'a str>,
}

/// A name without spaces around it and without `@`.
fn bare(name: &str) -> &str {
    name.trim().trim_start_matches('@').trim()
}

fn present(url: Option<&str>) -> Option<String> {
    url.filter(|url| !url.is_empty()).map(str::to_owned)
}

fn number(value: Option<&Value>) -> Option<usize> {
    let value = value?;
    let number = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
    usize::try_from(number).ok()
}

/// The accounts of the tags in `message` that show `name`.
fn tagged(message: &ChatMessage, name: &str) -> Vec<String> {
    let mut accounts = tags(message, name).unwrap_or_default();
    accounts.sort_unstable();
    accounts.dedup();
    accounts
}

fn tags(message: &ChatMessage, name: &str) -> Option<Vec<String>> {
    let stored = || message.history_source.as_ref()?.pointer("/meta/mentionsList");
    let list: Vec<Value> = match message.wire_ref.fields.get("mentions").or_else(stored)? {
        Value::Array(list) => list.clone(),
        Value::String(list) => serde_json::from_str(list).ok()?,
        _ => return None,
    };
    let text: Vec<u16> = written_text(message).encode_utf16().collect();
    let account = |tag: &Value| {
        let uid = tag.get("uid").or_else(|| tag.get("userId"))?;
        let uid = uid.as_str().map(str::to_owned).or_else(|| uid.as_u64().map(|uid| uid.to_string()))?;
        let from = number(tag.get("pos"))?;
        let label = text.get(from..from.checked_add(number(tag.get("len"))?)?)?;
        let label = String::from_utf16(label).ok()?;
        (!uid.is_empty() && bare(&label).eq_ignore_ascii_case(name)).then_some(uid)
    };
    Some(list.iter().filter_map(account).collect())
}

/// The only account that wrote in `thread` under a name that is the `same`. Old messages may lack
/// the account of their sender while others by the same person have it.
fn namesake(thread: &Thread, same: &impl Fn(&str) -> bool) -> Option<String> {
    let theirs = thread.messages.iter().filter(|message| !message.is_outgoing && same(&message.sender));
    let mut accounts = theirs.filter_map(sidebar_sender_id);
    let first = accounts.next()?;
    accounts.all(|account| account == first).then_some(first)
}

impl People<'_> {
    /// Who wrote `message`.
    fn writer(&self, message: &ChatMessage) -> Option<String> {
        if message.is_outgoing {
            return Some(self.uin.to_owned());
        }
        sidebar_sender_id(message)
    }

    /// Find out whom a name met in a conversation stands for. When the message tags several people of
    /// that name and nothing tells which one is meant, the sheet has no account, so it offers nothing.
    pub fn find(&self, met: Met<'_>) -> ProfileSheet {
        let Met { thread_id, is_group, message, name: shown, uid } = met;
        let shown = bare(shown);
        let same = |name: &str| name.trim().eq_ignore_ascii_case(shown);
        let resolved = || {
            let mut tags = message.resolved_mention_uids.iter();
            tags.find(|(name, uid)| bare(name).eq_ignore_ascii_case(shown) && !uid.is_empty())
                .map(|(_, uid)| uid.clone())
        };
        let mut accounts =
            if uid.as_ref().is_some_and(|uid| !uid.is_empty()) { Vec::new() } else { tagged(message, shown) };
        if accounts.len() > 1 {
            return ProfileSheet {
                uid: String::new(),
                name: shown.to_owned(),
                saved_name: None,
                avatar: None,
                role_label: "Có nhiều người trùng tên",
                badge: None,
                thread_id: thread_id.to_owned(),
                in_group: is_group,
            };
        }
        let known = uid.filter(|uid| !uid.is_empty()).or_else(|| accounts.pop()).or_else(resolved);
        let mut uid = known.unwrap_or_default();
        let (mut name, mut avatar, mut role) = (shown.to_owned(), None, String::new());

        let is_him = |uid: &str, id: &str, named: &dyn Fn() -> bool| if uid.is_empty() { named() } else { id == uid };
        let listed = self.data.group_members_map.get(thread_id);
        if let Some(member) = listed.and_then(|all| all.iter().find(|m| is_him(&uid, &m.id, &|| same(&m.name)))) {
            uid.clone_from(&member.id);
            if !member.name.trim().is_empty() {
                member.name.trim().clone_into(&mut name);
            }
            avatar = present(member.avatar.as_deref());
            role.clone_from(&member.role);
        }

        if let Some(thread) = self.data.threads.iter().find(|thread| thread.id == thread_id) {
            let mut members = thread.presentation.members.iter();
            if let Some(member) = members.find(|m| is_him(&uid, &m.id, &|| same(&m.name))) {
                uid.clone_from(&member.id);
                avatar = avatar.or_else(|| present(member.avatar.as_deref()));
                if role.is_empty() {
                    role.clone_from(&member.role);
                }
            }
            if uid.is_empty() && same(&message.sender) {
                uid = self.writer(message).unwrap_or_default();
            }
            if uid.is_empty() && message.reply_to_sender.as_deref().is_some_and(same) {
                let quoted = message.reply_to_id.as_deref();
                let quoted = quoted.and_then(|id| thread.messages.iter().find(|m| message_matches_reference(m, id)));
                uid = quoted.and_then(|quoted| self.writer(quoted)).unwrap_or_default();
            }
            if uid.is_empty() {
                uid = namesake(thread, &same).unwrap_or_default();
            }
        }

        let mut alone = self.data.threads.iter().filter(|thread| !thread.is_group);
        if let Some(thread) = alone.find(|thread| is_him(&uid, &thread.id, &|| same(&thread.name))) {
            uid.clone_from(&thread.id);
            avatar = avatar.or_else(|| present(thread.avatar.as_deref()));
        }
        let known_as = |friend: &SocialUserProfile| same(&friend.display_name) || same(&friend.zalo_name);
        if let Some(friend) = self.friends.iter().find(|friend| is_him(&uid, &friend.uid, &|| known_as(friend))) {
            uid.clone_from(&friend.uid);
            avatar = avatar.or_else(|| present(Some(&friend.avatar_url)));
        }
        if uid.is_empty() && !self.name.is_empty() && same(self.name) {
            self.uin.clone_into(&mut uid);
        }
        let is_me = !uid.is_empty() && uid == self.uin;
        if is_me {
            avatar = avatar.or_else(|| present(self.avatar));
        }

        let badge = LeaderBadge::of(&role);
        let is_friend = self.data.friend_status_map.get(&uid) == Some(&FriendshipStatus::Friend);
        let role_label = match badge {
            Some(LeaderBadge::Creator) => "Trưởng nhóm",
            Some(LeaderBadge::Deputy) => "Phó nhóm",
            None if role == "member" => "Thành viên nhóm",
            None if is_me => "Tài khoản của bạn",
            None if is_friend => "Bạn bè",
            None if is_group => "Thành viên nhóm",
            None => "Người dùng Zalo",
        };
        ProfileSheet {
            uid,
            name,
            saved_name: None,
            avatar,
            role_label,
            badge,
            thread_id: thread_id.to_owned(),
            in_group: is_group,
        }
    }
}

impl ProfileSheet {
    /// The name on the sheet.
    pub fn shown_name(&self) -> &str {
        self.saved_name.as_deref().unwrap_or(&self.name)
    }

    /// Whether the conversation it was opened from is still the open one.
    pub fn belongs_to(&self, open: Option<&str>) -> bool {
        open == Some(self.thread_id.as_str())
    }

    /// What the account `uin` can do from here, in the order shown.
    pub fn actions(&self, uin: &str, has_feed: bool, friendship: Option<FriendshipStatus>) -> Vec<SheetAction> {
        if self.uid.is_empty() {
            return Vec::new();
        }
        let is_other = self.uid != uin;
        let offered = [
            (SheetAction::Chat, is_other),
            (SheetAction::Call, is_other),
            (SheetAction::VideoCall, is_other),
            (SheetAction::Tag, self.in_group && !self.name.is_empty()),
            (SheetAction::Befriend, is_other && friendship == Some(FriendshipStatus::Stranger)),
            (SheetAction::Accept, is_other && friendship == Some(FriendshipStatus::IncomingPending)),
            (SheetAction::Profile, has_feed),
        ];
        offered.into_iter().filter_map(|(action, can)| can.then_some(action)).collect()
    }

    /// What stands under the name: the place in the group, and whether the two are friends.
    pub fn about(&self, uin: &str, friendship: Option<FriendshipStatus>) -> String {
        let friends = match friendship.filter(|_| !self.uid.is_empty() && self.uid != uin) {
            Some(FriendshipStatus::Friend) => "Bạn bè",
            Some(FriendshipStatus::Stranger) => "Chưa kết bạn",
            Some(FriendshipStatus::OutgoingPending) => "Đã gửi lời mời kết bạn",
            Some(FriendshipStatus::IncomingPending) => "Đang chờ bạn đồng ý kết bạn",
            Some(FriendshipStatus::Unknown) | None => return self.role_label.to_owned(),
        };
        if self.role_label == friends {
            friends.to_owned()
        } else {
            format!("{} · {friends}", self.role_label)
        }
    }

    /// The person, to open the conversation with them.
    pub fn person(&self) -> SidebarMember {
        SidebarMember {
            id: self.uid.clone(),
            name: self.name.clone(),
            avatar: self.avatar.clone(),
            role: String::new(),
        }
    }
}

/// Empty conversation with `person`. `vanish`: see [`super::phone_lookup::vanish_with`].
pub fn new_chat(person: &SidebarMember, vanish: Option<VanishSetting>) -> Thread {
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
