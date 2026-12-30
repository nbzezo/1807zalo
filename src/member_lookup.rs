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
use std::ops::Range;

use serde_json::Value;

use crate::chat::{is_placeholder_thread_name, sidebar_sender_id, ChatMessage, SidebarMember, Thread};
use crate::ui_core::message_text::without_recall_mark;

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

/// The tags of `msg`, whose places count UTF-16 units of its text.
fn tags_of(msg: &ChatMessage) -> Option<Vec<Value>> {
    if !msg.text.contains('@') {
        return None;
    }
    let stored = || msg.history_source.as_ref()?.pointer("/meta/mentionsList");
    match msg.wire_ref.fields.get("mentions").or_else(stored)? {
        Value::Array(tags) => Some(tags.clone()),
        Value::String(tags) => serde_json::from_str(tags).ok(),
        _ => None,
    }
}

/// Where a tag stands and the account it is for.
fn place_of(tag: &Value) -> Option<(Range<usize>, String)> {
    let number = |key: &str| {
        let value = tag.get(key)?;
        let number = value.as_u64().or_else(|| value.as_str()?.parse().ok())?;
        usize::try_from(number).ok()
    };
    let start = number("pos")?;
    let uid = tag.get("uid").or_else(|| tag.get("userId"))?;
    let uid = uid.as_str().map(str::to_owned).or_else(|| uid.as_u64().map(|id| id.to_string()))?;
    Some((start..start.checked_add(number("len")?)?, uid))
}

/// `msg` with its tags showing the names the user knows people by, as `saved` gives them. The text
/// that was sent holds the names from Zalo. `None` when nothing changes.
fn with_saved_tags<'a>(msg: &ChatMessage, saved: impl Fn(&str) -> Option<&'a str>) -> Option<ChatMessage> {
    let mut tags = tags_of(msg)?;
    let written = without_recall_mark(&msg.text);
    let units: Vec<u16> = written.encode_utf16().collect();
    let mut places: Vec<_> = tags
        .iter()
        .enumerate()
        .filter_map(|(index, tag)| place_of(tag).map(|(range, uid)| (index, range, uid)))
        .filter(|(_, range, _)| range.end <= units.len())
        .collect();
    places.sort_by_key(|(_, range, _)| range.start);
    let (mut text, mut copied, mut changed) = (Vec::with_capacity(units.len()), 0, false);
    for (index, range, uid) in places {
        if range.start < copied {
            return None;
        }
        text.extend_from_slice(units.get(copied..range.start)?);
        copied = range.end;
        let label = String::from_utf16(units.get(range)?).ok()?;
        let start = text.len();
        match label.trim_end().strip_prefix('@').zip(saved(&uid)).filter(|(name, saved)| name != saved) {
            Some((name, saved)) => {
                changed = true;
                let after = label.get(1 + name.len()..)?;
                text.extend(format!("@{saved}{after}").encode_utf16());
            }
            None => text.extend(label.encode_utf16()),
        }
        let tag = tags.get_mut(index)?.as_object_mut()?;
        tag.insert("pos".into(), start.into());
        tag.insert("len".into(), (text.len() - start).into());
    }
    if !changed {
        return None;
    }
    text.extend_from_slice(units.get(copied..)?);
    let mark = msg.text.strip_suffix(written)?;
    let mut shown = ChatMessage { text: format!("{mark}{}", String::from_utf16(&text).ok()?), ..msg.clone() };
    shown.wire_ref.fields.insert("mentions".into(), Value::Array(tags));
    Some(shown)
}

/// `text`, a preview made from `msg`, with its tags showing the names the user knows people by.
pub fn preview_as_saved<'t, 'a>(
    text: &'t str,
    msg: &ChatMessage,
    saved: impl Fn(&str) -> Option<&'a str>,
) -> Cow<'t, str> {
    let Some(tags) = tags_of(msg).filter(|_| text.contains('@')) else { return Cow::Borrowed(text) };
    let units: Vec<u16> = without_recall_mark(&msg.text).encode_utf16().collect();
    let mut names: Vec<(String, Option<&str>)> = Vec::new();
    for (range, uid) in tags.iter().filter_map(place_of) {
        let label = units.get(range).and_then(|label| String::from_utf16(label).ok());
        let Some(label) = label.map(|label| label.trim_end().to_owned()) else { continue };
        if label.len() > 1 && label.starts_with('@') {
            let known = saved(&uid);
            match names.iter_mut().find(|(other, _)| *other == label) {
                // Two people with one name: the preview does not tell which is which.
                Some((_, name)) if *name != known => *name = None,
                Some(_) => {}
                None => names.push((label, known)),
            }
        }
    }
    names.sort_by_key(|(label, _)| std::cmp::Reverse(label.len()));
    let (mut shown, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('@') {
        let (before, tail) = rest.split_at(at);
        shown.push_str(before);
        let ends = |label: &str| {
            let after = tail.strip_prefix(label)?;
            after.chars().next().is_none_or(|next| !next.is_alphanumeric() && next != '_').then_some(after)
        };
        let found = names.iter().find_map(|(label, name)| Some((label, name, ends(label)?)));
        let (label, name, after) = match found {
            Some((label, name, after)) => (label.as_str(), *name, after),
            None => ("@", None, tail.strip_prefix('@').unwrap_or_default()),
        };
        match name {
            Some(name) => shown.extend(["@", name]),
            None => shown.push_str(label),
        }
        rest = after;
    }
    shown.push_str(rest);
    Cow::Owned(shown)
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

    /// `msg` with the names the user knows its sender and the people tagged in it by.
    pub fn as_saved<'a>(&self, msg: &'a ChatMessage) -> Cow<'a, ChatMessage> {
        let id = || sidebar_sender_id(msg).or_else(|| is_number(&msg.sender).then(|| msg.sender.clone()));
        match id().filter(|_| !msg.is_outgoing).and_then(|id| self.saved(&id)) {
            Some(name) if name != msg.sender => {
                let shown = with_saved_tags(msg, |id| self.saved(id)).unwrap_or_else(|| msg.clone());
                Cow::Owned(ChatMessage { sender: name.to_owned(), ..shown })
            }
            _ => with_saved_tags(msg, |id| self.saved(id)).map_or(Cow::Borrowed(msg), Cow::Owned),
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
