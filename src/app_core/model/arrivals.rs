//! What happens to an event before the frontend handles it: batches of another account turn are
//! dropped, deleted messages are taken out, and what changed is handed over to be stored.

use std::collections::HashSet;

use super::delivery::Delivery;
use crate::account_manager::AccountStamp;
use crate::app_core::events::GuiEvent;
use crate::app_core::worker::{WorkerCmd, KNOWN_THREADS, VANISH_THREADS, WORKER_TX};
use crate::chat::Thread;
use crate::persist_queue::{PersistBatch, PersistLedger};
use crate::tombstone::{MessageKey, TombstoneRecord, Tombstones};

/// The account turn on screen.
#[derive(Clone, Copy)]
pub struct Turn<'a> {
    pub uin: &'a str,
    pub epoch: u64,
    /// The turn the worker is in now.
    pub worker_epoch: u64,
    /// Another account was asked for and is not there yet.
    pub switching: bool,
    pub signed_in: bool,
}

impl<'a> Turn<'a> {
    pub fn new(uin: &'a str, epoch: u64, switching: bool, signed_in: bool) -> Self {
        Self { uin, epoch, worker_epoch: crate::account_manager::account_epoch(), switching, signed_in }
    }

    fn is(&self, account: &str, epoch: u64) -> bool {
        !self.switching
            && !self.uin.is_empty()
            && self.uin == account
            && self.epoch == epoch
            && self.worker_epoch == epoch
    }
}

/// What to do with an event.
pub enum Admitted {
    Take(GuiEvent),
    /// It belongs to the account on screen while another one is being opened: keep it until that
    /// worked or failed (see [`crate::switch_hold`]).
    Hold(GuiEvent),
    Drop,
}

/// Check `event` against the account turn on screen. A stored or synced list comes out as
/// [`GuiEvent::ThreadsUpdated`]; ask [`Delivery::of`] before that.
pub fn admit(event: GuiEvent, turn: &Turn) -> Admitted {
    if turn.switching
        && batch_owner(&event).is_some_and(|(account, epoch)| {
            crate::switch_hold::holds(account, epoch, turn.uin, turn.epoch, turn.worker_epoch)
        })
    {
        return Admitted::Hold(event);
    }
    match event {
        GuiEvent::StartupThreadsLoaded { account, epoch, threads } => {
            // Asking for a login code starts a new turn, which must not take the stored
            // conversations of the expired account away.
            let stored = !turn.signed_in && !turn.switching && !account.is_empty() && turn.uin == account;
            if stored || turn.is(&account, epoch) {
                Admitted::Take(GuiEvent::ThreadsUpdated { account, epoch, threads })
            } else {
                Admitted::Drop
            }
        }
        GuiEvent::SyncThreadsUpdated { account, epoch, threads } if turn.is(&account, epoch) => {
            Admitted::Take(GuiEvent::ThreadsUpdated { account, epoch, threads })
        }
        event if owner(&event).is_some_and(|(account, epoch)| !turn.is(account, epoch)) => Admitted::Drop,
        event => Admitted::Take(event),
    }
}

/// Account and turn of a batch of conversations.
fn batch_owner(event: &GuiEvent) -> Option<(&str, u64)> {
    match event {
        GuiEvent::StartupThreadsLoaded { account, epoch, .. }
        | GuiEvent::SyncThreadsUpdated { account, epoch, .. }
        | GuiEvent::ThreadsUpdated { account, epoch, .. }
        | GuiEvent::LiveThreadsUpdated { account, epoch, .. }
        | GuiEvent::HistoryThreadsLoaded { account_uin: account, epoch, .. } => Some((account, *epoch)),
        _ => None,
    }
}

/// Account and turn of an event that only counts for them.
fn owner(event: &GuiEvent) -> Option<(&str, u64)> {
    match event {
        GuiEvent::FriendsLoaded { account, epoch, .. }
        | GuiEvent::MuteSnapshotSynced { account, epoch, .. }
        | GuiEvent::PinnedSnapshotSynced { account, epoch, .. }
        | GuiEvent::MuteEventsReceived { account, epoch, .. } => Some((account, *epoch)),
        event => batch_owner(event),
    }
}

/// The conversations of a batch that is about to be merged into the list.
pub fn batch_mut(event: &mut GuiEvent) -> Option<&mut Vec<Thread>> {
    match event {
        GuiEvent::ThreadsUpdated { threads, .. }
        | GuiEvent::LiveThreadsUpdated { threads, .. }
        | GuiEvent::HistoryThreadsLoaded { threads, .. } => Some(threads),
        _ => None,
    }
}

