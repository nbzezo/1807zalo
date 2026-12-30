//! What events change in loaded messages: reactions, recalls, edits, deletes, receipts and typing.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use super::inbox::{is_hidden_locked, locked_threads};
use super::threads::ThreadDataState;
use crate::app_core::events::LocalHistoryRequest;
use crate::app_core::settings::AppSettings;
use crate::member_lookup::saved_name;
use crate::chat::{
    extract_first_url, ChatMessage, FriendshipStatus, LinkMetadata, MuteControlEvent, SeenEvent, SidebarMember, Thread,
    TypingEvent, VanishSetting,
};
use crate::reactions::{banner_seq, BannerMark, ReactionEvent};
use crate::tombstone::MessageKey;
use crate::ui_core::chat_rows::message_key;
use crate::unread::{active_mute_until, is_thread_muted};

/// How long the members of a group are taken for current while names are tagged.
const MEMBERS_KEPT_SECS: i64 = 60;
const RECALLED: &str = "[Tin nhắn đã thu hồi]";

/// A reaction of someone else to a message of the user.
pub struct ReactionNotice {
    pub thread_id: String,
    pub title: String,
    pub avatar: Option<String>,
    pub is_group: bool,
    pub body: String,
    /// The conversation is hidden, so without its PIN neither name nor text may be shown.
    pub hidden: bool,
}

/// What a batch of reactions changed.
#[derive(Default)]
pub struct Reacted {
    /// Conversations to write again.
    pub changed: HashSet<String>,
    pub notices: Vec<ReactionNotice>,
    /// Row keys of messages in the open conversation that just got a reaction, with the emoji.
    pub fresh: Vec<(String, String)>,
    /// Progress to store, so that a replay announces nothing twice.
    pub mark: Option<BannerMark>,
}

/// The message a reaction is for: by id, then by client id, and by time only without either, as
/// two conversations may hold messages of the same time (#1745).
fn reaction_target<'a>(messages: &'a [ChatMessage], event: &ReactionEvent) -> Option<&'a ChatMessage> {
    let by_id = || messages.iter().find(|m| !event.message_id.is_empty() && m.id == event.message_id);
    let by_client = || {
        let client = &event.client_message_id;
        messages.iter().find(|m| !client.is_empty() && m.client_message_id == *client)
    };
    let by_time = || messages.iter().find(|m| event.ts > 0 && m.ts == event.ts);
    by_id().or_else(by_client).or_else(by_time)
}

/// Name of who reacted: a known group member, the other person of a chat, or else the bare id.
fn reactor_name(thread: &Thread, sender: &str, saved: Option<&str>) -> String {
    if sender.trim().is_empty() {
        return thread.name.clone();
    }
    if let Some(saved) = saved.filter(|_| thread.is_group) {
        return saved.to_owned();
    }
    let member = thread.presentation.members.iter().find(|m| m.id == sender && !m.name.trim().is_empty());
    match member {
        Some(member) => member.name.clone(),
        None if !thread.is_group && !thread.name.trim().is_empty() => thread.name.clone(),
        None => sender.to_string(),
    }
}

/// The message that an answer of the server is about, by id, or by time when it has no id.
fn is_message(message: &ChatMessage, id: &str, ts: i64) -> bool {
    if id.is_empty() {
        message.ts == ts
    } else {
        message.id == id || message.storage_message_id() == id
    }
}

fn preview_newest(thread: &mut Thread) {
    if let Some(newest) = thread.messages.last() {
        thread.preview = newest.text.clone();
    }
}

