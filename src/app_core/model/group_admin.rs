//! "Quản lý nhóm" and "Nhóm chung": what the user may do in a group, what is asked first, what is
//! under way, and which groups are shared with somebody.

use std::collections::{HashMap, HashSet};

use super::threads::ThreadDataState;
use crate::chat::SidebarMember;
use crate::group_admin::{GroupAct, GroupAdmin, Rank, Roster, Switch};
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;

pub const TITLE: &str = "Quản lý nhóm";
pub const BLOCKED: &str = "Danh sách chặn";
pub const NOBODY_BLOCKED: &str = "Chưa chặn ai khỏi nhóm này";
pub const NOBODY_WAITS: &str = "Không có ai chờ duyệt";
pub const LINK: &str = "Link tham gia nhóm";
pub const LINK_COPIED: &str = "Đã sao chép link tham gia nhóm";
pub const ONLY_LEADERS: &str = "Chỉ trưởng nhóm và phó nhóm thay đổi được các mục này.";
pub const NOT_READ: &str = "Không đọc được thông tin nhóm";
pub const NOT_SENT: &str = "Không gửi được yêu cầu. Hãy thử lại.";
pub const NOT_TAKEN: &str = "Zalo không nhận thay đổi này với nhóm này.";
pub const TYPE_NAME: &str = "Gõ tên nhóm để xác nhận";
pub const CANCEL: &str = "Huỷ";
pub const NOT_COMMON: &str = "Không đọc được danh sách nhóm chung";
/// Who is in the groups is read again after this many seconds.
const ROSTERS_KEPT_SECS: i64 = 600;
/// Longest name in a question, in characters.
const NAME_LENGTH: usize = 60;

/// Label of a setting and the icon before it.
pub fn switch_row(switch: Switch) -> (&'static str, &'static str) {
    match switch {
        Switch::Approval => (lucide::USER_PLUS, "Duyệt thành viên mới"),
        Switch::LeadersWrite => (lucide::SEND, "Chỉ trưởng, phó nhóm gửi tin"),
        Switch::LeadersRename => (lucide::PENCIL, "Chỉ trưởng, phó nhóm đổi tên, ảnh"),
        Switch::HideMembers => (lucide::EYE_OFF, "Ẩn danh sách thành viên"),
        Switch::NewSeeHistory => (lucide::CLOCK, "Người mới xem được tin gần đây"),
    }
}

/// What the menu of a member offers beyond writing to them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberAct {
    Promote,
    Demote,
    GiveOwner,
    Remove,
    Block,
}

impl MemberAct {
    pub fn label(self) -> &'static str {
        match self {
            Self::Promote => "Đặt làm phó nhóm",
            Self::Demote => "Bỏ phó nhóm",
            Self::GiveOwner => "Chuyển quyền trưởng nhóm",
            Self::Remove => "Xoá khỏi nhóm",
            Self::Block => "Chặn khỏi nhóm",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Promote => lucide::SHIELD,
            Self::Demote => lucide::SHIELD_OFF,
            Self::GiveOwner => lucide::CROWN,
            Self::Remove => lucide::USER_MINUS,
            Self::Block => lucide::BAN,
        }
    }

    pub fn is_danger(self) -> bool {
        matches!(self, Self::Remove | Self::Block)
    }

    pub fn on(self, id: &str) -> GroupAct {
        let id = id.to_owned();
        match self {
            Self::Promote => GroupAct::Promote(id),
            Self::Demote => GroupAct::Demote(id),
            Self::GiveOwner => GroupAct::GiveOwner(id),
            Self::Remove => GroupAct::Remove(id),
            Self::Block => GroupAct::Block(id),
        }
    }
}

pub fn rank_of(member: &SidebarMember) -> Rank {
    match member.role.as_str() {
        "creator" => Rank::Owner,
        "admin" => Rank::Deputy,
        _ => Rank::Member,
    }
}

