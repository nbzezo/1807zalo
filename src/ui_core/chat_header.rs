//! Header of an open conversation: what it says and how its buttons share the room.

use super::lucide;
use super::palette::{PaletteColor, ThemePalette};
use crate::chat::{is_system_or_oa_thread, FriendshipStatus, Thread};

/// Who is on the other side of a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    Cloud,
    /// Zalo itself or an official account.
    System,
    /// The conversation of the user with themselves.
    Own,
    Group,
    Person(FriendshipStatus),
}

impl Peer {
    /// `friendship` is what the server said about the person, if it did.
    pub fn of(thread: &Thread, own_uin: &str, friendship: Option<FriendshipStatus>) -> Self {
        if thread.name.contains("Cloud của tôi") {
            Self::Cloud
        } else if thread.is_group {
            Self::Group
        } else if thread.presentation.is_oa == Some(true) || is_system_or_oa_thread(&thread.id, &thread.name) {
            Self::System
        } else if !own_uin.is_empty() && thread.id == own_uin {
            Self::Own
        } else {
            Self::Person(friendship.unwrap_or(FriendshipStatus::Unknown))
        }
    }

    /// The tag after the title.
    pub fn tag(self) -> (String, HeaderTone) {
        use HeaderTone::{Accent, Muted, Online, Secondary, Stranger, Warning};
        let (text, tone) = match self {
            Self::Cloud => ("Đám mây", Accent),
            Self::System => ("Hệ thống", Accent),
            Self::Own => ("Của bạn", Accent),
            Self::Group => ("Nhóm", Secondary),
            Self::Person(FriendshipStatus::Friend) => return (format!("{} Bạn bè", lucide::CHECK), Online),
            Self::Person(FriendshipStatus::IncomingPending) => ("Chờ đồng ý kết bạn", Accent),
            Self::Person(FriendshipStatus::OutgoingPending) => ("Đã gửi lời mời", Warning),
            Self::Person(FriendshipStatus::Stranger) => ("Người lạ", Stranger),
            Self::Person(FriendshipStatus::Unknown) => ("Đang kiểm tra…", Muted),
        };
        (text.to_owned(), tone)
    }

    /// The line under the title. `online` is whether the person is online and in which words,
    /// `tagged` whether the tag stands beside the title.
    pub fn status(self, members: Members, online: Option<&(bool, String)>, tagged: bool) -> (String, HeaderTone) {
        use HeaderTone::{Accent, Online, Secondary, Stranger, Warning};
        let online = online.filter(|(_, label)| !label.is_empty());
        let tone = |online: bool| if online { Online } else { Secondary };
        let (text, tone) = match (self, online) {
            (Self::Group, _) => {
                let text = match members {
                    Members::Known(count) => format!("{} {count} thành viên", lucide::USERS),
                    Members::Loading => format!("{} Đang tải thành viên…", lucide::USERS),
                    Members::Unknown => "Nhóm trò chuyện".to_owned(),
                };
                return (text, Accent);
            }
            (Self::Cloud, _) => ("Lưu trữ đám mây cá nhân", Secondary),
            (Self::System, _) => ("Tài khoản hệ thống · Official Account", Secondary),
            (Self::Own, _) => ("Tin nhắn cá nhân", Secondary),
            (Self::Person(FriendshipStatus::Friend), Some((online, label))) if !tagged => {
                return (format!("Đã kết bạn · {label}"), tone(*online));
            }
            (Self::Person(FriendshipStatus::Friend | FriendshipStatus::Unknown), Some((online, label))) => {
                (label.as_str(), tone(*online))
            }
            (Self::Person(FriendshipStatus::Friend), None) => ("Đã kết bạn", Secondary),
            (Self::Person(FriendshipStatus::Unknown), None) => ("Trò chuyện cá nhân", Secondary),
            (Self::Person(FriendshipStatus::IncomingPending), _) => ("Đã gửi lời mời kết bạn cho bạn", Accent),
            (Self::Person(FriendshipStatus::OutgoingPending), _) => ("Đã gửi lời mời kết bạn · Chờ đồng ý", Warning),
            (Self::Person(FriendshipStatus::Stranger), _) => ("Người lạ · Chưa kết bạn trên Zalo", Stranger),
        };
        (text.to_owned(), tone)
    }
}

/// How many people a group has, as far as it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Members {
    Known(usize),
    Loading,
    Unknown,
}

impl Members {
    pub fn new(count: usize, loading: bool) -> Self {
        match count {
            0 if loading => Self::Loading,
            0 => Self::Unknown,
            count => Self::Known(count),
        }
    }
}

/// Color of a text in the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderTone {
    Accent,
    Secondary,
    Online,
    Warning,
    Stranger,
    Muted,
}

