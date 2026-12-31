//! The conversations of the signed-in account and what was read of them.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::inbox::ListCache;
use crate::app_core::events::{GuiEvent, LocalHistoryRequest};
use crate::chat::{ChatMessage, Thread};
use crate::mem_compact::{cap_hash_map, cap_hash_set, trim_inactive_threads};
use crate::ui_core::poll_card::PollCardState;
use crate::ui_core::popup_state::IncomingPopupState;

/// Messages kept in memory of a conversation that is not open.
const KEPT_MESSAGES: usize = 80;

/// A loaded-message jump stays bound to its conversation and exact reference.
pub struct QuoteJump {
    pub thread_id: String,
    pub reference: String,
    pub highlight_until: Instant,
    /// Length of the highlight in seconds.
    pub highlight_secs: f32,
    pub scroll_pending: bool,
}

impl QuoteJump {
    /// Scroll to `reference` in `thread_id` and highlight it for `secs` seconds.
    pub fn new(thread_id: &str, reference: String, secs: u64) -> Self {
        Self {
            thread_id: thread_id.to_string(),
            reference,
            highlight_until: crate::history_jump::highlight_deadline(secs),
            highlight_secs: secs as f32,
            scroll_pending: true,
        }
    }

    pub fn target_index(&self, thread_id: &str, messages: &[ChatMessage]) -> Option<usize> {
        if self.thread_id != thread_id || Instant::now() >= self.highlight_until {
            return None;
        }
        crate::message_navigation::unique_reference_index(messages, &self.reference)
    }

    /// Strength of the highlight now, and in how many seconds it changes next.
    pub fn highlight(&self, motion: crate::chat_motion::Motion) -> (f32, f32) {
        use crate::chat_motion::{highlight_strength, HIGHLIGHT_IN_SECS, HIGHLIGHT_OUT_SECS};
        let left = crate::history_jump::seconds_left(self.highlight_until);
        let fade_out = motion.secs(HIGHLIGHT_OUT_SECS);
        let strength = highlight_strength(left, self.highlight_secs, motion.secs(HIGHLIGHT_IN_SECS), fade_out);
        (strength, if strength < 1.0 { 0.0 } else { left - fade_out })
    }
}

/// Conversations, unread state, hydration bookkeeping and per-conversation caches.
#[derive(Default)]
pub struct ThreadDataState {
    /// Thread batches of the shown account held while a switch is in flight.
    pub switch_held: crate::switch_hold::SwitchHold<GuiEvent>,
    pub threads: Vec<Thread>,
    pub selected_thread_index: usize,
    /// Ids of people who were listed under another one in this session, with that newer id.
    pub moved_ids: HashMap<String, String>,
    pub unread_counts: HashMap<String, usize>,
    /// Conversations marked as unread by hand, until they are opened.
    pub marked_unread: HashSet<String>,
    /// The conversation that was marked as unread by hand while it was open. It stays unread until
    /// it is opened again or something new comes in it.
    pub kept_unread: Option<String>,
    pub reaction_unread_counts: HashMap<String, usize>,
    /// Newest message id per thread already reported as seen in this session.
    pub seen_sent: HashMap<String, String>,
    /// Conversations with a receipt that the server did not take, until they are opened again.
    pub seen_failed: HashSet<String>,
    /// Message IDs that have already triggered an unread bump/notification in this session (#146).
    pub notified_msg_ids: HashSet<String>,
    /// Event ledger for reaction counts (see `reactions::ReactionInbox`).
    pub reaction_inbox: crate::reactions::ReactionInbox,
    /// `(uin, banner progress)`: persisted so replayed reactions do not re-banner.
    pub reaction_banner_mark: (String, crate::reactions::BannerMark),
    /// Rich corner notification popup for incoming messages
    pub incoming_popup: Option<IncomingPopupState>,
    /// An unfinished reply of the popup while the app is locked or in the tray.
    pub kept_reply: Option<IncomingPopupState>,
    pub history_reached_start: HashSet<String>,
    /// 1-1 threads whose every stored message is loaded. Older ones exist only on the phone or
    /// in a Zalo PC backup, so asking the server again cannot bring them.
    pub history_local_end: HashSet<String>,
    /// Threads whose initial auto-hydration completed successfully; prevents repeated SQLite/HTTP work on 1-1 DMs.
    pub hydrated_threads: HashSet<String>,
    /// Threads with an in-flight auto-hydration request awaiting worker completion.
    pub hydrating_threads: HashSet<String>,
    pub local_history_request: Option<LocalHistoryRequest>,
    pub local_history_failed: bool,
    pub quote_jump: Option<QuoteJump>,
    /// Threads whose vanish timer was explicitly disabled by the user in this session;
    /// prevents stale in-flight history snapshots from re-enabling the timer during merge.
    pub vanish_user_disabled: HashSet<String>,
    /// Cleared when something outside its key changes the list.
    pub thread_list_cache: Option<ListCache>,
    pub typing: crate::typing_state::TypingState,
    pub user_online_map: HashMap<String, (bool, String)>,
    pub friend_status_map: HashMap<String, crate::chat::FriendshipStatus>,
    pub checking_friend_status: HashSet<String>,
    pub group_members_map: HashMap<String, Vec<crate::chat::SidebarMember>>,
    pub fetching_group_members: HashSet<String>,
    /// When the members of a group were last read, in seconds.
    pub group_members_read: HashMap<String, i64>,
    /// Group poll cards (session-only), keyed by poll id.
    pub polls: HashMap<String, PollCardState>,
    /// Earlier versions of edited messages, by message id, for their dialog.
    pub edit_history_cache: HashMap<String, Vec<crate::store::MessageEditRecord>>,
    pub message_search: crate::message_search::MessageSearch,
    /// Messages that went to their own group in this session, and that group. A stored page read
    /// before may still bring one back to the old group.
    pub moved_home: HashMap<String, String>,
}

