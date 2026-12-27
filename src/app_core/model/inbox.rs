//! Which conversations the list shows, and in what order. No drawing.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use crate::app_core::settings::{AppSettings, ChatFolder};
use crate::chat::{ArchivedMembershipState, InboxTabFilter, StrangerBoxSummary, Thread};
use crate::clock::normalize_ts_ms;
use crate::contact_book::AddressBook;
use crate::message_search::{append_db_hits, DbHit, MAX_HITS};
use crate::ui_core::thread_visibility::show_in_middle_list;
use crate::vn_search::{fold_vn_search, matches_vn_query, NameQuery};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThreadFilter {
    All,
    Other,
    Direct,
    Groups,
    Strangers,
}

impl ThreadFilter {
    pub fn to_inbox_filter(self) -> InboxTabFilter {
        match self {
            Self::All => InboxTabFilter::AllOrPriority,
            Self::Other => InboxTabFilter::Other,
            Self::Direct | Self::Strangers => InboxTabFilter::Direct,
            Self::Groups => InboxTabFilter::Groups,
        }
    }
}

/// One message listed under "TIN NHẮN TÌM THẤY".
#[derive(Clone, Debug)]
pub struct MsgHit {
    pub thread_id: String,
    /// Empty when the message has no id yet; a click then falls back to the in-chat search.
    pub msg_id: String,
    pub thread_name: String,
    pub text: String,
    pub time: String,
    pub is_group: bool,
}

pub type MsgHits = Vec<MsgHit>;

/// Labels shared with the phone, as far as the list needs them.
#[derive(Clone, Copy)]
pub struct Labels<'a> {
    /// Whether they were read from the server; folders then name them by id.
    pub ready: bool,
    pub threads: &'a HashMap<String, Vec<i64>>,
    pub folders: &'a HashMap<String, Vec<i64>>,
    /// The labels the list is narrowed to.
    pub selected: &'a [i64],
}

/// Everything that decides what the list shows.
#[derive(Clone, Copy)]
pub struct Inbox<'a> {
    pub threads: &'a [Thread],
    pub selected: usize,
    pub unread: &'a HashMap<String, usize>,
    pub settings: &'a AppSettings,
    pub archived: &'a ArchivedMembershipState,
    pub labels: Labels<'a>,
    pub friend_ids: &'a HashSet<String>,
    pub send2me_id: &'a str,
    pub own_uin: &'a str,
    /// Hidden conversations opened with the PIN in this session.
    pub unlocked: &'a HashSet<String>,
    pub filter: ThreadFilter,
    /// Its names and numbers are searched too.
    pub book: &'a AddressBook,
}

/// The text of the search box, prepared once for the whole list.
pub struct ListQuery {
    text: String,
    folded: String,
    name: NameQuery,
}

impl ListQuery {
    pub fn new(input: &str) -> Self {
        let text = input.trim().to_lowercase();
        Self { folded: fold_vn_search(&text), name: NameQuery::new(&text), text }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Whether the text is long enough to look into messages too.
    pub fn searches_messages(&self) -> bool {
        self.text.chars().count() >= 2
    }
}

/// Whether the text of the search box is a phone number to look up on Zalo.
pub fn is_phone_query(input: &str) -> bool {
    input.chars().filter(char::is_ascii_digit).count() >= 8
        && input.trim().chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '.'))
}

/// Whether a row shows as pinned (server flag or local pin list).
pub fn is_pinned(thread: &Thread, pinned_ids: &[String]) -> bool {
    thread.presentation.pinned
        || pinned_ids.contains(&thread.id)
        || crate::chat::is_pinned_in_list(&thread.id, thread.is_group, pinned_ids)
}

pub fn is_hidden(settings: &AppSettings, thread_id: &str, presentation_hidden: bool) -> bool {
    settings.hidden_threads.contains(thread_id) || presentation_hidden
}

/// Whether a conversation is hidden and its PIN was not entered in this session.
pub fn is_hidden_locked(
    settings: &AppSettings,
    unlocked: &HashSet<String>,
    thread_id: &str,
    presentation_hidden: bool,
) -> bool {
    settings.has_hidden_chat_pin()
        && is_hidden(settings, thread_id, presentation_hidden)
        && !unlocked.contains(thread_id)
}