/// What somebody of rank `own` may do to `member`.
pub fn member_acts(own: Rank, member: &SidebarMember) -> &'static [MemberAct] {
    match (own, rank_of(member)) {
        (Rank::Owner, Rank::Member) => &[MemberAct::Promote, MemberAct::GiveOwner, MemberAct::Remove, MemberAct::Block],
        (Rank::Owner, Rank::Deputy) => &[MemberAct::Demote, MemberAct::GiveOwner, MemberAct::Remove, MemberAct::Block],
        (Rank::Deputy, Rank::Member) => &[MemberAct::Remove, MemberAct::Block],
        _ => &[],
    }
}

/// Asked before a change that is hard to take back.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupQuestion {
    pub group_id: String,
    pub act: GroupAct,
    pub title: &'static str,
    pub about: String,
    pub agree: &'static str,
    pub is_danger: bool,
    /// The name to type before it can be agreed to.
    pub typed: Option<String>,
}

impl GroupQuestion {
    /// The question before `act` in the group called `group` with `count` members, or `None` when it
    /// is done at once. `person` is whom it is about.
    pub fn before(act: &GroupAct, group_id: &str, group: &str, person: &str, count: usize) -> Option<Self> {
        let (group_name, person) = (truncate_chars(group, NAME_LENGTH), truncate_chars(person, NAME_LENGTH));
        let (title, about, agree) = match act {
            GroupAct::GiveOwner(_) => (
                "Chuyển quyền trưởng nhóm?",
                format!("{person} sẽ là trưởng nhóm “{group_name}”. Bạn không tự lấy lại quyền được."),
                "Chuyển quyền",
            ),
            GroupAct::Remove(_) => {
                ("Xoá khỏi nhóm?", format!("{person} sẽ rời nhóm “{group_name}”. Có thể thêm lại sau."), "Xoá")
            }
            GroupAct::Block(_) => (
                "Chặn khỏi nhóm?",
                format!("{person} sẽ rời nhóm “{group_name}” và không vào lại được cho tới khi bạn bỏ chặn."),
                "Chặn",
            ),
            GroupAct::Disband => (
                "Giải tán nhóm?",
                match count {
                    0 => format!("Mọi thành viên sẽ mất nhóm “{group_name}”. Việc này không hoàn tác được."),
                    count => {
                        format!("Cả {count} thành viên sẽ mất nhóm “{group_name}”. Việc này không hoàn tác được.")
                    }
                },
                "Giải tán",
            ),
            _ => return None,
        };
        Some(Self {
            group_id: group_id.to_owned(),
            act: act.clone(),
            title,
            about,
            agree,
            is_danger: !matches!(act, GroupAct::GiveOwner(_)),
            typed: matches!(act, GroupAct::Disband).then(|| group.to_owned()),
        })
    }

    /// Asked before the link that people have stops working.
    pub fn before_new_link(group_id: &str) -> Self {
        Self {
            group_id: group_id.to_owned(),
            act: GroupAct::NewLink,
            title: "Đổi link mới?",
            about: "Link cũ sẽ không dùng được nữa.".to_owned(),
            agree: "Đổi link",
            is_danger: false,
            typed: None,
        }
    }

    /// Whether it can be agreed to with `typed` in the field.
    pub fn is_ready(&self, typed: &str) -> bool {
        let words = |text: &str| crate::text_norm::nfc(text).split_whitespace().collect::<Vec<_>>().join(" ");
        self.typed.as_deref().is_none_or(|name| words(name) == words(typed))
    }
}