impl ThreadDataState {
    pub fn thread_mut(&mut self, thread_id: &str) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|t| t.id == thread_id)
    }

    /// Record new reactions. Replayed ones, and those to messages of others, neither count nor
    /// notify. `reading` tells whether the user is looking at the open conversation.
    pub fn take_reactions(
        &mut self,
        events: &[ReactionEvent],
        uin: &str,
        settings: &AppSettings,
        reading: bool,
    ) -> Reacted {
        let pending = self.reaction_inbox.pending_len();
        let accepted = self.reaction_inbox.record_new(events);
        let mut changed = HashSet::new();
        for t in &mut self.threads {
            if self.reaction_inbox.apply_to(&mut t.messages) {
                changed.insert(t.id.clone());
            }
        }
        let still_pending = self.reaction_inbox.pending_len().saturating_sub(pending);
        let matched = events.len().saturating_sub(still_pending);
        crate::reactions::trace_batch(events.len(), matched, usize::from(!changed.is_empty()), &[]);

        if self.reaction_banner_mark.0 != uin {
            self.reaction_banner_mark = (uin.to_owned(), crate::reactions::load_banner_mark(uin));
        }
        let done = self.reaction_banner_mark.1.clone();
        let mut next = done.clone();
        let mut notices = Vec::new();
        let now = crate::login::unix_now();
        let muted_threads = &settings.muted_threads;
        let open = self.selected().map(|t| t.id.clone()).unwrap_or_default();
        let messages = self.selected().map_or(&[][..], |t| &t.messages);
        let live = accepted.iter().filter(|event| event.r_type >= 0 && !event.historical);
        let fresh = live.filter_map(|event| {
            let target = reaction_target(messages, event)?;
            Some((message_key(target).to_owned(), event.emoji.clone()))
        });
        let fresh = fresh.collect();
        for event in accepted.iter().filter(|event| !done.is_done(event)) {
            let from_peer =
                event.r_type >= 0 && !event.historical && !event.sender_id.is_empty() && event.sender_id != uin;
            if let Some(seq) = banner_seq(event) {
                // The message may still be loaded later: keep the event for a replay until then.
                let loaded = || self.threads.iter().any(|t| reaction_target(&t.messages, event).is_some());
                next.record(seq, !from_peer || loaded());
            }
            if !from_peer {
                continue;
            }
            let own = |t: &&Thread| reaction_target(&t.messages, event).is_some_and(|m| m.is_outgoing);
            let audible = |t: &&Thread| !is_thread_muted(muted_threads, t, now);
            if settings.enable_notifications {
                let hit = self.threads.iter().filter(audible).find(own);
                if let Some((t, m)) = hit.and_then(|t| Some((t, reaction_target(&t.messages, event)?))) {
                    let name = {
                        let locked = locked_threads(settings, &HashSet::new(), &self.threads);
                        reactor_name(t, &event.sender_id, saved_name(&self.threads, &event.sender_id, &locked))
                    };
                    notices.push(ReactionNotice {
                        thread_id: t.id.clone(),
                        title: t.name.clone(),
                        avatar: t.avatar.clone().filter(|url| !url.trim().is_empty()),
                        is_group: t.is_group,
                        body: crate::os_notify::reaction_banner_body(&name, &event.emoji, &m.text),
                        hidden: is_hidden_locked(settings, &HashSet::new(), &t.id, t.presentation.hidden),
                    });
                }
            }
            let Some(t) = self.threads.iter().find(own) else { continue };
            let thread_id = if event.thread_id.is_empty() { &t.id } else { &event.thread_id };
            let muted = !audible(&t) || active_mute_until(muted_threads, thread_id, t.is_group, now).is_some();
            if !muted && !(reading && *thread_id == open) {
                *self.reaction_unread_counts.entry(thread_id.clone()).or_insert(0) += 1;
            }
        }
        let mark = (next != done).then(|| {
            self.reaction_banner_mark.1 = next.clone();
            next
        });
        Reacted { changed, notices, fresh, mark }
    }

    /// Take back the reaction of the user to a message. Returns whether counts changed.
    pub fn clear_reaction(&mut self, uin: &str, thread_id: &str, message_id: &str, ts: i64) -> bool {
        let is_it = |m: &ChatMessage| (!message_id.is_empty() && m.id == message_id) || (ts > 0 && m.ts == ts);
        let target = self.threads.iter().find(|t| t.id == thread_id).and_then(|t| t.messages.iter().find(|m| is_it(m)));
        let client_id = target.map(|m| m.client_message_id.clone()).unwrap_or_default();
        let own_ids = ["0", uin].into_iter().take(if uin.is_empty() || uin == "0" { 1 } else { 2 });
        let events: Vec<ReactionEvent> = own_ids
            .map(|sender| ReactionEvent {
                message_id: message_id.to_owned(),
                client_message_id: client_id.clone(),
                thread_id: thread_id.to_owned(),
                sender_id: sender.to_owned(),
                r_type: -1,
                ts: crate::login::unix_now(),
                ..Default::default()
            })
            .collect();
        self.reaction_inbox.record_new(&events);
        let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id) else { return false };
        let mut changed = self.reaction_inbox.apply_to(&mut t.messages);
        for m in t.messages.iter_mut().filter(|m| is_it(m)) {
            for event in &events {
                changed |= m.apply_reaction(event);
            }
        }
        changed
    }

    /// Keys of a message deleted for the user, which keep copies of it from coming back.
    pub fn deleted_keys(&self, thread_id: &str, message_id: &str) -> Vec<MessageKey> {
        if message_id.is_empty() {
            return Vec::new();
        }
        let messages = self.threads.iter().filter(|t| t.id == thread_id).flat_map(|t| &t.messages);
        let mut keys: Vec<MessageKey> =
            messages.filter(|m| is_message(m, message_id, 0)).map(crate::tombstone::message_key).collect();
        keys.push(MessageKey::new(message_id.to_owned(), ""));
        keys
    }

    /// Drop a message deleted for the user. Returns whether its conversation is listed.
    pub fn delete_message(&mut self, thread_id: &str, message_id: &str, ts: i64) -> bool {
        let Some(t) = self.thread_mut(thread_id) else { return false };
        let before = t.messages.len();
        t.messages.retain(|m| !is_message(m, message_id, ts));
        if t.messages.len() != before {
            crate::tombstone::rebuild_preview(t);
        }
        true
    }

    /// Mark a message as recalled. `None` when its conversation is not listed, else whether the
    /// message was one of the user.
    pub fn recall_message(&mut self, thread_id: &str, message_id: &str, ts: i64) -> Option<bool> {
        let t = self.thread_mut(thread_id)?;
        let mut outgoing = false;
        if let Some(m) = t.messages.iter_mut().find(|m| is_message(m, message_id, ts)) {
            outgoing = m.is_outgoing;
            crate::chat::apply_recall_merge(m, RECALLED);
        }
        preview_newest(t);
        if t.messages.last().is_some_and(|m| m.text.trim() == RECALLED) {
            t.preview = "Tin nhắn đã được thu hồi".into();
        }
        Some(outgoing)
    }

    /// Show the new text of an edited message, which has the id and time of the copy sent for it.
    /// Returns whether its conversation is listed.
    pub fn edit_message(&mut self, thread_id: &str, old_id: &str, edited: EditedMessage) -> bool {
        let Some(t) = self.thread_mut(thread_id) else { return false };
        let EditedMessage { id, ts, text, mentions } = edited;
        let found = |m: &&mut ChatMessage| if old_id.is_empty() { m.ts == ts } else { m.id == old_id };
        if let Some(m) = t.messages.iter_mut().find(found) {
            m.text = text;
            m.edited = true;
            crate::outgoing_mentions::record(m, mentions);
            m.id = id;
            m.ts = ts;
        }
        preview_newest(t);
        true
    }

    /// Set how long messages of a conversation last, 0 for ever.
    pub fn set_vanish(&mut self, thread_id: &str, duration_sec: i64, started_at_sec: i64) {
        let vanish = (duration_sec > 0).then_some(VanishSetting { duration_sec, started_at_sec });
        if vanish.is_some() {
            self.vanish_user_disabled.remove(thread_id);
        } else {
            self.vanish_user_disabled.insert(thread_id.to_owned());
        }
        if let Some(t) = self.thread_mut(thread_id) {
            t.vanish = vanish;
        }
    }

    /// Empty the messages whose time is up. Returns whether any changed; the conversation then has
    /// to be written, or a restart would bring their text back (#1908).
    pub fn expire_messages(&mut self, thread_id: &str, ids: &[String]) -> bool {
        let Some(t) = self.thread_mut(thread_id) else { return false };
        let mut changed = false;
        for m in t.messages.iter_mut().filter(|m| ids.contains(&m.id)) {
            changed |= crate::chat::apply_vanish_expiry(m);
        }
        if changed {
            preview_newest(t);
        }
        changed
    }

    pub fn take_typing(&mut self, events: Vec<TypingEvent>, uin: &str, now: Instant) {
        for event in events {
            let name = match self.threads.iter().find(|t| t.id == event.thread_id) {
                Some(t) if !t.is_group => Some(t.name.clone()),
                _ => {
                    let members = self.group_members_map.get(&event.thread_id);
                    members.and_then(|all| all.iter().find(|m| m.id == event.uid)).map(|m| m.name.clone())
                }
            };
            self.typing.apply(event, name, uin, now);
        }
    }

    /// Live messages end the typing notice of their senders.
    pub fn end_typing(&mut self, updates: &[Thread]) {
        for update in updates {
            let known = self.threads.iter().find(|t| t.id == update.id);
            self.typing.message_arrived(update, known.map_or(&[], |t| &t.messages));
        }
    }

    /// Mark messages of the user as read by the other side.
    pub fn take_seen(&mut self, events: &[SeenEvent]) {
        for event in events {
            let Some(t) = self.thread_mut(&event.thread_id) else { continue };
            let sent = |m: &&mut ChatMessage| m.is_outgoing && !crate::outgoing::is_unconfirmed(m);
            for m in t.messages.iter_mut().filter(sent) {
                if event.seen_ts == 0 || m.ts <= event.seen_ts * 1000 + 5000 {
                    m.delivery = crate::message_model::DeliveryState::Read;
                }
            }
        }
    }

    /// Mark which people of the list are friends.
    pub fn set_friends(&mut self, friends: &HashSet<String>, send2me_id: &str) {
        let is_person = |t: &&mut Thread| {
            !t.is_group && !crate::chat::is_cloud_thread(t, send2me_id) && !crate::chat::is_oa_or_system_thread(t)
        };
        for t in self.threads.iter_mut().filter(is_person) {
            t.presentation.is_friend = Some(friends.contains(&t.id));
        }
        self.thread_list_cache = None;
    }

    /// Whether `user_id` is a friend and online, or an official account.
    pub fn set_friend_status(
        &mut self,
        user_id: String,
        status: FriendshipStatus,
        online: Option<(bool, String)>,
        is_oa: bool,
    ) {
        self.checking_friend_status.remove(&user_id);
        if is_oa {
            if let Some(t) = self.thread_mut(&user_id) {
                t.presentation.is_oa = Some(true);
            }
            self.friend_status_map.remove(&user_id);
            return;
        }
        if let Some(online) = online {
            self.user_online_map.insert(user_id.clone(), online);
        }
        if status == FriendshipStatus::Friend {
            self.mark_friend(&user_id, true);
        }
        self.friend_status_map.insert(user_id, status);
    }

    /// Whether `user_id` is a friend from now on.
    pub fn mark_friend(&mut self, user_id: &str, is_friend: bool) {
        if let Some(t) = self.thread_mut(user_id).filter(|t| t.presentation.is_friend != Some(is_friend)) {
            t.presentation.is_friend = Some(is_friend);
            self.thread_list_cache = None;
        }
    }

    /// Whether to ask who is in the group now: nobody did in the last minute.
    pub fn members_are_old(&self, group_id: &str, now: i64) -> bool {
        self.group_members_read.get(group_id).is_none_or(|read| now.saturating_sub(*read) >= MEMBERS_KEPT_SECS)
    }

    /// The members of a group came. None at all means that they could not be read: those known stay.
    pub fn set_members(&mut self, group_id: String, members: Vec<SidebarMember>) {
        self.fetching_group_members.remove(&group_id);
        self.group_members_read.insert(group_id.clone(), crate::login::unix_now());
        let known = |data: &Self| data.threads.iter().find(|t| t.id == group_id).map(|t| t.presentation.members.clone());
        let members = if members.is_empty() { known(self).unwrap_or_default() } else { members };
        if let Some(t) = self.thread_mut(&group_id) {
            t.presentation.member_count = Some(members.len() as u64);
            t.presentation.members = members.clone();
        }
        self.group_members_map.insert(group_id, members);
    }

    /// More messages may be stored now than were found before: look again.
    pub fn forget_history(&mut self) {
        self.history_reached_start.clear();
        self.history_local_end.clear();
        self.hydrated_threads.clear();
        self.hydrating_threads.clear();
    }

    /// Add the conversations brought in from a file, and read the open one from the store again.
    pub fn merge_imported(&mut self, threads: Vec<Thread>) {
        for incoming in threads {
            match self.threads.iter_mut().find(|thread| thread.id == incoming.id) {
                Some(known) => crate::chat::merge_thread_into(known, incoming, false),
                None => self.threads.push(incoming),
            }
        }
        self.local_history_request = None;
        self.local_history_failed = false;
        self.forget_history();
    }

    /// Add the conversations read over from the phone.
    pub fn merge_synced(&mut self, mut threads: Vec<Thread>, pins: &[String]) {
        let brought = self.bring_home(&mut threads, &mut HashSet::new());
        self.count_brought(brought, |_| false);
        for mut update in threads {
            let pinned = |thread: &Thread| crate::chat::is_pinned_in_list(&thread.id, thread.is_group, pins);
            update.presentation.pinned = crate::chat::is_valid_pinned_conversation_id(&update.id)
                && (update.presentation.pinned || pins.contains(&update.id) || pinned(&update));
            if let Some(known) = self.threads.iter_mut().find(|thread| thread.id == update.id) {
                crate::chat::merge_thread_into(known, update, true);
                known.presentation.pinned = pinned(known);
            } else if !update.id.is_empty() && update.id != "0" {
                self.threads.push(update);
            }
        }
    }

    /// The request for the stored messages of the open conversation, unless one for it was made.
    /// [`Self::local_history_asked`] has to follow once it is queued.
    pub fn local_history_wanted(&self, uin: &str, epoch: u64) -> Option<LocalHistoryRequest> {
        let id = &self.selected()?.id;
        if self.local_history_request.as_ref().is_some_and(|r| r.targets(uin, id, epoch)) {
            return None;
        }
        Some(new_local_request(uin, id, epoch))
    }

    /// The request for `step` more stored messages of the open conversation than were read so far.
    pub fn older_local_history(&self, uin: &str, epoch: u64, step: usize) -> Option<LocalHistoryRequest> {
        let open = self.selected()?;
        let asked = self.local_history_request.as_ref().filter(|r| r.targets(uin, &open.id, epoch));
        let read = open.messages.len().max(asked.map_or(0, LocalHistoryRequest::limit));
        Some(new_local_request(uin, &open.id, epoch).up_to(read + step))
    }

    pub fn local_history_asked(&mut self, request: LocalHistoryRequest) {
        self.local_history_request = Some(request);
        self.local_history_failed = false;
    }

    /// Merge the stored messages of the open conversation, `None` when they could not be read.
    /// Returns `false` for an answer that is no longer wanted.
    pub fn take_local_history(
        &mut self,
        request: &LocalHistoryRequest,
        page: Option<Thread>,
        uin: &str,
        epoch: u64,
    ) -> bool {
        let Some(open) = self.threads.get_mut(self.selected_thread_index) else { return false };
        if !request.is_current(self.local_history_request.as_ref(), uin, &open.id, epoch) {
            return false;
        }
        match page {
            Some(page) => crate::chat::merge_thread_into(open, page, true),
            None => self.local_history_failed = true,
        }
        true
    }
}

