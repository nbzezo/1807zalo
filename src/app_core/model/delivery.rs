//! Merging a batch of conversations and their messages into the list: what counts as unread, what
//! the user is told about, and which conversations have to be written again.

use std::collections::HashSet;

use super::corner_popup::counting_popup;
use super::inbox::{is_hidden_locked, locked_threads};
use super::moved_contacts::Moved;
use super::own_names;
use super::threads::ThreadDataState;
use crate::late_recall::{self, LateRecall};
use crate::app_core::settings::{AppSettings, TrayBubbleMode};
use crate::chat::{sidebar_sender_id, threads_represent_same_contact, ChatMessage, Thread};
use crate::member_lookup::saved_name;
use crate::ui_core::popup_state::{self, IncomingPopupState};
use crate::unread::{
    active_mute_until, advance_thread_read_point, apply_muted_settings_to_thread, collect_fresh_incoming_unread,
    compare_ids, is_thread_muted, tray_unread_message,
};

/// Ids kept of messages the user was already told about.
const MAX_NOTIFIED: usize = 8192;
/// Longest message text in a notification, in characters.
const PREVIEW_CHARS: usize = 96;

type Popup = Option<IncomingPopupState>;

/// How a batch reached the frontend.
#[derive(Clone, Copy, Default)]
pub struct Delivery {
    /// Messages pushed while online.
    pub live: bool,
    /// An older page of a conversation.
    pub history: bool,
    /// The user asked for that page.
    pub user_initiated: bool,
    /// Messages older than this are dropped from the conversation again.
    pub window_edge: Option<i64>,
}

/// The person in front of the list and what they can see now.
pub struct Reader<'a> {
    pub uin: &'a str,
    pub settings: &'a AppSettings,
    /// Hidden conversations opened with the PIN.
    pub unlocked_hidden: &'a HashSet<String>,
    /// The open conversation is in front of them: its messages are drawn, not covered by a lock,
    /// in a window that has the focus.
    pub reading: bool,
    /// The window is away in the Windows tray, where nothing is read or announced one by one.
    pub parked: bool,
    /// Notifications name neither the sender nor the text.
    pub masked: bool,
}

/// Messages already announced while the window is away in the tray.
pub struct ParkedAlerts {
    since_ms: i64,
    delivered: HashSet<(String, String, String)>,
}

impl ParkedAlerts {
    /// The window went away at `now`, in seconds.
    pub fn since(now: i64) -> Self {
        Self { since_ms: crate::clock::normalize_ts_ms(now), delivered: HashSet::new() }
    }

    /// Whether `messages` hold one after the read point `seen` that came since then and was not
    /// announced yet.
    pub fn record(&mut self, account: &str, thread: &str, messages: &[ChatMessage], seen: &str) -> bool {
        let came =
            |m: &&ChatMessage| tray_unread_message(m, seen) && crate::clock::normalize_ts_ms(m.ts) >= self.since_ms;
        let mut alert = false;
        for message in messages.iter().filter(came) {
            alert |= self.delivered.insert((account.to_owned(), thread.to_owned(), message.id.clone()));
        }
        alert
    }
}

/// What is left to do after a merge.
#[derive(Default)]
pub struct Merged {
    /// Something the user has not seen came in.
    pub alert: bool,
    pub unread_changed: bool,
    /// The open conversation and the message it was read up to, to store.
    pub read_point: Option<(String, String)>,
    /// Title and text of the system notifications.
    pub banners: Vec<(String, String)>,
    /// Avatars the corner popup needs.
    pub avatars: Vec<String>,
    /// Notices of the watched words of groups.
    pub watch_toasts: Vec<String>,
    /// New messages by conversation, for the scripts that react to them.
    pub script_messages: Vec<(String, Vec<ChatMessage>)>,
    pub touched: HashSet<String>,
    /// Names Zalo has now for conversations the user named otherwise, by id, to keep.
    pub zalo_names: Vec<own_names::ZaloName>,
    /// People listed under another id now.
    pub moved: Vec<Moved>,
    /// Conversations may have been joined or renamed, so all of them have to be written.
    pub rewrite_all: bool,
    /// Recalls of messages that are not loaded, to apply to the stored ones.
    pub late_recalls: Vec<LateRecall>,
}

