//! What the contacts page lists.

use std::collections::{HashMap, HashSet};

use super::inbox::is_hidden;
use crate::app_core::settings::AppSettings;
use crate::chat::{is_cloud_thread, is_system_or_oa_thread, Thread};
use crate::labels::Label;
use crate::text_norm::truncate_chars;
use crate::ui_core::lucide;
use crate::vn_search::{fold_vn_search, NameQuery};

/// A part of the contacts page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactsTab {
    Friends,
    Groups,
}

impl ContactsTab {
    pub const ALL: [Self; 2] = [Self::Friends, Self::Groups];

    pub fn title(self) -> &'static str {
        match self {
            Self::Friends => "Danh sách bạn bè",
            Self::Groups => "Danh sách nhóm và cộng đồng",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Friends => lucide::USER,
            Self::Groups => lucide::USERS,
        }
    }

    /// Heading above the `count` rows of the tab.
    pub fn heading(self, count: usize) -> String {
        match self {
            Self::Friends => format!("Bạn bè ({count})"),
            Self::Groups => format!("Nhóm và cộng đồng ({count})"),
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ContactsOrder {
    #[default]
    NameUp,
    NameDown,
}

impl ContactsOrder {
    pub const ALL: [Self; 2] = [Self::NameUp, Self::NameDown];

    pub fn title(self) -> &'static str {
        match self {
            Self::NameUp => "Tên (A-Z)",
            Self::NameDown => "Tên (Z-A)",
        }
    }
}

/// Shown for the choice of every contact.
pub const EVERYONE: &str = "Tất cả";

/// Widths of the menus that pick the order and the label.
pub const ORDER_MENU: f32 = 126.0;
pub const LABEL_MENU: f32 = 168.0;

/// Row of a menu for one of several values.
pub fn choice(text: &str, is_picked: bool) -> String {
    if is_picked {
        format!("{text}  ✓")
    } else {
        text.to_owned()
    }
}

/// What the button "•••" of a contact is called.
pub fn more_hint(name: &str) -> String {
    format!("Tuỳ chọn với {name}")
}

/// Longest label name in the button that filters by label.
const LABEL_CHARS: usize = 12;

/// In which order the contacts are listed, and those of which label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContactsView {
    pub order: ContactsOrder,
    pub label: Option<i64>,
}

impl ContactsView {
    /// The picked label, unless it was deleted.
    pub fn label_of(self, catalog: &[Label]) -> Option<&Label> {
        catalog.iter().find(|label| Some(label.id) == self.label)
    }

    /// Which contacts are shown, for the button that changes it.
    pub fn shown(self, catalog: &[Label]) -> String {
        self.label_of(catalog).map_or(EVERYONE.into(), |label| truncate_chars(&label.name, LABEL_CHARS).into_owned())
    }
}

/// The account's conversations and what decides which of them are contacts.
pub struct Contacts<'a> {
    pub threads: &'a [Thread],
    pub settings: &'a AppSettings,
    /// Hidden conversations opened with the PIN in this session.
    pub unlocked: &'a HashSet<String>,
    pub friend_ids: &'a HashSet<String>,
    pub labels: &'a [Label],
    /// Labels of each conversation.
    pub labelled: Option<&'a HashMap<String, Vec<i64>>>,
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
        };
        is_shown
            && (!is_hidden(self.settings, &thread.id, thread.presentation.hidden) || self.unlocked.contains(&thread.id))
    }

    /// Name of the way to the page, with how many contacts it lists.
    pub fn page_name(&self) -> String {
        let count = |tab| self.threads.iter().filter(|t| self.is_in(t, tab)).count();
        format!("Danh bạ ({} bạn bè · {} nhóm)", count(ContactsTab::Friends), count(ContactsTab::Groups))
    }

    fn has_label(&self, thread: &Thread, label: i64) -> bool {
        self.labelled.and_then(|labelled| labelled.get(&thread.id)).is_some_and(|own| own.contains(&label))
    }

    /// Places of the conversations of `tab` that match `query`, by name as `view` tells. Names
    /// without a first letter come last either way.
    pub fn rows(&self, tab: ContactsTab, query: &str, view: ContactsView) -> Vec<usize> {
        let label = view.label_of(self.labels).map(|label| label.id);
        let is_shown = |thread: &Thread| self.is_in(thread, tab) && label.is_none_or(|id| self.has_label(thread, id));
        let query = NameQuery::new(query);
        let threads = self.threads.iter().enumerate();
        let mut rows: Vec<usize> =
            threads.filter(|(_, t)| is_shown(t) && query.matches(&t.name)).map(|(index, _)| index).collect();
        rows.sort_by_cached_key(|index| {
            let name = self.threads[*index].name.trim();
            (initial(name) == '#', fold_vn_search(name), name.to_lowercase())
        });
        if view.order == ContactsOrder::NameDown {
            let lettered = rows.partition_point(|index| initial(&self.threads[*index].name) != '#');
            rows[..lettered].reverse();
            rows[lettered..].reverse();
        }
        rows
    }
}

/// Letter a contact is listed under: names with and without accents share one.
pub fn initial(name: &str) -> char {
    let first = fold_vn_search(name.trim()).chars().next().filter(|c| c.is_alphabetic());
    first.and_then(|c| c.to_uppercase().next()).unwrap_or('#')
}