/// What is told once Zalo made the change, or `None` when the page shows it.
pub fn done(act: &GroupAct) -> Option<&'static str> {
    Some(match act {
        GroupAct::Promote(_) => "Đã đặt làm phó nhóm",
        GroupAct::Demote(_) => "Đã bỏ phó nhóm",
        GroupAct::GiveOwner(_) => "Đã chuyển quyền trưởng nhóm",
        GroupAct::Remove(_) => "Đã xoá khỏi nhóm",
        GroupAct::Block(_) => "Đã chặn khỏi nhóm",
        GroupAct::Unblock(_) => "Đã bỏ chặn",
        GroupAct::Review { approve: true, .. } => "Đã duyệt vào nhóm",
        GroupAct::Review { approve: false, .. } => "Đã từ chối",
        GroupAct::NewLink => "Đã tạo link mới",
        GroupAct::EndLink => "Đã tắt link tham gia nhóm",
        GroupAct::Picture(_) => "Đã đổi ảnh nhóm",
        GroupAct::Disband => "Đã giải tán nhóm",
        GroupAct::Set { .. } => return None,
    })
}

/// Start of the words told when Zalo refused.
pub fn failed(act: &GroupAct) -> &'static str {
    match act {
        GroupAct::Promote(_) => "Không đặt được phó nhóm",
        GroupAct::Demote(_) => "Không bỏ được phó nhóm",
        GroupAct::GiveOwner(_) => "Không chuyển được quyền trưởng nhóm",
        GroupAct::Remove(_) => "Không xoá được khỏi nhóm",
        GroupAct::Block(_) => "Không chặn được",
        GroupAct::Unblock(_) => "Không bỏ chặn được",
        GroupAct::Review { .. } => "Không gửi được trả lời yêu cầu vào nhóm",
        GroupAct::NewLink => "Không tạo được link mới",
        GroupAct::EndLink => "Không tắt được link",
        GroupAct::Picture(_) => "Không đổi được ảnh nhóm",
        GroupAct::Disband => "Không giải tán được nhóm",
        GroupAct::Set { .. } => "Không đổi được cài đặt nhóm",
    }
}

/// Whether the change moves people in or out, or gives them another role.
pub fn changes_members(act: &GroupAct) -> bool {
    matches!(
        act,
        GroupAct::Promote(_)
            | GroupAct::Demote(_)
            | GroupAct::GiveOwner(_)
            | GroupAct::Remove(_)
            | GroupAct::Block(_)
            | GroupAct::Review { approve: true, .. }
    )
}

/// Whether two changes cannot be under way at once: they are the same, or both about the settings,
/// the link, the picture or one person.
fn excludes(one: &GroupAct, other: &GroupAct) -> bool {
    use GroupAct::{EndLink, NewLink, Set};
    match (one, other) {
        (Set { .. }, Set { .. }) | (NewLink | EndLink, NewLink | EndLink) => true,
        _ => match (one.person(), other.person()) {
            (Some(one), Some(other)) => one == other,
            (None, None) => std::mem::discriminant(one) == std::mem::discriminant(other),
            _ => false,
        },
    }
}

/// The groups that were read, and the changes on their way.
#[derive(Debug, Default)]
pub struct GroupDesk {
    known: HashMap<String, GroupAdmin>,
    reading: HashSet<String>,
    /// Groups whose last read failed.
    unread: HashSet<String>,
    busy: Vec<(String, GroupAct)>,
    /// A setting that Zalo said it took, until the group is read again.
    expected: HashMap<String, (Switch, bool)>,
}

impl GroupDesk {
    pub fn get(&self, id: &str) -> Option<&GroupAdmin> {
        self.known.get(id)
    }

    pub fn is_reading(&self, id: &str) -> bool {
        self.reading.contains(id)
    }

    pub fn could_not_read(&self, id: &str) -> bool {
        self.unread.contains(id)
    }

    /// Whether to ask for the group `id` now; it is not asked for twice at once.
    pub fn start_reading(&mut self, id: &str) -> bool {
        self.unread.remove(id);
        self.reading.insert(id.to_owned())
    }