fn new_local_request(uin: &str, thread_id: &str, epoch: u64) -> LocalHistoryRequest {
    static SEQUENCE: AtomicU64 = AtomicU64::new(1);
    LocalHistoryRequest::new(uin, thread_id, epoch, SEQUENCE.fetch_add(1, Ordering::Relaxed))
}

/// What replaces an edited message.
pub struct EditedMessage<'a> {
    pub id: String,
    pub ts: i64,
    pub text: String,
    pub mentions: &'a [crate::outgoing_mentions::OutgoingMention],
}

/// Take over the mute list of the server.
pub fn apply_mute_snapshot(settings: &mut AppSettings, threads: &mut [Thread], mut mutes: HashMap<String, i64>) {
    let now = crate::login::unix_now();
    crate::unread::normalize_muted_threads(&mut mutes, now);
    settings.muted_threads = mutes;
    for t in threads {
        let until = active_mute_until(&settings.muted_threads, &t.id, t.is_group, now);
        t.presentation.muted = until.is_some();
        t.unread.muted = until.is_some();
        t.unread.muted_until = until.filter(|until| *until > 0);
        t.unread.settings_fresh = true;
        t.unread.fresh = true;
    }
}

/// A stored preview picture that may be gone. `loaded`: whether it was fetched.
fn thumb_expired(thumb: &str, loaded: &mut impl FnMut(&str) -> bool) -> bool {
    thumb.contains("zpcloud.zdn.vn") && !loaded(thumb)
}

