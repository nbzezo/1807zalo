//! "Lời mời và gợi ý": people who asked to be friends and those Zalo suggests, as the page of the
//! contacts lists them.

use std::collections::{HashMap, HashSet};

use super::fetched::Fetched;
use super::friendship::FriendStep;
use crate::chat::FriendshipStatus;
use crate::friend_suggestions::{Acquaintance, Acquaintances};
use crate::vn_search::NameQuery;

/// Said below somebody Zalo gives no reason for.
const NO_REASON: &str = "Gợi ý từ Zalo";
const NO_WORDS: &str = "Muốn kết bạn với bạn";

/// A part of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeopleGroup {
    Invites,
    Suggestions,
}

impl PeopleGroup {
    pub const ALL: [Self; 2] = [Self::Invites, Self::Suggestions];

    pub fn title(self) -> &'static str {
        match self {
            Self::Invites => "Lời mời đã nhận",
            Self::Suggestions => "Có thể bạn quen",
        }
    }

    /// The line below the name of `person`.
    pub fn about(self, person: &Acquaintance) -> &str {
        match (self, person.about.as_str()) {
            (Self::Invites, "") => NO_WORDS,
            (Self::Suggestions, "") => NO_REASON,
            (_, about) => about,
        }
    }
}

/// What the page says in the place of people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeopleNote {
    Reading,
    Failed,
    Nobody,
    /// The search finds none.
    NoMatch,
}

/// How far a request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Sending(FriendStep),
    Done,
}

#[derive(Debug, Default)]
pub struct People {
    pub found: Fetched<Acquaintances>,
    /// Suggestions the user does not want to see, until the app ends.
    hidden: HashSet<String>,
    asked: HashMap<String, Asked>,
}

impl People {
    fn of(&self, group: PeopleGroup) -> &[Acquaintance] {
        let found = self.found.known();
        found.map_or(&[], |found| match group {
            PeopleGroup::Invites => &found.invites,
            PeopleGroup::Suggestions => &found.suggestions,
        })
    }

    pub fn get(&self, id: &str) -> Option<&Acquaintance> {
        PeopleGroup::ALL.into_iter().flat_map(|group| self.of(group)).find(|person| person.id == id)
    }

    /// Those of `group` whose name has `query` in it. `is_friend` tells of new friends.
    pub fn listed(&self, group: PeopleGroup, query: &str, is_friend: impl Fn(&str) -> bool) -> Vec<&Acquaintance> {
        let query = NameQuery::new(query);
        let is_shown = |person: &&Acquaintance| {
            !self.hidden.contains(&person.id) && !is_friend(&person.id) && query.matches(&person.name)
        };
        self.of(group).iter().filter(is_shown).collect()
    }

    /// How many requests wait for an answer.
    pub fn invites(&self, is_friend: impl Fn(&str) -> bool) -> usize {
        self.of(PeopleGroup::Invites).iter().filter(|person| !is_friend(&person.id)).count()
    }

    /// What to say when `count` people are listed.
    pub fn note(&self, count: usize, query: &str) -> Option<PeopleNote> {
        match &self.found {
            Fetched::Failed(..) => Some(PeopleNote::Failed),
            _ if count > 0 => None,
            Fetched::Missing | Fetched::Reading(None) => Some(PeopleNote::Reading),
            _ if !query.trim().is_empty() => Some(PeopleNote::NoMatch),
            _ => Some(PeopleNote::Nobody),
        }
    }

    pub fn hide(&mut self, id: &str) {
        self.hidden.insert(id.to_owned());
    }

    pub fn show_hidden(&mut self) {
        self.hidden.clear();
    }

    /// How many suggestions are hidden.
    pub fn hidden(&self) -> usize {
        self.of(PeopleGroup::Suggestions).iter().filter(|person| self.hidden.contains(&person.id)).count()
    }

    pub fn asked(&self, id: &str) -> Option<Asked> {
        self.asked.get(id).copied()
    }

    /// `step` is on its way to `id`. Returns `false` when one is already.
    pub fn ask(&mut self, id: &str, step: FriendStep) -> bool {
        if matches!(self.asked(id), Some(Asked::Sending(_))) {
            return false;
        }
        self.asked.insert(id.to_owned(), Asked::Sending(step));
        true
    }

    /// A request to `id` did not work.
    pub fn failed(&mut self, id: &str) {
        self.asked.remove(id);
    }

    /// `id` stands to the user as `status` tells now.
    pub fn changed(&mut self, id: &str, status: FriendshipStatus) {
        let step = match self.asked(id) {
            Some(Asked::Sending(step)) => Some(step),
            _ => None,
        };
        if status == FriendshipStatus::OutgoingPending && self.get(id).is_some() {
            self.asked.insert(id.to_owned(), Asked::Done);
            return;
        }
        let is_over = status == FriendshipStatus::Friend || step.is_some_and(|step| step.leads_to() == status);
        if !is_over {
            return;
        }
        self.asked.remove(id);
        if let Some(found) = self.found.known_mut() {
            found.invites.retain(|person| person.id != id);
            if status == FriendshipStatus::Friend {
                found.suggestions.retain(|person| person.id != id);
            }
        }
    }
}