/// A read receipt to send.
pub struct SeenReport {
    pub is_group: bool,
    pub targets: Vec<crate::seen_receipt::SeenTarget>,
    /// Newest message of `targets`, kept in `seen_sent` once the receipt is queued.
    pub newest: String,
}

/// Which message of the open conversation is highlighted after a jump, and how strongly.
#[derive(Clone, Copy)]
pub struct JumpTarget {
    pub index: usize,
    pub strength: f32,
    /// Seconds until the strength changes.
    pub changes_in: f32,
}

impl ThreadDataState {
    /// List `contact` again after its conversation was deleted. Returns whether the list changed:
    /// a new message may have brought the conversation back by now.
    pub fn keep_contact(&mut self, contact: Option<Box<Thread>>) -> bool {
        let Some(contact) = contact.filter(|contact| !self.threads.iter().any(|t| t.id == contact.id)) else {
            return false;
        };
        self.threads.push(*contact);
        self.thread_list_cache = None;
        true
    }

    /// Keep what stays in memory bounded: conversations that are not open lose all but their
    /// newest messages, which are stored on this machine, and the caches keep their limits.
    pub fn compact(&mut self, active: Option<&str>) {
        for id in trim_inactive_threads(&mut self.threads, active, KEPT_MESSAGES) {
            self.history_reached_start.remove(&id);
            self.history_local_end.remove(&id);
        }
        let active = active.map(str::to_owned);
        cap_hash_map(&mut self.group_members_map, 48, active.as_ref());
        cap_hash_map(&mut self.group_members_read, 48, active.as_ref());
        cap_hash_map(&mut self.edit_history_cache, 48, None);
        cap_hash_map(&mut self.polls, 96, None);
        cap_hash_map(&mut self.user_online_map, 384, active.as_ref());
        cap_hash_set(&mut self.notified_msg_ids, 2048);
    }

    /// The id under which the conversation `id` is listed now. Answers to what was asked before
    /// its person got a new id still name the old one.
    pub fn id_now(&self, id: &str) -> String {
        let listed = self.threads.iter().any(|thread| thread.id == id);
        self.moved_ids.get(id).filter(|_| !listed).map_or(id, String::as_str).to_owned()
    }

    /// Put a new conversation at the top. The open one stays open.
    pub fn add_first(&mut self, thread: Thread) {
        if !self.threads.is_empty() {
            self.selected_thread_index += 1;
        }
        self.threads.insert(0, thread);
    }

    /// The message the reader jumped to, while it is highlighted. A jump that ended is forgotten.
    pub fn jump_target(&mut self, motion: crate::chat_motion::Motion) -> Option<JumpTarget> {
        let jump = self.quote_jump.as_ref()?;
        let thread = self.threads.get(self.selected_thread_index);
        let Some(index) = thread.and_then(|thread| jump.target_index(&thread.id, &thread.messages)) else {
            self.quote_jump = None;
            return None;
        };
        let (strength, changes_in) = jump.highlight(motion);
        Some(JumpTarget { index, strength, changes_in })
    }

    /// Add the stored messages around the one a jump leads to.
    pub fn add_jump_block(&mut self, block: Thread) {
        if let Some(thread) = self.threads.get_mut(self.selected_thread_index) {
            crate::chat::merge_thread_into(thread, block, true);
            crate::history_coverage::note_changed(&thread.id);
        }
    }

    pub fn total_unread(&self) -> usize {
        self.unread_counts.values().sum()
    }

    pub fn selected(&self) -> Option<&Thread> {
        self.threads.get(self.selected_thread_index)
    }

    /// Mark a conversation as read, also in the database of `uin`, so that reopening the app does
    /// not count its messages again (#119, #146).
    pub fn mark_read(&mut self, thread_id: &str, uin: &str) {
        if let Some(message_id) = self.drop_unread(thread_id) {
            save_read_point(uin, thread_id, message_id);
        }
    }