/// Name and shortened text of a message for a notification.
fn notification_text(thread_name: &str, is_group: bool, sender: &str, text: &str) -> (String, String) {
    let title =
        if is_group && !sender.is_empty() { format!("{sender} · {thread_name}") } else { thread_name.to_string() };
    let text = text.trim();
    let preview = if text.is_empty() {
        "[ Đính kèm / Nhãn dán ]".to_string()
    } else if text.chars().count() > PREVIEW_CHARS {
        text.chars().take(PREVIEW_CHARS).chain(['…']).collect()
    } else {
        text.to_string()
    };
    (title, preview)
}

/// Title, text and avatar of a notification, without anything private when `masked`.
pub fn mask_notification(
    masked: bool,
    title: &str,
    body: &str,
    avatar: Option<String>,
    unread: usize,
) -> (String, String, Option<String>) {
    let (title, body) = crate::app_lock::mask_notification_content(masked, masked, title, body, unread);
    (title, body, avatar.filter(|_| !masked))
}

/// A message to tell the user about.
struct Notice<'a> {
    thread: &'a Thread,
    sender: &'a str,
    text: &'a str,
    unread: usize,
    masked: bool,
}

/// Put a notice in the corner popup and among the system notifications, as `mode` allows.
fn announce(notice: Notice, mode: TrayBubbleMode, popup: &mut Popup, merged: &mut Merged) {
    let Notice { thread, sender, text, unread, masked } = notice;
    match mode {
        TrayBubbleMode::Off => *popup = None,
        TrayBubbleMode::Simple => {
            let next = counting_popup(thread.id.clone(), thread.is_group, unread);
            merged.banners.push((next.title.clone(), next.text.clone()));
            *popup = Some(next);
        }
        TrayBubbleMode::Full => {
            let (label, preview) = notification_text(&thread.name, thread.is_group, sender, text);
            let avatar = thread.avatar.clone().filter(|url| !url.trim().is_empty());
            let (title, body, avatar) = mask_notification(masked, &label, &preview, avatar, unread);
            merged.avatars.extend(avatar.clone());
            let (popup_title, popup_text) = if masked {
                (title.clone(), body.clone())
            } else if text.trim().is_empty() {
                (thread.name.clone(), preview)
            } else {
                (thread.name.clone(), text.to_string())
            };
            let mut next =
                IncomingPopupState::new(thread.id.clone(), popup_title, popup_text, avatar, thread.is_group, unread);
            next.private = masked;
            if thread.is_group && !masked {
                next.sender = sender.trim().to_string();
            }
            popup_state::deliver(popup, next);
            merged.banners.push((title, body));
        }
    }
}

/// Mute choice for a conversation of the batch.
struct Mute {
    /// End of the mute kept in the settings, 0 or less for "until turned on again".
    until: Option<i64>,
    /// The server sent its own choice with the batch.
    server_sent: bool,
}

impl Mute {
    fn settle(&self, thread: &mut Thread, now: i64) {
        if let Some(until) = self.until {
            thread.presentation.muted = true;
            thread.unread.muted = true;
            thread.unread.muted_until = (until > 0).then_some(until);
        } else if self.server_sent {
            thread.presentation.muted = thread.unread.is_muted_at(now);
        } else if thread.unread.muted_until.is_some_and(|until| until <= now) {
            thread.presentation.muted = false;
            thread.unread.muted = false;
            thread.unread.muted_until = None;
        }
    }
}

/// Id, sender and text of a message.
type Incoming = (String, Sender, String);

