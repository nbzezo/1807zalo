//! Loaded messages that an older build put in the wrong group go to their own once the server names
//! it. The rules are in [`crate::message_home`]; storage moves its copy by itself.

use std::collections::{HashMap, HashSet};

use super::threads::ThreadDataState;
use crate::chat::{canonical_group_id, merge_thread_into, ChatMessage, Thread};
use crate::message_home::{is_proof, states_group, Proof, Rehomed};
use crate::message_model::MessageKind;
use crate::tombstone::rebuild_preview;
use crate::unread::compare_ids;

/// A message on its way from one group to another.
pub(super) struct Brought {
    from: String,
    to: String,
    msg_id: String,
    /// It counted as unread in the group it left.
    was_unread: bool,
}

/// What the server said about one message.
struct Named {
    home: String,
    proof: Proof,
    counts_unread: bool,
}

fn is_same_group(a: &str, b: &str) -> bool {
    a == b || canonical_group_id(a) == canonical_group_id(b)
}

fn is_after(message_id: &str, seen: Option<&str>) -> bool {
    seen.is_none_or(|seen| seen.is_empty() || compare_ids(message_id, seen) == Some(std::cmp::Ordering::Greater))
}

fn counts_unread(message: &ChatMessage) -> bool {
    !message.is_outgoing && message.kind != MessageKind::System && message.unread_policy.counts_unread()
}

fn only_shell(group: &str) -> Thread {
    Thread { id: group.to_owned(), is_group: true, ..Thread::default() }
}

/// `group` with nothing but `message`, to be merged into the loaded one.
fn only(group: &str, message: ChatMessage) -> Thread {
    Thread { messages: vec![message], ..only_shell(group) }
}

/// Whether the list may show a message of this id and time as the newest one of `thread`.
fn may_show(thread: &Thread, message_id: &str, ts: i64) -> bool {
    let shown = &thread.presentation;
    shown.last_message_id == message_id || shown.last_message_ts <= ts
}

/// Put `held`, taken out of another group, under the copy of it that came with `update`.
fn lay_under(update: &mut Thread, held: ChatMessage) {
    let (again, others) = std::mem::take(&mut update.messages).into_iter().partition(|m| m.id == held.id);
    let mut joined = only(&update.id, held);
    merge_thread_into(&mut joined, Thread { messages: again, ..only_shell(&update.id) }, false);
    update.messages = others;
    update.messages.append(&mut joined.messages);
    update.messages.sort_by_key(|m| m.ts);
}

/// Take the misplaced messages out of `thread`.
fn take_out(thread: &mut Thread, named: &HashMap<String, Named>) -> Vec<ChatMessage> {
    let id = thread.id.clone();
    let is_wrong = |held: &ChatMessage| {
        named.get(&held.id).is_some_and(|it| !is_same_group(&it.home, &id) && it.proof.is_misplaced(&id, held))
    };
    if !thread.messages.iter().any(is_wrong) {
        return Vec::new();
    }
    let (wrong, right) = std::mem::take(&mut thread.messages).into_iter().partition(is_wrong);
    thread.messages = right;
    wrong
}

impl ThreadDataState {
    /// Take the messages that `updates` prove to belong to one of their groups out of every other
    /// group, and add what the old copy holds to the new one.
    ///
    /// Messages are kept by time, so a conversation that ends before the oldest of them is not
    /// searched. The user was told about each when it came first, so none is announced again. An
    /// empty conversation takes them with the batch, whose messages are history then.
    pub(super) fn bring_home(&mut self, updates: &mut [Thread], touched: &mut HashSet<String>) -> Vec<Brought> {
        let mut named = HashMap::new();
        for update in updates.iter() {
            for message in update.messages.iter().filter(|message| is_proof(update, message)) {
                let (proof, counts_unread) = (Proof::of(message), counts_unread(message));
                named.insert(message.id.clone(), Named { home: update.id.clone(), proof, counts_unread });
            }
        }
        self.drop_stale(updates);
        let oldest = named.values().map(|it| if it.proof.is_recall { 0 } else { it.proof.ts }).min();
        let Some(oldest) = oldest else { return Vec::new() };
        let mut brought = Vec::new();
        let mut carried = Vec::new();
        for update in updates.iter_mut().filter(|update| update.is_group) {
            let wrong = take_out(update, &named);
            if !wrong.is_empty() {
                rebuild_preview(update);
                carried.extend(wrong);
            }
        }
        for thread in self.threads.iter_mut().filter(|thread| thread.is_group) {
            let may_hold = thread.messages.last().is_some_and(|last| last.ts >= oldest);
            let wrong = if may_hold { take_out(thread, &named) } else { Vec::new() };
            let shown = &thread.presentation;
            let in_preview = named.get(&shown.last_message_id).is_some_and(|it| {
                !is_same_group(&it.home, &thread.id)
                    && it.proof.ts == shown.last_message_ts
                    && it.proof.is_outgoing == shown.last_outgoing
                    && !thread.messages.iter().any(|m| m.id == shown.last_message_id)
            });
            let mut gone: Vec<String> = wrong.iter().map(|m| m.id.clone()).collect();
            if gone.is_empty() && !in_preview {
                continue;
            }
            if in_preview && !gone.contains(&shown.last_message_id) {
                gone.push(shown.last_message_id.clone());
            }
            if in_preview || wrong.iter().any(|m| may_show(thread, &m.id, m.ts)) {
                rebuild_preview(thread);
            }
            crate::history_coverage::note_changed(&thread.id);
            touched.insert(thread.id.clone());
            for msg_id in gone {
                let Some(it) = named.get(&msg_id) else { continue };
                let was_unread = it.counts_unread
                    && is_after(&msg_id, thread.unread.last_seen_id.as_deref())
                    && take_one(&mut self.unread_counts, &thread.id);
                let (from, to) = (thread.id.clone(), it.home.clone());
                brought.push(Brought { from, to, msg_id, was_unread });
            }
            carried.extend(wrong);
        }
        for Brought { to, msg_id, .. } in &brought {
            self.moved_home.insert(msg_id.clone(), to.clone());
            self.notified_msg_ids.insert(msg_id.clone());
        }
        for message in carried {
            let Some(home) = named.get(&message.id).map(|it| it.home.clone()) else { continue };
            let loaded = self.threads.iter_mut().find(|t| t.id == home).filter(|t| !t.messages.is_empty());
            if let Some(thread) = loaded {
                crate::history_coverage::note_changed(&home);
                merge_thread_into(thread, only(&home, message), false);
                touched.insert(home);
            } else if let Some(update) = updates.iter_mut().find(|update| update.id == home) {
                lay_under(update, message);
            }
        }
        brought
    }

