//! Notes and tasks made from hidden conversations, which nothing shows until the PIN is entered.

use std::collections::HashSet;

use crate::personal_notes::PersonalNote;
use crate::personal_tasks::PersonalTask;

/// What a reminder says instead of opening a note or task that is withheld.
pub const PIN_FIRST: &str =
    "Nội dung này thuộc hội thoại đang ẩn. Hãy nhập mã PIN vào ô Tìm kiếm, mở hội thoại đó rồi bấm lại.";

/// Said when an open note of a hidden conversation could not be stored.
pub const HIDDEN_NOT_SAVED: &str =
    "Chưa lưu được một ghi chú của hội thoại đang ẩn. Nội dung vẫn được giữ; hãy mở hội thoại đó bằng mã PIN để lưu lại.";

/// A note or task that can come from a conversation and lie inside another one.
pub trait FromConversation {
    fn id(&self) -> Option<i64>;
    fn parent(&self) -> Option<i64>;
    fn is_from(&self, threads: &HashSet<String>) -> bool;
}

impl FromConversation for PersonalNote {
    fn id(&self) -> Option<i64> {
        self.id
    }

    fn parent(&self) -> Option<i64> {
        self.parent_id
    }

    fn is_from(&self, threads: &HashSet<String>) -> bool {
        !threads.is_empty() && self.conversations().any(|id| threads.contains(id))
    }
}

impl FromConversation for PersonalTask {
    fn id(&self) -> Option<i64> {
        self.id
    }

    fn parent(&self) -> Option<i64> {
        self.content.parent_id
    }

    fn is_from(&self, threads: &HashSet<String>) -> bool {
        !threads.is_empty() && self.conversations().into_iter().any(|id| threads.contains(id))
    }
}

/// The items taken out of a list, with their places in the whole list.
#[derive(Debug)]
pub struct Withheld<T> {
    threads: HashSet<String>,
    items: Vec<(usize, T)>,
}

impl<T> Default for Withheld<T> {
    fn default() -> Self {
        Self { threads: HashSet::new(), items: Vec::new() }
    }
}

impl<T: FromConversation> Withheld<T> {
    /// The conversations whose items are withheld.
    pub fn threads(&self) -> &HashSet<String> {
        &self.threads
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter().map(|(_, item)| item)
    }

    pub fn holds(&self, id: Option<i64>) -> bool {
        id.is_some() && self.iter().any(|item| item.id() == id)
    }

    /// Whether `item` must not be shown.
    pub fn covers(&self, item: &T) -> bool {
        item.is_from(&self.threads) || self.holds(item.id()) || self.holds(item.parent())
    }

    /// Withhold what comes from `threads` instead. Returns whether they are others than before.
    pub fn set_threads(&mut self, threads: &HashSet<String>, items: &mut Vec<T>) -> bool {
        let changed = self.threads != *threads;
        if changed {
            self.threads.clone_from(threads);
            self.put_back(items);
            self.take_out(items);
        }
        changed
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Make `items` whole again, for a change that needs all of them. [`Self::take_out`] follows.
    pub fn put_back(&mut self, items: &mut Vec<T>) {
        for (place, item) in self.items.drain(..) {
            if item.id().is_none() || items.iter().all(|other| other.id() != item.id()) {
                items.insert(place.min(items.len()), item);
            }
        }
    }

    /// Take what comes from the hidden conversations out of `items`, with all that lies inside.
    pub fn take_out(&mut self, items: &mut Vec<T>) {
        if self.threads.is_empty() {
            return;
        }
        let mut hidden: Vec<bool> = items.iter().map(|item| item.is_from(&self.threads)).collect();
        if !hidden.contains(&true) {
            return;
        }
        let mut inside: HashSet<i64> = HashSet::new();
        loop {
            let known = inside.len();
            for (item, hidden) in items.iter().zip(&mut hidden) {
                *hidden |= item.parent().is_some_and(|parent| inside.contains(&parent));
                inside.extend(item.id().filter(|_| *hidden));
            }
            if inside.len() == known {
                break;
            }
        }
        let whole = std::mem::take(items);
        for (place, (item, hidden)) in whole.into_iter().zip(hidden).enumerate() {
            if hidden {
                self.items.push((place, item));
            } else {
                items.push(item);
            }
        }
    }
}