/// Name of who wrote a message, and their id when it is known.
type Sender = (String, Option<String>);

fn incoming(message: &ChatMessage) -> Incoming {
    (message.id.clone(), (message.sender.clone(), sidebar_sender_id(message)), message.text.clone())
}

/// Whether an update under another id is about the person of `listed`, whom the user may have
/// given another name.
fn is_same_person(listed: &Thread, update: &Thread, reader: &Reader) -> bool {
    let own = || own_names::of(reader.settings, reader.uin, &listed.id).filter(|_| !listed.is_group);
    threads_represent_same_contact(listed, update)
        || own().is_some_and(|own| {
            let (id, avatar) = (listed.id.clone(), listed.avatar.clone());
            let known = Thread { id, name: own.from_zalo.clone(), avatar, ..Thread::default() };
            threads_represent_same_contact(&known, update)
        })
}

fn is_listed_id(id: &str) -> bool {
    !id.is_empty() && id != "0"
}

/// One batch on its way into the list.
struct Pass<'a> {
    how: Delivery,
    reader: &'a Reader<'a>,
    now: i64,
    /// Id of the open conversation.
    open: String,
    /// The conversation on screen and how many of its messages are drawn.
    shown: &'a mut (String, usize),
    record_parked: &'a mut dyn FnMut(&Thread, &str) -> bool,
    merged: Merged,
}