/// Conversations that no list offers until their PIN is entered.
pub fn locked_threads(settings: &AppSettings, unlocked: &HashSet<String>, threads: &[Thread]) -> HashSet<String> {
    if !settings.has_hidden_chat_pin() {
        return HashSet::new();
    }
    let marked = threads.iter().filter(|thread| thread.presentation.hidden).map(|thread| &thread.id);
    settings.hidden_threads.iter().chain(marked).filter(|id| !unlocked.contains(*id)).cloned().collect()
}

/// Whether the search text is the PIN of hidden conversations. `checked` keeps the last answer, as
/// the check is slow on purpose.
pub fn matches_hidden_pin(settings: &AppSettings, checked: &mut (String, bool), query: &str) -> bool {
    if !settings.has_hidden_chat_pin() || query.len() != 4 || !query.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if checked.0 != query {
        let matched = crate::app_lock::verify_hidden_pin_digest(
            query,
            &settings.hidden_chat_pin_salt,
            &settings.hidden_chat_pin_hash,
        );
        *checked = (query.to_string(), matched);
    }
    checked.1
}

/// Where the row of the stranger box goes among `rows`: before the first conversation that is not
/// pinned and not newer than the box, else after all of them. Runs for every frame and the newest
/// time walks all messages of a conversation, so it stops at the first match.
pub fn stranger_box_place(threads: &[Thread], rows: &[usize], pinned_ids: &[String], latest_ts: i64) -> usize {
    let latest = normalize_ts_ms(latest_ts);
    rows.iter()
        .position(|&index| {
            threads.get(index).is_some_and(|t| {
                !is_pinned(t, pinned_ids)
                    && (latest_ts == 0
                        || latest >= newest_message_ts(t).max(normalize_ts_ms(t.presentation.last_message_ts)))
            })
        })
        .unwrap_or(rows.len())
}

fn newest_message_ts(thread: &Thread) -> i64 {
    thread.messages.iter().map(|m| normalize_ts_ms(m.ts)).max().unwrap_or(0)
}

/// Rows and message hits of the last pass. Filtering and sorting well over a thousand
/// conversations for every frame is too slow (#135).
pub struct ListCache {
    key: u64,
    made: Instant,
    /// Places of the listed conversations, in order.
    pub rows: Vec<usize>,
    hits: MsgHits,
}

impl ListCache {
    /// How long a result is kept when nothing in its key changed.
    const KEEP: Duration = Duration::from_millis(500);

    /// `made` is read after the pass, so that a slow one is still kept for its full time.
    pub fn new(key: u64, rows: Vec<usize>, hits: MsgHits, made: Instant) -> Self {
        Self { key, made, rows, hits }
    }

    pub fn get(&self, key: u64) -> Option<(Vec<usize>, MsgHits)> {
        (self.key == key && self.made.elapsed() < Self::KEEP).then(|| (self.rows.clone(), self.hits.clone()))
    }
}