impl HeaderTone {
    pub fn ink<C: PaletteColor>(self, pal: &ThemePalette<C>) -> C {
        match self {
            Self::Accent => pal.primary_hover,
            Self::Secondary => pal.text_secondary,
            Self::Online => pal.accent_online,
            Self::Warning => pal.warning,
            Self::Stranger => pal.stranger_fg(),
            Self::Muted => pal.text_muted,
        }
    }

    /// Color a tag is tinted with. `None` draws it as a raised chip.
    pub fn tint<C: PaletteColor>(self, pal: &ThemePalette<C>) -> Option<C> {
        match self {
            Self::Accent => Some(pal.primary),
            Self::Secondary | Self::Muted => None,
            Self::Online | Self::Warning | Self::Stranger => Some(self.ink(pal)),
        }
    }
}

/// A button of the chat header's action cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderAction {
    /// "Tìm trong hội thoại".
    Search,
    /// "Tin nhắn tự xoá".
    Vanish,
    /// "Gọi video" (or "Video Call" in groups).
    Video,
    /// "Gọi thoại": never moved into the menu.
    Audio,
    /// Info Drawer toggle: never moved into the menu.
    Drawer,
}

/// Order in which header buttons move into the "…" menu when the title needs room.
pub const HEADER_OVERFLOW_ORDER: [HeaderAction; 3] = [HeaderAction::Search, HeaderAction::Vanish, HeaderAction::Video];

/// Narrowest width the conversation title keeps before header buttons go into the menu.
pub const HEADER_TITLE_MIN_W: f32 = 140.0;

/// Header buttons that stay on the bar and the ones moved into the "…" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderActionsFit {
    /// Buttons drawn on the bar, in the order given.
    pub visible: Vec<HeaderAction>,
    /// Buttons listed in the "…" menu, in the order given.
    pub overflowed: Vec<HeaderAction>,
    /// Width of the whole cluster, including `extra_w` and the "…" button.
    pub actions_w: f32,
}

/// Fit the header buttons beside the conversation title.
///
/// `actions` lists the buttons with their widths. `extra_w` covers fixed parts such as the
/// separator and padding. Buttons move into the menu in [`HEADER_OVERFLOW_ORDER`] until the
/// title keeps `title_min_w`; the call and drawer buttons always stay.
pub fn header_actions_fit(
    avail_w: f32,
    title_min_w: f32,
    actions: &[(HeaderAction, f32)],
    gap: f32,
    extra_w: f32,
    overflow_w: f32,
) -> HeaderActionsFit {
    let avail_w = if avail_w.is_finite() { avail_w } else { 0.0 };
    let measure = |dropped: &[HeaderAction]| {
        let kept: Vec<f32> = actions.iter().filter(|(a, _)| !dropped.contains(a)).map(|(_, w)| *w).collect();
        let has_menu = actions.iter().any(|(a, _)| dropped.contains(a));
        let items = kept.len() + usize::from(has_menu);
        kept.iter().sum::<f32>()
            + if has_menu { overflow_w } else { 0.0 }
            + items.saturating_sub(1) as f32 * gap
            + extra_w
    };
    let mut dropped: Vec<HeaderAction> = Vec::new();
    for next in HEADER_OVERFLOW_ORDER {
        if avail_w - measure(&dropped) >= title_min_w {
            break;
        }
        if actions.iter().any(|(a, _)| *a == next) {
            dropped.push(next);
        }
    }
    HeaderActionsFit {
        visible: actions.iter().map(|(a, _)| *a).filter(|a| !dropped.contains(a)).collect(),
        overflowed: actions.iter().map(|(a, _)| *a).filter(|a| dropped.contains(a)).collect(),
        actions_w: measure(&dropped),
    }
}

/// How the first line of the chat header is shared between the title and its status tag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderTitleFit {
    /// Widest the title may be drawn; it is cut with "…" past this.
    pub title_max_w: f32,
    /// Whether the tag ("Nhóm", "Bạn bè"…) is drawn after the title.
    pub show_tag: bool,
}

/// Share `row_w` between a title `title_w` wide and a tag `tag_w` wide, `gap` apart. The tag
/// takes only its measured width, and is left out when the title would keep less than
/// [`HEADER_TITLE_MIN_W`] (or less than its own width, when shorter).
pub fn header_title_fit(row_w: f32, title_w: f32, tag_w: f32, gap: f32) -> HeaderTitleFit {
    let row_w = if row_w.is_finite() { row_w.max(0.0) } else { 0.0 };
    let beside_tag = row_w - tag_w - gap;
    if beside_tag >= title_w.min(HEADER_TITLE_MIN_W) {
        HeaderTitleFit { title_max_w: beside_tag, show_tag: true }
    } else {
        HeaderTitleFit { title_max_w: row_w, show_tag: false }
    }
}