impl Pass<'_> {
    fn reads(&self, thread_id: &str) -> bool {
        thread_id == self.open && self.reader.reading
    }

    fn muted(&self, thread: &Thread) -> bool {
        is_thread_muted(&self.reader.settings.muted_threads, thread, self.now)
    }

    /// Live messages while the window is away in the Windows tray.
    fn parked_live(&self) -> bool {
        self.reader.parked && self.how.live
    }

    fn count_for_tray(&mut self, update: &Thread, seen: &str, muted: bool) {
        if self.parked_live() && !muted && self.reader.settings.enable_notifications {
            self.merged.alert |= (self.record_parked)(update, seen);
        }
    }

    fn announce(
        &mut self,
        threads: &[Thread],
        thread: &Thread,
        (_, (sender, id), text): &Incoming,
        unread: usize,
        popup: &mut Popup,
    ) {
        self.merged.alert = true;
        let settings = self.reader.settings;
        let locked = is_hidden_locked(settings, self.reader.unlocked_hidden, &thread.id, thread.presentation.hidden);
        let locked_names = locked_threads(settings, self.reader.unlocked_hidden, threads);
        let id = id.as_deref().filter(|_| thread.is_group);
        let sender = id.and_then(|id| saved_name(threads, id, &locked_names)).unwrap_or(sender);
        let notice = Notice { thread, sender, text, unread, masked: self.reader.masked || locked };
        announce(notice, settings.tray_bubble_mode, popup, &mut self.merged);
    }

    /// Merge into a conversation listed under the same id.
    fn merge_same(&mut self, data: &mut ThreadDataState, index: usize, mut update: Thread, mute: &Mute) {
        let Some(known) = data.threads.get_mut(index) else { return };
        let muted = self.muted(known) || self.muted(&update);
        let was_empty = known.messages.is_empty();
        let old_len = known.messages.len();
        let old_newest = known.messages.iter().map(|m| m.ts).max().unwrap_or(0);
        let old_ids: HashSet<String> =
            known.messages.iter().filter(|m| !m.id.is_empty()).map(|m| m.id.clone()).collect();
        let seen = known.unread.last_seen_id.clone().unwrap_or_default();
        self.count_for_tray(&update, &seen, muted);
        let parked_news: Option<Vec<Incoming>> = self.parked_live().then(|| {
            let is_new =
                |m: &&ChatMessage| tray_unread_message(m, &seen) && (seen.is_empty() || !old_ids.contains(&m.id));
            update.messages.iter().filter(is_new).map(incoming).collect()
        });
        if self.how.history && data.vanish_user_disabled.contains(&known.id) {
            update.vanish = None;
        }
        crate::chat::merge_thread_into(known, update, true);
        self.merged.touched.insert(known.id.clone());
        if let Some(edge) = self.how.window_edge {
            if crate::history_sync::trim_below_window(&mut known.messages, edge) > 0 {
                crate::history_coverage::note_changed(&known.id);
            }
        }
        mute.settle(known, self.now);
        if was_empty && known.unread.last_seen_id.is_none() && !self.parked_live() {
            // The first messages of a conversation are history, not news.
            if !self.reader.parked {
                let _ = advance_thread_read_point(known);
            }
        } else {
            let seen = known.unread.last_seen_id.clone().unwrap_or_default();
            let news = parked_news.unwrap_or_else(|| {
                let fresh = collect_fresh_incoming_unread(&known.messages, &seen, &old_ids, old_newest);
                fresh.into_iter().map(incoming).collect()
            });
            self.count_news(data, index, news, muted);
        }
        let Some(known) = data.threads.get(index) else { return };
        let added = known.messages.len().saturating_sub(old_len);
        if added == 0 {
            return;
        }
        if !self.how.history {
            self.collect_triggers(known, &old_ids, muted);
        }
        if known.id == self.shown.0 {
            self.shown.1 = crate::message_navigation::render_limit_after_merge(
                &known.messages,
                (!was_empty).then_some(old_newest),
                self.shown.1,
                added,
                self.how.user_initiated,
            );
        }
    }

    /// Count the news of a listed conversation, or take them as read when it is open.
    fn count_news(&mut self, data: &mut ThreadDataState, index: usize, news: Vec<Incoming>, muted: bool) {
        let Some(known) = data.threads.get_mut(index).filter(|_| !news.is_empty()) else { return };
        if data.notified_msg_ids.len() > MAX_NOTIFIED {
            data.notified_msg_ids.clear();
        }
        if self.reads(&known.id) {
            data.notified_msg_ids.extend(news.into_iter().map(|(id, ..)| id));
            data.unread_counts.remove(&known.id);
            if let Some(message_id) = advance_thread_read_point(known) {
                self.merged.read_point = Some((known.id.clone(), message_id));
            }
            return;
        }
        let news: Vec<Incoming> =
            news.into_iter().filter(|(id, ..)| data.notified_msg_ids.insert(id.clone())).collect();
        let Some(newest) = news.last() else { return };
        self.merged.unread_changed = true;
        let unread = data.unread_counts.entry(known.id.clone()).or_insert(0);
        *unread += news.len();
        if !muted && !self.reader.parked && !self.how.history {
            let unread = *unread;
            let Some(known) = data.threads.get(index) else { return };
            self.announce(&data.threads, known, newest, unread, &mut data.incoming_popup);
        }
    }

    /// New messages that watched words and scripts look at.
    fn collect_triggers(&mut self, thread: &Thread, old_ids: &HashSet<String>, muted: bool) {
        let fresh = crate::group_watch::fresh_trigger_messages(&thread.messages, old_ids);
        if fresh.is_empty() {
            return;
        }
        if thread.is_group {
            let hits = crate::group_watch::match_new_messages(self.reader.uin, &thread.id, &fresh);
            if !muted && self.reader.settings.enable_notifications {
                let notice =
                    |h: crate::group_watch::WatchHit| format!("🔔 [{}] {}: {}", h.keyword, h.sender, h.preview);
                let (settings, unlocked) = (self.reader.settings, self.reader.unlocked_hidden);
                if !is_hidden_locked(settings, unlocked, &thread.id, thread.presentation.hidden) {
                    self.merged.watch_toasts.extend(hits.into_iter().map(notice));
                } else if !hits.is_empty() {
                    self.merged.watch_toasts.push("🔔 Bạn có thông báo mới".to_owned());
                }
            }
        }
        self.merged.script_messages.push((thread.id.clone(), fresh.into_iter().cloned().collect()));
    }

    /// Merge into a conversation of the same person listed under another id.
    fn merge_alias(&mut self, data: &mut ThreadDataState, index: usize, mut update: Thread, mute: &Mute) {
        let Some(known) = data.threads.get_mut(index) else { return };
        if self.how.history && data.vanish_user_disabled.contains(&known.id) {
            update.vanish = None;
        }
        let from = known.id.clone();
        crate::chat::merge_thread_into(known, update, true);
        if let Some(own) = own_names::of(self.reader.settings, self.reader.uin, &from) {
            own.name.clone_into(&mut known.name);
        }
        self.merged.touched.insert(known.id.clone());
        mute.settle(known, self.now);
        let (is_group, to) = (known.is_group, known.id.clone());
        if !is_group && from != to {
            self.moved(data, from, to);
        }
    }

    /// Let what the list keeps by id go along with a person.
    fn moved(&mut self, data: &mut ThreadDataState, from: String, to: String) {
        let was_open = self.open == from;
        if was_open {
            self.open.clone_from(&to);
        }
        if self.shown.0 == from {
            self.shown.0.clone_from(&to);
        }
        for counts in [&mut data.unread_counts, &mut data.reaction_unread_counts] {
            if let Some(count) = counts.remove(&from) {
                *counts.entry(to.clone()).or_insert(0) += count;
            }
        }
        if let Some(status) = data.friend_status_map.remove(&from) {
            data.friend_status_map.entry(to.clone()).or_insert(status);
        }
        if data.vanish_user_disabled.remove(&from) {
            data.vanish_user_disabled.insert(to.clone());
        }
        let popups = data.incoming_popup.iter_mut().chain(&mut data.kept_reply);
        popups.filter(|popup| popup.thread_id == from).for_each(|popup| popup.thread_id.clone_from(&to));
        data.moved_ids.values_mut().filter(|id| **id == from).for_each(|id| id.clone_from(&to));
        data.moved_ids.remove(&to);
        data.moved_ids.insert(from.clone(), to.clone());
        self.merged.moved.push(Moved { from, to, was_open });
    }

    /// Add a conversation the list does not have.
    fn add(&mut self, data: &mut ThreadDataState, mut thread: Thread) {
        self.merged.touched.insert(thread.id.clone());
        let muted = self.muted(&thread);
        let seen = thread.unread.last_seen_id.clone().unwrap_or_default();
        self.count_for_tray(&thread, &seen, muted);
        if seen.is_empty() && !self.parked_live() {
            // Without a read point its messages are history (#1445): only later ones are news.
            if !self.reader.parked {
                let _ = advance_thread_read_point(&mut thread);
            }
            data.threads.push(thread);
            return;
        }
        let mut news: Vec<Incoming> = Vec::new();
        for m in &thread.messages {
            let counts = !m.is_outgoing
                && m.kind != crate::message_model::MessageKind::System
                && m.unread_policy.counts_unread()
                && (seen.is_empty() || compare_ids(&m.id, &seen) == Some(std::cmp::Ordering::Greater))
                && (!self.parked_live() || !m.id.is_empty());
            if counts && (m.id.is_empty() || data.notified_msg_ids.insert(m.id.clone())) {
                news.push(incoming(m));
            }
        }
        if let Some(newest) = news.last().filter(|_| !self.reads(&thread.id)) {
            self.merged.unread_changed = true;
            *data.unread_counts.entry(thread.id.clone()).or_insert(0) += news.len();
            if !self.reader.parked && !muted {
                self.announce(&data.threads, &thread, newest, news.len(), &mut data.incoming_popup);
            }
        }
        data.threads.push(thread);
    }
}

