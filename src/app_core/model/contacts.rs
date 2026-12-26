//! What the contacts page lists.

use std::collections::HashSet;

use super::inbox::is_hidden;
use crate::app_core::settings::AppSettings;
use crate::chat::{is_cloud_thread, is_system_or_oa_thread, Thread};
use crate::ui_core::lucide;
use crate::vn_search::{fold_vn_search, NameQuery};

/// A part of the contacts page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactsTab {
    Friends,
    Groups,
    FriendRequests,
    GroupInvites,
}

impl ContactsTab {
    pub const ALL: [Self; 4] = [Self::Friends, Self::Groups, Self::FriendRequests, Self::GroupInvites];

    pub fn title(self) -> &'static str {
        match self {
            Self::Friends => "Danh sách bạn bè",
            Self::Groups => "Danh sách nhóm và cộng đồng",
            Self::FriendRequests => "Lời mời kết bạn",
            Self::GroupInvites => "Lời mời vào nhóm và cộng đồng",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Friends => lucide::USER,
            Self::Groups | Self::GroupInvites => lucide::USERS,
            Self::FriendRequests => lucide::USER_PLUS,
        }
    }

    /// Heading above the `count` rows of the tab, or `None` when it lists nothing.
    pub fn heading(self, count: usize) -> Option<String> {
        match self {
            Self::Friends => Some(format!("Bạn bè ({count})")),
            Self::Groups => Some(format!("Nhóm và cộng đồng ({count})")),
            Self::FriendRequests | Self::GroupInvites => None,
        }
    }

    pub fn filter_hint(self) -> &'static str {
        if self == Self::Groups {
            "Tìm nhóm..."
        } else {
            "Tìm bạn..."
        }
    }
}

/// The account's conversations and what decides which of them are contacts.
pub struct Contacts<'a> {
    pub threads: &'a [Thread],
    pub settings: &'a AppSettings,
    /// Hidden conversations opened with the PIN in this session.
    pub unlocked: &'a HashSet<String>,
    pub friend_ids: &'a HashSet<String>,
    pub send2me_id: &'a str,
    pub own_uin: &'a str,
}

impl Contacts<'_> {
    /// Whether `thread` is with a friend. Until the friends are known, one with a saved name is.
    fn is_friend(&self, thread: &Thread) -> bool {
        let shown = &thread.presentation;
        let is_known = shown.is_friend == Some(true)
            || self.friend_ids.contains(&thread.id)
            || (self.friend_ids.is_empty() && shown.is_friend.is_none() && shown.contact_name);
        is_known
            && !thread.is_group
            && thread.id != self.own_uin
            && !is_cloud_thread(thread, self.send2me_id)
            && shown.is_oa != Some(true)
            && !is_system_or_oa_thread(&thread.id, &thread.name)
    }

    fn is_in(&self, thread: &Thread, tab: ContactsTab) -> bool {
        let is_shown = match tab {
            ContactsTab::Friends => self.is_friend(thread),
            ContactsTab::Groups => thread.is_group,
            ContactsTab::FriendRequests | ContactsTab::GroupInvites => false,
        };
        is_shown
            && (!is_hidden(self.settings, &thread.id, thread.presentation.hidden) || self.unlocked.contains(&thread.id))
    }

    /// Name of the way to the page, with how many contacts it lists.
    pub fn page_name(&self) -> String {
        let count = |tab| self.threads.iter().filter(|t| self.is_in(t, tab)).count();
        format!("Danh bạ ({} bạn bè · {} nhóm)", count(ContactsTab::Friends), count(ContactsTab::Groups))
    }

    /// Places of the conversations of `tab` that match `query`, by name.
    pub fn rows(&self, tab: ContactsTab, query: &str) -> Vec<usize> {
        let query = NameQuery::new(query);
        let threads = self.threads.iter().enumerate();
        let mut rows: Vec<usize> =
            threads.filter(|(_, t)| self.is_in(t, tab) && query.matches(&t.name)).map(|(index, _)| index).collect();
        rows.sort_by_cached_key(|index| {
            let name = self.threads[*index].name.trim();
            (initial(name) == '#', fold_vn_search(name), name.to_lowercase())
        });
        rows
    }
}

/// Letter a contact is listed under: names with and without accents share one.
pub fn initial(name: &str) -> char {
    let first = fold_vn_search(name.trim()).chars().next().filter(|c| c.is_alphabetic());
    first.and_then(|c| c.to_uppercase().next()).unwrap_or('#')
}