impl Delivery {
    /// How `event`, as the worker sent it, reached the frontend.
    pub fn of(event: &GuiEvent) -> Self {
        match event {
            GuiEvent::StartupThreadsLoaded { .. } => Self { startup: true, ..Self::default() },
            GuiEvent::LiveThreadsUpdated { .. } => Self { live: true, ..Self::default() },
            GuiEvent::HistoryThreadsLoaded { user_initiated, window_edge_ts, .. } => {
                Self { history: true, user_initiated: *user_initiated, window_edge: *window_edge_ts, ..Self::default() }
            }
            _ => Self::default(),
        }
    }
}

/// Fold the live batch `next` into `into` when both are raw `LiveThreadsUpdated` of the same
/// account turn and every conversation of `next` is already listed under its exact id
/// (`listed`), and return `None`. Otherwise `next` is handed back unchanged.
///
/// The id rule keeps a folded pass equal to handling the batches one by one: a batch with a new
/// or aliased conversation would reach the alias and new-thread branches of the merge, whose
/// outcome depends on the ids of the whole batch (`update_ids`), so it is never folded.
pub fn fold_live_batch(into: &mut GuiEvent, next: GuiEvent, listed: impl Fn(&str) -> bool) -> Option<GuiEvent> {
    let GuiEvent::LiveThreadsUpdated { account, epoch, threads } = into else { return Some(next) };
    if !live_batch_is_listed(threads, &listed) {
        return Some(next);
    }
    match next {
        GuiEvent::LiveThreadsUpdated { account: next_account, epoch: next_epoch, threads: more }
            if next_account == *account && next_epoch == *epoch && live_batch_is_listed(&more, &listed) =>
        {
            threads.extend(more);
            None
        }
        other => Some(other),
    }
}

fn live_batch_is_listed(threads: &[Thread], listed: &impl Fn(&str) -> bool) -> bool {
    threads.iter().all(|t| !t.id.is_empty() && t.id != "0" && listed(&t.id))
}

/// Events that merge messages into the list; their handling is timed as `merge`.
pub fn is_thread_merge_event(event: &GuiEvent) -> bool {
    batch_owner(event).is_some()
        || matches!(event, GuiEvent::LocalHistoryLoaded { .. } | GuiEvent::AroundMessageLoaded { .. })
}

/// Events that change loaded messages; each bumps the open conversation's data version.
pub fn changes_message_data(event: &GuiEvent) -> bool {
    is_thread_merge_event(event)
        || matches!(
            event,
            GuiEvent::MessageSent { .. }
                | GuiEvent::AttachmentSent { .. }
                | GuiEvent::StickerSent { .. }
                | GuiEvent::QuoteSent { .. }
                | GuiEvent::SendFailed { .. }
                | GuiEvent::MessageDeleted { .. }
                | GuiEvent::MessageRecalled { .. }
                | GuiEvent::MessagesRehomed { .. }
                | GuiEvent::MessageEdited { .. }
                | GuiEvent::EditFailed { stage: crate::message_edit::EditFailStage::ResendFailed, .. }
                | GuiEvent::MessageTranslated { .. }
                | GuiEvent::MessagePinResult { .. }
                | GuiEvent::Reacted { .. }
                | GuiEvent::ReactionEventsReceived(..)
                | GuiEvent::VanishExpired { .. }
                | GuiEvent::BackupImportFinished { .. }
                | GuiEvent::HistoryImportFinished { .. }
                | GuiEvent::LocalDataWiped
                | GuiEvent::AccountSwitched { .. }
        )
}

/// The delete marks of the account turn on screen (see [`crate::tombstone`]).
#[derive(Default)]
pub struct DeleteMarks {
    turn: Option<(String, u64)>,
    marks: Tombstones,
}

impl DeleteMarks {
    /// Read the marks of `uin` from its database, once per turn.
    pub fn load(&mut self, uin: &str, epoch: u64) {
        if self.turn.as_ref().is_some_and(|(of, at)| of == uin && *at == epoch) {
            return;
        }
        let path = crate::store::db_path_for_account(uin);
        let marks = if uin.is_empty() || !std::path::Path::new(&path).exists() {
            Tombstones::default()
        } else {
            let read = crate::store::MessageStore::open_read_only(&path).and_then(|store| store.tombstones());
            read.unwrap_or_else(|e| {
                crate::logger::log_error("tombstones", &format!("load failed: {e}"));
                Tombstones::default()
            })
        };
        self.set(uin, epoch, marks);
    }

    pub fn set(&mut self, uin: &str, epoch: u64, marks: Tombstones) {
        *self = Self { turn: Some((uin.to_owned(), epoch)), marks };
    }