    /// The group was read, or not. Returns what to tell the user.
    pub fn read(&mut self, id: &str, result: Result<GroupAdmin, String>) -> Option<String> {
        self.reading.remove(id);
        let expected = self.expected.remove(id);
        match result {
            Err(why) => {
                self.unread.insert(id.to_owned());
                Some(format!("{NOT_READ}: {why}"))
            }
            Ok(group) => {
                let is_other =
                    |(switch, on)| group.settings.as_ref().is_some_and(|settings| settings.is_on(switch) != on);
                let told = expected.is_some_and(is_other).then(|| NOT_TAKEN.to_owned());
                self.known.insert(id.to_owned(), group);
                told
            }
        }
    }

    /// Whether `act` can be asked of the group now.
    pub fn can_ask(&self, id: &str, act: &GroupAct) -> bool {
        !self.busy.iter().any(|(of, busy)| of == id && excludes(busy, act))
    }

    pub fn asked(&mut self, id: &str, act: GroupAct) {
        self.busy.push((id.to_owned(), act));
    }

    /// Zalo answered `act`.
    pub fn answered(&mut self, id: &str, act: &GroupAct, is_done: bool) {
        self.busy.retain(|(of, busy)| of != id || busy != act);
        if !is_done {
            return;
        }
        if let GroupAct::Set { switch, on, .. } = act {
            self.expected.insert(id.to_owned(), (*switch, *on));
        }
        let Some(group) = self.known.get_mut(id) else { return };
        let gone = act.person().unwrap_or_default();
        match act {
            GroupAct::Review { .. } => group.waiting.iter_mut().for_each(|all| all.retain(|person| person.id != gone)),
            GroupAct::Unblock(_) => group.blocked.iter_mut().for_each(|all| all.retain(|person| person.id != gone)),
            GroupAct::EndLink => group.link = Some(String::new()),
            GroupAct::Set { switch, on, now } => group.settings = Some(now.with(*switch, *on)),
            _ => {}
        }
    }

    /// Whether `switch` shows as on: as the user just set it, else as Zalo has it.
    pub fn shows_on(&self, id: &str, switch: Switch) -> bool {
        let wanted = self.busy.iter().find_map(|(of, act)| match act {
            GroupAct::Set { switch: which, on, .. } if of == id && *which == switch => Some(*on),
            _ => None,
        });
        let known = || self.get(id).and_then(|group| group.settings.as_ref()).is_some_and(|all| all.is_on(switch));
        wanted.unwrap_or_else(known)
    }

    pub fn forget(&mut self, id: &str) {
        self.known.remove(id);
        self.reading.remove(id);
        self.unread.remove(id);
        self.expected.remove(id);
        self.busy.retain(|(of, _)| of != id);
    }
}

/// Who is in the groups of the list.
#[derive(Debug, Default)]
pub struct Rosters {
    all: Vec<Roster>,
    read_at: Option<i64>,
    reading: bool,
    pub failed: bool,
}

impl Rosters {
    /// The groups to ask for, if it is time.
    pub fn wanted(&mut self, data: &ThreadDataState, now: i64) -> Option<Vec<String>> {
        let is_fresh = self.read_at.is_some_and(|at| (0..ROSTERS_KEPT_SECS).contains(&(now - at)));
        if self.reading || is_fresh {
            return None;
        }
        let ids: Vec<String> =
            data.threads.iter().filter(|thread| thread.is_group).map(|thread| thread.id.clone()).collect();
        self.read_at = Some(now);
        self.reading = !ids.is_empty();
        self.reading.then_some(ids)
    }

    pub fn came(&mut self, result: Result<Vec<Roster>, String>) {
        self.reading = false;
        self.failed = result.is_err();
        if let Ok(all) = result {
            self.all = all;
        }
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// Somebody came to a group or left one.
    pub fn outdated(&mut self) {
        self.read_at = None;
    }

    /// Groups that `user_id` is in, except those that `hides` names.
    pub fn shared_with(&self, user_id: &str, hides: impl Fn(&str) -> bool) -> Vec<&Roster> {
        self.all.iter().filter(|group| group.has(user_id) && !hides(&group.id)).collect()
    }
}
