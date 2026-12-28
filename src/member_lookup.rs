//! Group sender → avatar and display name, for the bubbles of the open group.
//!
//! Built from the 1-1 conversations (contacts) and the group's member list, and kept until
//! one of them changes: each frame only compares a fingerprint of the sources, instead of
//! copying every contact's id, name and avatar into two new maps. Callers borrow the stored
//! strings. A different account or group always rebuilds; [`MemberLookup::clear`] drops
//! everything on an account switch.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::chat::{is_placeholder_thread_name, sidebar_sender_id, ChatMessage, SidebarMember, Thread};

/// Avatar by member id or display name, display name by member id.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MemberMaps {
    pub avatars: HashMap<String, String>,
    pub names: HashMap<String, String>,
    /// Names the user knows people by, from their contacts or given in this app, by member id.
    pub saved: HashMap<String, String>,
}

/// Build the maps: contacts first, then the group's members, which win on the same key.
/// An empty avatar is skipped; a contact's name is kept even when empty, a member's is not. A
/// saved name wins over both, unless its conversation is among the `locked` ones.
pub fn build_member_maps(threads: &[Thread], members: &[SidebarMember], locked: &HashSet<String>) -> MemberMaps {
    let mut maps = MemberMaps::default();
    for th in threads.iter().filter(|th| !th.is_group) {
        if let Some(avatar) = th.avatar.as_ref().filter(|a| !a.is_empty()) {
            maps.avatars.insert(th.id.clone(), avatar.clone());
            maps.avatars.insert(th.name.clone(), avatar.clone());
        }
        maps.names.insert(th.id.clone(), th.name.clone());
    }
    for m in members {
        if let Some(avatar) = m.avatar.as_ref().filter(|a| !a.is_empty()) {
            maps.avatars.insert(m.id.clone(), avatar.clone());
            maps.avatars.insert(m.name.clone(), avatar.clone());
        }
        if !m.name.is_empty() {
            maps.names.insert(m.id.clone(), m.name.clone());
        }
    }
    for th in threads.iter().filter(|th| has_saved_name(th, locked)) {
        maps.saved.insert(th.id.clone(), th.name.clone());
        maps.names.insert(th.id.clone(), th.name.clone());
    }
    maps
}

/// Whether the name of a conversation is one the user knows the person by.
fn has_saved_name(thread: &Thread, locked: &HashSet<String>) -> bool {
    !thread.is_group
        && thread.presentation.contact_name
        && !is_placeholder_thread_name(&thread.name, &thread.id)
        && !locked.contains(&thread.id)
}

/// The name the user knows the person `id` by.
pub fn saved_name<'a>(threads: &'a [Thread], id: &str, locked: &HashSet<String>) -> Option<&'a str> {
    let thread = threads.iter().find(|thread| thread.id == id && !thread.is_group)?;
    has_saved_name(thread, locked).then_some(thread.name.as_str())
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text != "0" && text.bytes().all(|b| b.is_ascii_digit())
}

/// Hash of everything [`build_member_maps`] reads.
pub fn sources_fingerprint(threads: &[Thread], members: &[SidebarMember], locked: &HashSet<String>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for th in threads.iter().filter(|th| !th.is_group) {
        th.id.hash(&mut hasher);
        th.name.hash(&mut hasher);
        th.avatar.hash(&mut hasher);
        has_saved_name(th, locked).hash(&mut hasher);
    }
    0xff_u8.hash(&mut hasher);
    for m in members {
        m.id.hash(&mut hasher);
        m.name.hash(&mut hasher);
        m.avatar.hash(&mut hasher);
    }
    hasher.finish()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LookupKey {
    account: String,
    group: String,
    sources: u64,
}

/// The maps of one group, rebuilt only when their sources change.
#[derive(Debug, Default)]
pub struct MemberLookup {
    key: Option<LookupKey>,
    maps: MemberMaps,
    builds: u64,
}

impl MemberLookup {
    /// Make the maps match `account`'s `group` with these contacts and members.
    pub fn ensure(
        &mut self,
        account: &str,
        group: &str,
        threads: &[Thread],
        members: &[SidebarMember],
        locked: &HashSet<String>,
    ) {
        let sources = sources_fingerprint(threads, members, locked);
        let fresh = self.key.as_ref().is_some_and(|key| {
            key.sources == sources && key.group == group && key.account == account
        });
        if !fresh {
            self.maps = build_member_maps(threads, members, locked);
            self.builds += 1;
            self.key = Some(LookupKey {
                account: account.to_string(),
                group: group.to_string(),
                sources,
            });
        }
    }

    /// Avatar URL for a sender id or display name.
    pub fn avatar(&self, key: &str) -> Option<&str> {
        self.maps.avatars.get(key).map(String::as_str)
    }

    /// Display name for a member id.
    pub fn name(&self, uid: &str) -> Option<&str> {
        self.maps.names.get(uid).map(String::as_str)
    }

    /// The name the user knows the member `uid` by.
    pub fn saved(&self, uid: &str) -> Option<&str> {
        self.maps.saved.get(uid).map(String::as_str)
    }

    /// `msg` with the name the user knows its sender by.
    pub fn as_saved<'a>(&self, msg: &'a ChatMessage) -> Cow<'a, ChatMessage> {
        let id = || sidebar_sender_id(msg).or_else(|| is_number(&msg.sender).then(|| msg.sender.clone()));
        match id().filter(|_| !msg.is_outgoing).and_then(|id| self.saved(&id)) {
            Some(name) if name != msg.sender => Cow::Owned(ChatMessage { sender: name.to_owned(), ..msg.clone() }),
            _ => Cow::Borrowed(msg),
        }
    }

    /// Display names by member id, as the poll card takes them.
    pub fn names(&self) -> &HashMap<String, String> {
        &self.maps.names
    }

    /// The current maps.
    pub fn maps(&self) -> &MemberMaps {
        &self.maps
    }

    /// How many times the maps were built; tests use it to prove reuse.
    pub fn builds(&self) -> u64 {
        self.builds
    }

    /// Drop the maps (account switch, logout).
    pub fn clear(&mut self) {
        self.key = None;
        self.maps = MemberMaps::default();
    }
}
