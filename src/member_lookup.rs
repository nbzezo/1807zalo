//! Group sender → avatar and display name, for the bubbles of the open group.
//!
//! Built from the 1-1 conversations (contacts) and the group's member list, and kept until
//! one of them changes: each frame only compares a fingerprint of the sources, instead of
//! copying every contact's id, name and avatar into two new maps. Callers borrow the stored
//! strings. A different account or group always rebuilds; [`MemberLookup::clear`] drops
//! everything on an account switch.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::chat::{SidebarMember, Thread};

/// Avatar by member id or display name, display name by member id.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MemberMaps {
    pub avatars: HashMap<String, String>,
    pub names: HashMap<String, String>,
}

/// Build the maps: contacts first, then the group's members, which win on the same key.
/// An empty avatar is skipped; a contact's name is kept even when empty, a member's is not.
pub fn build_member_maps(threads: &[Thread], members: &[SidebarMember]) -> MemberMaps {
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
    maps
}

/// Hash of everything [`build_member_maps`] reads.
pub fn sources_fingerprint(threads: &[Thread], members: &[SidebarMember]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for th in threads.iter().filter(|th| !th.is_group) {
        th.id.hash(&mut hasher);
        th.name.hash(&mut hasher);
        th.avatar.hash(&mut hasher);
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
    pub fn ensure(&mut self, account: &str, group: &str, threads: &[Thread], members: &[SidebarMember]) {
        let sources = sources_fingerprint(threads, members);
        let fresh = self.key.as_ref().is_some_and(|key| {
            key.sources == sources && key.group == group && key.account == account
        });
        if !fresh {
            self.maps = build_member_maps(threads, members);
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