    /// Drop copies of moved messages that come for the group they left.
    fn drop_stale(&self, updates: &mut [Thread]) {
        if self.moved_home.is_empty() {
            return;
        }
        for update in updates.iter_mut().filter(|update| update.is_group) {
            let id = update.id.clone();
            let before = update.messages.len();
            update.messages.retain(|message| {
                let home = self.moved_home.get(&message.id);
                home.is_none_or(|home| is_same_group(home, &id) || states_group(&id, message))
            });
            if update.messages.len() != before {
                rebuild_preview(update);
            }
        }
    }

    /// Count what was unread in the group it left as unread in its own. Whether a count changed.
    pub(super) fn count_brought(&mut self, brought: Vec<Brought>, reads: impl Fn(&str) -> bool) -> bool {
        let mut changed = false;
        for Brought { from, to, msg_id, was_unread } in brought {
            crate::logger::log_sync(&format!("list: a message went from group {from} to {to}"));
            changed |= was_unread;
            let home = self.threads.iter().find(|thread| thread.id == to);
            let is_unread = home.is_some_and(|home| is_after(&msg_id, home.unread.last_seen_id.as_deref()));
            if was_unread && is_unread && !reads(&to) {
                *self.unread_counts.entry(to).or_insert(0) += 1;
            }
        }
        changed
    }

    /// Storage moved messages to their own group: show them there with what was stored about them,
    /// and no longer in the old one. One that is not loaded there comes from storage when the user
    /// gets to it. Returns the conversations that changed.
    pub fn take_rehomed(&mut self, moved: Vec<Rehomed>) -> HashSet<String> {
        let mut changed = HashSet::new();
        for Rehomed { msg_id, home, left } in moved {
            let is_news = self.moved_home.insert(msg_id.clone(), home.id.clone()).is_none();
            for thread in self.threads.iter_mut().filter(|thread| thread.is_group) {
                if is_same_group(&thread.id, &home.id) {
                    let stored = home.messages.iter().find(|m| m.id == msg_id);
                    let is_loaded = thread.messages.iter().any(|m| m.id == msg_id);
                    if let Some(stored) = stored.filter(|_| is_loaded) {
                        merge_thread_into(thread, only(&thread.id.clone(), stored.clone()), false);
                        changed.insert(thread.id.clone());
                    }
                } else if is_same_group(&thread.id, &left.id) {
                    let held = thread.messages.iter().position(|m| m.id == msg_id);
                    if held.is_some_and(|index| states_group(&thread.id, &thread.messages[index])) {
                        continue;
                    }
                    let held = held.map(|index| thread.messages.remove(index));
                    // One that is not loaded was not counted out by the batch either.
                    let stored = home.messages.iter().find(|m| is_news && m.id == msg_id);
                    if let Some(held) = held.as_ref().or(stored) {
                        if counts_unread(held) && is_after(&msg_id, thread.unread.last_seen_id.as_deref()) {
                            take_one(&mut self.unread_counts, &thread.id);
                        }
                    }
                    let ts = held.as_ref().map_or(0, |held| held.ts);
                    let is_blank = thread.messages.is_empty() && thread.preview.is_empty();
                    if held.is_none() && !is_blank && thread.presentation.last_message_id != msg_id {
                        continue;
                    }
                    changed.insert(thread.id.clone());
                    crate::history_coverage::note_changed(&thread.id);
                    if !is_blank && !may_show(thread, &msg_id, ts) {
                        continue;
                    }
                    rebuild_preview(thread);
                    if thread.messages.is_empty() {
                        thread.preview.clone_from(&left.preview);
                        thread.time.clone_from(&left.time);
                        let (shown, stored) = (&mut thread.presentation, &left.presentation);
                        shown.last_message_ts = stored.last_message_ts;
                        shown.last_message_id.clone_from(&stored.last_message_id);
                        shown.last_sender.clone_from(&stored.last_sender);
                        shown.last_sender_id.clone_from(&stored.last_sender_id);
                        shown.last_outgoing = stored.last_outgoing;
                    }
                }
            }
        }
        if !changed.is_empty() {
            self.thread_list_cache = None;
        }
        changed
    }
}

/// Lower the unread count of a conversation by one. Whether it had one.
fn take_one(counts: &mut HashMap<String, usize>, thread_id: &str) -> bool {
    let Some(count) = counts.get_mut(thread_id).filter(|count| **count > 0) else { return false };
    *count -= 1;
    if *count == 0 {
        counts.remove(thread_id);
    }
    true
}