    /// Drop the unread marks of a conversation and move its read point to the newest message.
    /// Returns the read point to store.
    pub fn drop_unread(&mut self, thread_id: &str) -> Option<String> {
        self.unread_counts.remove(thread_id);
        self.reaction_unread_counts.remove(thread_id);
        let thread = self.threads.iter_mut().find(|t| t.id == thread_id)?;
        let ids = thread.messages.iter().filter(|m| !m.id.is_empty()).map(|m| m.id.clone());
        self.notified_msg_ids.extend(ids);
        crate::unread::advance_thread_read_point(thread)
    }

    /// The user opens a conversation, or the open one once more: it counts as read again, and a
    /// receipt that did not get through is due again.
    pub fn opened(&mut self, thread_id: &str) {
        self.kept_unread = None;
        if self.seen_failed.remove(thread_id) {
            self.seen_sent.remove(thread_id);
        }
    }

    /// Mark a conversation as unread by hand.
    pub fn mark_unread(&mut self, thread_id: &str) {
        self.unread_counts.insert(thread_id.to_owned(), 1);
        self.marked_unread.insert(thread_id.to_owned());
        if self.selected().is_some_and(|open| open.id == thread_id) {
            self.kept_unread = Some(thread_id.to_owned());
        }
    }

    /// Whether the open conversation stays unread although it is on screen, because the user just
    /// marked it so.
    pub fn stays_unread(&self, thread_id: &str) -> bool {
        self.kept_unread.as_deref() == Some(thread_id) && self.unread_counts.get(thread_id) == Some(&1)
    }

    /// The marks of the account came from the server: show the new ones, and drop those taken back on
    /// another device unless messages wait there too.
    pub fn take_unread_marks(&mut self, marks: &[crate::unread::ManualUnreadMark]) {
        let is_marked = |thread: &&Thread| {
            marks.iter().any(|mark| {
                mark.is_of(thread) || self.moved_ids.get(&mark.thread_id).is_some_and(|id| *id == thread.id)
            })
        };
        let marked: HashSet<String> = self.threads.iter().filter(is_marked).map(|t| t.id.clone()).collect();
        for thread in &self.threads {
            let id = &thread.id;
            if marked.contains(id) {
                self.unread_counts.entry(id.clone()).or_insert(1);
            } else if self.marked_unread.contains(id)
                && self.unread_counts.get(id) == Some(&1)
                && crate::unread::unread_counts_from_read_points(std::slice::from_ref(thread)).is_empty()
            {
                self.unread_counts.remove(id);
            }
        }
        self.marked_unread = marked;
    }

    /// Follow what the account read on another device. A read point never moves back, and what came
    /// after it stays unread. Returns the read points that moved, by the id the list uses, and
    /// whether nothing is left to read there.
    pub fn read_elsewhere(&mut self, points: &[crate::unread::ReadPoint]) -> Vec<(String, String, bool)> {
        let mut moved = Vec::new();
        for point in points {
            let id = self.moved_ids.get(&point.thread_id).cloned();
            let Some(thread) = self.threads.iter_mut().find(|t| point.is_of(t) || id.as_deref() == Some(t.id.as_str()))
            else {
                continue;
            };
            let before = thread.unread.last_seen_id.clone();
            thread.unread.advance_seen(&point.message_id);
            if thread.unread.last_seen_id == before {
                continue;
            }
            let is_unread = |m: &&ChatMessage| crate::unread::tray_unread_message(m, &point.message_id);
            let left = thread.messages.iter().filter(is_unread).count();
            let id = thread.id.clone();
            let known = self.unread_counts.get(&id).copied().unwrap_or(0);
            if left == 0 {
                self.unread_counts.remove(&id);
                self.reaction_unread_counts.remove(&id);
            } else if left < known {
                self.unread_counts.insert(id.clone(), left);
            }
            moved.push((id, point.message_id.clone(), left == 0));
        }
        moved
    }

    /// The receipt for the incoming messages of a conversation not reported yet in this session.
    pub fn seen_report(&self, thread_id: &str) -> Option<SeenReport> {
        let thread = self.threads.iter().find(|t| t.id == thread_id)?;
        let sent = self.seen_sent.get(thread_id).map(String::as_str);
        let targets = crate::seen_receipt::targets(&thread.messages, sent);
        let newest = targets.last()?.msg_id.clone();
        Some(SeenReport { is_group: thread.is_group, targets, newest })
    }
}

/// Queue the write of a read point.
pub fn save_read_point(uin: &str, thread_id: &str, message_id: String) {
    let (db, thread_id) = (crate::store::db_path_for_account(uin), thread_id.to_owned());
    crate::store_jobs::shared()
        .submit(db, "threads::set_thread_read", move |store| store.set_thread_read(&thread_id, &message_id));
}