/// Whether the page behind a link has to be asked for what its card shows.
pub fn wants_link_preview(message: &ChatMessage, mut loaded: impl FnMut(&str) -> bool) -> bool {
    message.link_title.is_none()
        || message.link_thumb.as_deref().is_none_or(|thumb| thumb_expired(thumb, &mut loaded))
}

impl ThreadDataState {
    /// Fill the cards of a link with what its page says. Returns the conversations that changed.
    pub fn take_link_preview(&mut self, meta: &LinkMetadata, mut loaded: impl FnMut(&str) -> bool) -> HashSet<String> {
        fn fill(field: &mut Option<String>, replace: bool, value: &str) -> bool {
            let fills = replace && !value.is_empty() && field.as_deref() != Some(value);
            if fills {
                *field = Some(value.to_owned());
            }
            fills
        }
        let url = meta.url.as_str();
        let mut changed = HashSet::new();
        for thread in &mut self.threads {
            for m in &mut thread.messages {
                let is_it = m.link_url.as_deref() == Some(url) || extract_first_url(&m.text).as_deref() == Some(url);
                if !is_it {
                    continue;
                }
                let untitled = m.link_title.as_deref().is_none_or(|title| title == url);
                let old = m.link_thumb.as_deref();
                let no_picture = old.is_none_or(|thumb| thumb.is_empty() || thumb_expired(thumb, &mut loaded));
                let (no_url, no_text, no_source) = (m.link_url.is_none(), m.link_desc.is_none(), m.link_src.is_none());
                let filled = [
                    fill(&mut m.link_url, no_url, url),
                    fill(&mut m.link_title, untitled, &meta.title),
                    fill(&mut m.link_desc, no_text, &meta.desc),
                    fill(&mut m.link_thumb, no_picture, &meta.thumb),
                    fill(&mut m.link_src, no_source, &meta.src),
                ];
                if filled.contains(&true) {
                    changed.insert(thread.id.clone());
                }
            }
        }
        changed
    }
}

/// Apply mute changes made on another device. Returns whether there were any.
pub fn apply_mute_events(settings: &mut AppSettings, threads: &mut [Thread], events: Vec<MuteControlEvent>) -> bool {
    let changed = !events.is_empty();
    for event in events {
        let muted_threads = &mut settings.muted_threads;
        if event.muted {
            let until = event.settings_until.or(event.muted_until).unwrap_or(-1);
            crate::unread::set_muted_thread(muted_threads, &event.thread_id, event.is_group, until);
        } else {
            crate::unread::clear_muted_thread(muted_threads, &event.thread_id, event.is_group);
        }
        let is_it = |t: &&mut Thread| {
            t.is_group == event.is_group && crate::unread::mute_key_matches(&event.thread_id, &t.id, t.is_group)
        };
        for t in threads.iter_mut().filter(is_it) {
            t.presentation.muted = event.muted;
            t.unread.muted = event.muted;
            t.unread.muted_until = event.muted_until;
            t.unread.settings_fresh = true;
            t.unread.fresh = true;
        }
    }
    changed
}