    /// Read them again before the next use: the database was replaced.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn add_keys(&mut self, keys: &[MessageKey]) {
        for key in keys {
            self.marks.add_key(key);
        }
    }

    /// Drop deleted messages, and closed conversations that `list` does not show, from a batch.
    pub fn drop_deleted(&self, batch: &mut Vec<Thread>, list: &[Thread]) {
        if self.marks.is_empty() {
            return;
        }
        let shown: HashSet<&str> = list.iter().map(|t| t.id.as_str()).collect();
        let dropped = self.marks.filter_batch(batch, |id| shown.contains(id));
        if dropped > 0 {
            crate::logger::log_sync(&format!("tombstones: dropped {dropped} deleted messages from a batch"));
        }
    }

    /// Fold in the marks of a finished delete and drop what they cover from the list. Returns
    /// whether the list lost a message.
    pub fn absorb(&mut self, record: &TombstoneRecord, list: &mut [Thread]) -> bool {
        self.marks.absorb(record);
        let mut changed = false;
        for thread in list.iter_mut().filter(|t| record.thread_ids.contains(&t.id)) {
            let before = thread.messages.len();
            thread.messages.retain(|m| self.marks.admits_message(&thread.id, m));
            if thread.messages.len() != before {
                crate::tombstone::rebuild_preview(thread);
                crate::history_coverage::note_changed(&thread.id);
                changed = true;
            }
        }
        changed
    }
}

/// Keep conversations whose delete is still running out of `batch`: their new messages go into
/// the copy in `deleting`, which comes back if the delete fails.
pub fn hold_deleting<'a>(batch: &mut Vec<Thread>, deleting: impl Iterator<Item = &'a mut Thread>) {
    for held in deleting {
        let id = held.id.clone();
        for thread in batch.extract_if(.., |thread| thread.id == id) {
            crate::thread_delete::fold_incoming(held, thread);
        }
    }
}

/// Queue the conversations in `changed` (all when `None`) with only their messages that changed
/// since the last queued batch; the ledger decides when a batch reconciles everything (first
/// batch of an account turn, then every 200 batches or 10 minutes). The ledger remembers the
/// batch only once the queue took it; otherwise its messages stay dirty.
pub fn save_threads(ledger: &mut PersistLedger, turn: &Turn, list: &mut [Thread], changed: Option<&HashSet<String>>) {
    publish_known_threads(turn, list);
    if turn.switching || !crate::account_manager::is_safe_uin(turn.uin) {
        return;
    }
    if let Some((batch, update)) = ledger.plan_now(turn.uin, turn.epoch, list, changed) {
        if submit_persist_batch(batch) {
            ledger.commit(update);
        }
    }
}

/// Hand a thread write to the worker with its ticket (E7/W5); a batch that never reaches the
/// queue is settled at once so exit and switch do not wait for it.
fn submit_persist_batch(batch: PersistBatch) -> bool {
    let tickets = batch.tickets;
    crate::persist_queue::note_submitted(tickets);
    let queued = WORKER_TX.get().is_some_and(|worker| worker.send(WorkerCmd::PersistThreads(batch)).is_ok());
    if !queued {
        crate::persist_queue::note_settled(tickets);
    }
    queued
}

/// Hand the worker's poll timer the thread ids/names it maps incoming messages onto.
pub fn publish_known_threads(turn: &Turn, list: &[Thread]) {
    if let Ok(mut known) = KNOWN_THREADS.lock() {
        let threads = list.iter().map(|t| (t.id.clone(), t.name.clone(), t.is_group)).collect();
        *known = (turn.uin.to_owned(), turn.epoch, threads);
    }
}

/// Tell the worker which conversations have messages that delete themselves. Called whenever the
/// list was replaced or emptied, so the sweep always watches what is on screen.
pub fn watch_vanishing(turn: &Turn, list: &[Thread]) {
    if let Ok(mut watch) = VANISH_THREADS.lock() {
        let vanishing = list.iter().filter(|t| t.vanish.as_ref().is_some_and(|v| v.enabled()));
        *watch = (turn.uin.to_owned(), turn.epoch, vanishing.map(|t| t.id.clone()).collect());
    }
}

/// The same for one more conversation. It has to be known before the conversation is stored, or
/// the next sweep misses it (#1260).
pub fn watch_new_conversation(account: &AccountStamp, opened: &Thread) {
    if !opened.vanish.as_ref().is_some_and(|v| v.enabled()) {
        return;
    }
    if let Ok(mut watch) = VANISH_THREADS.lock() {
        let (uin, epoch, watched) = &mut *watch;
        if *uin == account.uin && *epoch == account.epoch && !watched.contains(&opened.id) {
            watched.push(opened.id.clone());
        }
    }
}