impl Inbox<'_> {
    /// What the list depends on, for [`ListCache`]. `revision` covers what the caller tracks itself.
    pub fn cache_key(&self, query: &ListQuery, revision: impl Hash) -> u64 {
        let mut h = DefaultHasher::new();
        (&query.text, self.filter, self.selected, self.threads.len()).hash(&mut h);
        for t in self.threads.iter().take(64) {
            (&t.id, &t.preview, t.messages.len()).hash(&mut h);
        }
        if let Some(t) = self.threads.get(self.selected) {
            (&t.id, t.messages.len(), t.messages.last().map(|m| m.ts)).hash(&mut h);
        }
        (self.settings.pinned_threads.len(), self.settings.hidden_threads.len()).hash(&mut h);
        (self.settings.has_hidden_chat_pin(), self.settings.split_priority_inbox).hash(&mut h);
        (self.send2me_id, self.friend_ids.len(), self.unlocked.len()).hash(&mut h);
        (self.archived.archived_threads.len(), self.archived.version).hash(&mut h);
        revision.hash(&mut h);
        h.finish()
    }

    /// The filter tabs above the list with the unread count each shows.
    pub fn tabs(&self) -> Vec<(ThreadFilter, &'static str, usize)> {
        let strangers = (ThreadFilter::Strangers, "Người lạ", self.stranger_box().unread_total);
        let (direct, groups) = ((ThreadFilter::Direct, "Cá nhân", 0), (ThreadFilter::Groups, "Nhóm", 0));
        if !self.settings.split_priority_inbox {
            return vec![(ThreadFilter::All, "Tất cả", 0), direct, groups, strangers];
        }
        let archived = &self.archived.archived_threads;
        let other = crate::chat::count_other_inbox_unread(self.threads, self.unread, archived, |t| self.hidden(t));
        vec![(ThreadFilter::All, "Ưu tiên", 0), (ThreadFilter::Other, "Khác", other), direct, groups, strangers]
    }

    /// Pinned conversations that have a row in the list.
    pub fn pinned_count(&self) -> usize {
        self.threads
            .iter()
            .filter(|t| show_in_middle_list(&t.id, self.send2me_id, false))
            .filter(|t| is_pinned(t, &self.settings.pinned_threads))
            .count()
    }

    fn in_groups_tab(&self, thread: &Thread) -> bool {
        thread.is_group
            && !(self.settings.split_priority_inbox && self.archived.is_archived(&thread.id, thread.is_group))
    }

    /// The group opened when the "Nhóm" tab is picked.
    pub fn first_group(&self) -> Option<usize> {
        self.threads.iter().position(|t| self.in_groups_tab(t) && !self.hidden(t))
    }

    fn label_ids(&self, thread_id: &str) -> &[i64] {
        self.labels.threads.get(thread_id).map_or(&[], Vec::as_slice)
    }

    fn unread_of(&self, thread: &Thread) -> usize {
        self.unread.get(&thread.id).copied().unwrap_or(0)
    }

    fn hidden(&self, thread: &Thread) -> bool {
        is_hidden(self.settings, &thread.id, thread.presentation.hidden)
    }

    fn hidden_locked(&self, thread: &Thread) -> bool {
        is_hidden_locked(self.settings, self.unlocked, &thread.id, thread.presentation.hidden)
    }

    /// How well the address book matches. It tells nothing about a conversation that is locked.
    fn book_rank(&self, thread: &Thread, query: &ListQuery) -> Option<u8> {
        if self.hidden_locked(thread) {
            return None;
        }
        self.book.search_rank(&thread.id, &query.name, &query.text)
    }

    fn passes_active_folder(&self, thread: &Thread) -> bool {
        let name = self.settings.active_chat_folder.trim();
        name.is_empty()
            || self
                .settings
                .chat_folders
                .iter()
                .find(|folder| folder.name == name)
                .is_none_or(|folder| self.matches_folder(thread, folder))
    }

    /// A folder without rules takes every conversation.
    pub fn matches_folder(&self, thread: &Thread, folder: &ChatFolder) -> bool {
        let label_ids = self.labels.folders.get(&folder.name).map_or(&[][..], Vec::as_slice);
        let by_label = if self.labels.ready { !label_ids.is_empty() } else { !folder.labels.is_empty() };
        let by_kind = folder.only_direct || folder.only_groups || folder.only_unread;
        if !by_label && !by_kind && folder.thread_ids.is_empty() {
            return true;
        }
        if folder.thread_ids.contains(&thread.id) {
            return true;
        }
        if (folder.only_direct && thread.is_group)
            || (folder.only_groups && !thread.is_group)
            || (folder.only_unread && self.unread_of(thread) == 0)
        {
            return false;
        }
        let label_matches = if self.labels.ready {
            crate::labels::matches_any(self.label_ids(&thread.id), label_ids)
        } else {
            folder.labels.is_empty()
                || self.settings.thread_labels.get(&thread.id).is_some_and(|label| folder.labels.contains(label))
        };
        label_matches && (by_kind || by_label)
    }

    /// Unread messages of every conversation in `folder`.
    pub fn folder_unread(&self, folder: &ChatFolder) -> usize {
        self.threads.iter().filter(|t| self.matches_folder(t, folder)).map(|t| self.unread_of(t)).sum()
    }

    pub fn stranger_box(&self) -> StrangerBoxSummary {
        crate::chat::summarize_stranger_box(
            self.threads,
            self.unread,
            self.friend_ids,
            self.send2me_id,
            self.own_uin,
            |t| self.hidden(t),
        )
    }

    fn passes_filter(&self, thread: &Thread, searching: bool, hidden: bool, archived: bool) -> bool {
        let split = self.settings.split_priority_inbox;
        if self.filter == ThreadFilter::Strangers {
            return !thread.is_group
                && crate::chat::is_stranger_thread(thread, self.friend_ids, self.send2me_id, self.own_uin)
                && (!split || searching || !archived);
        }
        let filter = self.filter.to_inbox_filter();
        let in_box = !searching
            && matches!(self.filter, ThreadFilter::All | ThreadFilter::Direct)
            && crate::chat::is_in_stranger_box(thread, self.friend_ids, self.send2me_id, self.own_uin, hidden);
        !in_box
            && crate::chat::thread_matches_inbox_filter(filter, split, !searching, thread.is_group, archived, hidden)
    }

    /// `pin_entered`: the search text is the PIN of hidden conversations, which alone are listed.
    fn shows(&self, index: usize, thread: &Thread, query: &ListQuery, pin_entered: bool) -> bool {
        let searching = !query.is_empty();
        if !show_in_middle_list(&thread.id, self.send2me_id, searching)
            || !crate::labels::matches_any(self.label_ids(&thread.id), self.labels.selected)
        {
            return false;
        }
        let hidden = self.hidden(thread);
        if pin_entered {
            return hidden;
        }
        if hidden && !searching {
            return false;
        }
        let archived = self.archived.is_archived(&thread.id, thread.is_group);
        // Like official Zalo: contacts that never had a message stay out of the list unless
        // searched for, turned on in the settings or selected.
        let has_messages = !thread.messages.is_empty()
            || !thread.preview.trim().is_empty()
            || thread.name.contains("Cloud của tôi")
            || self.settings.show_all_contacts
            || searching
            || index == self.selected
            || (self.settings.split_priority_inbox && self.filter == ThreadFilter::Other && archived);
        self.passes_filter(thread, searching, hidden, archived)
            && self.passes_active_folder(thread)
            && has_messages
            && (!searching
                || query.name.matches(&thread.name)
                || thread.id.contains(&query.text)
                || self.book_rank(thread, query).is_some())
    }

    /// Places in `threads` of the rows, in order: best match of the name, pinned, newest.
    pub fn rows(&self, query: &ListQuery, pin_entered: bool) -> Vec<usize> {
        let mut rows: Vec<_> = self
            .threads
            .iter()
            .enumerate()
            .filter(|(index, thread)| self.shows(*index, thread, query, pin_entered))
            .map(|(index, thread)| {
                let own = query.name.rank(&thread.name);
                let book = self.book_rank(thread, query);
                let rank = own.into_iter().chain(book).min().unwrap_or(u8::MAX);
                (index, rank, is_pinned(thread, &self.settings.pinned_threads), newest_message_ts(thread))
            })
            .collect();
        rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.2.cmp(&a.2)).then_with(|| b.3.cmp(&a.3)));
        rows.into_iter().map(|(index, ..)| index).collect()
    }

    /// Messages that contain the search text: loaded ones first, then those found on disk.
    pub fn message_hits(&self, query: &ListQuery, stored: &[DbHit]) -> MsgHits {
        let mut hits: MsgHits = self
            .threads
            .iter()
            .filter(|thread| !self.hidden_locked(thread))
            .flat_map(|thread| thread.messages.iter().rev().map(move |message| (thread, message)))
            .filter(|(_, message)| matches_vn_query(&message.text, &query.text, &query.folded))
            .take(MAX_HITS)
            .map(|(thread, message)| MsgHit {
                thread_id: thread.id.clone(),
                msg_id: message.id.clone(),
                thread_name: thread.name.clone(),
                text: message.text.clone(),
                time: message.time.clone(),
                is_group: thread.is_group,
            })
            .collect();
        append_db_hits(
            &mut hits,
            stored,
            |h| (&h.thread_id, &h.msg_id, &h.text),
            |hit| {
                let thread = self.threads.iter().find(|t| t.id == hit.thread_id && !self.hidden_locked(t))?;
                Some(MsgHit {
                    thread_id: thread.id.clone(),
                    msg_id: hit.msg_id.clone(),
                    thread_name: thread.name.clone(),
                    text: hit.text.clone(),
                    time: crate::clock::message_time(hit.ts),
                    is_group: thread.is_group,
                })
            },
        );
        hits
    }
}

/// Select the most recent non-hidden conversation when startup loads sidebar summaries without message bodies.
pub fn startup_selected_thread_index(threads: &[Thread], hidden: &HashSet<String>) -> Option<usize> {
    let newest = |thread: &Thread| {
        crate::clock::normalize_ts_ms(thread.messages.last().map_or(thread.presentation.last_message_ts, |m| m.ts))
    };
    threads
        .iter()
        .enumerate()
        .filter(|(_, thread)| !thread.presentation.hidden && !hidden.contains(&thread.id))
        .max_by_key(|(_, thread)| newest(thread))
        .or_else(|| threads.iter().enumerate().max_by_key(|(_, thread)| newest(thread)))
        .map(|(index, _)| index)
}