impl ThreadDataState {
    /// Merge a batch into the list. `shown` is the conversation on screen with the number of
    /// messages it draws. `record_parked` counts the messages of a conversation after a read point
    /// for the Windows tray, and tells whether any was new.
    pub fn merge_batch(
        &mut self,
        mut updates: Vec<Thread>,
        how: Delivery,
        reader: &Reader,
        shown: &mut (String, usize),
        record_parked: &mut dyn FnMut(&Thread, &str) -> bool,
    ) -> Merged {
        let was_open = self.threads.get_mut(self.selected_thread_index).map(crate::chat::without_messages);
        let listed = |t: &&Thread| is_listed_id(&t.id);
        let update_ids: HashSet<String> = updates.iter().filter(listed).map(|t| t.id.clone()).collect();
        let mut live_ids = update_ids.clone();
        live_ids.extend(self.threads.iter().filter(listed).map(|t| t.id.clone()));
        let now = crate::login::unix_now();
        let open = was_open.as_ref().map(|t| t.id.clone()).unwrap_or_default();
        let mut merged = Merged::default();
        let brought = self.bring_home(&mut updates, &mut merged.touched);
        if how.live {
            let held = |id: &str| self.threads.iter().find(|t| t.id == id).map(|t| t.messages.as_slice());
            merged.late_recalls = late_recall::take(&mut updates, held);
            for late in &merged.late_recalls {
                let thread = self.threads.iter_mut().find(|t| t.id == late.thread_id);
                if thread.is_some_and(|thread| late_recall::show_in_preview(thread, &late.recall)) {
                    merged.touched.insert(late.thread_id.clone());
                }
            }
        }
        let mut pass = Pass { how, reader, now, open, shown, record_parked, merged };
        let muted_threads = &reader.settings.muted_threads;
        for mut update in updates {
            let mute = Mute {
                until: active_mute_until(muted_threads, &update.id, update.is_group, now),
                server_sent: update.unread.settings_fresh,
            };
            apply_muted_settings_to_thread(muted_threads, &mut update, now);
            let same_person = |t: &Thread| !update_ids.contains(&t.id) && is_same_person(t, &update, reader);
            let same_id = self.threads.iter().position(|t| t.id == update.id);
            let alias = same_id.is_none().then(|| self.threads.iter().position(same_person)).flatten();
            if alias.is_none() {
                let news = own_names::show_on_news(reader.settings, reader.uin, &mut update);
                pass.merged.zalo_names.extend(news);
            }
            if let Some(index) = same_id {
                pass.merge_same(self, index, update, &mute);
            } else if let Some(index) = alias {
                pass.merge_alias(self, index, update, &mute);
            } else if is_listed_id(&update.id) {
                pass.add(self, update);
            }
        }
        let open = pass.open.clone();
        pass.merged.unread_changed |= self.count_brought(brought, |id| id == open && reader.reading);
        pass.merged.rewrite_all =
            crate::chat::deduplicate_touched(&mut self.threads, &pass.merged.touched, Some(&live_ids));
        let Pass { open, mut merged, .. } = pass;
        self.keep_open(was_open.map(|t| Thread { id: open.clone(), ..t }));
        if self.selected_thread_index >= self.threads.len() {
            self.selected_thread_index = self.threads.len().saturating_sub(1);
        }
        // A merge may bring a stale history total; the event ledger is authoritative.
        if !self.reaction_inbox.is_empty() {
            for t in &mut self.threads {
                if self.reaction_inbox.apply_to(&mut t.messages) {
                    merged.touched.insert(t.id.clone());
                }
            }
        }
        merged
    }

    /// Find the open conversation again, by id first, so that people sharing a display name never
    /// swap places (#63).
    fn keep_open(&mut self, was_open: Option<Thread>) {
        let Some(was_open) = was_open else { return };
        let by_id = self.threads.iter().position(|t| t.id == was_open.id);
        let found = by_id.or_else(|| self.threads.iter().position(|t| threads_represent_same_contact(t, &was_open)));
        if let Some(index) = found {
            self.selected_thread_index = index;
        }
    }
}
