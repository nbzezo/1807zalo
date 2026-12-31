//! Thread persistence in batches: the UI sends only the threads that changed.
//!
//! Copying every thread on each incoming message cost tens of milliseconds on the UI thread
//! with a few hundred conversations. A batch now carries the changed threads plus the list
//! order; the writer keeps the summaries of the rest for the thread-list file.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::chat::{ChatMessage, Thread};

/// Threads to write for one account.
#[derive(Debug, Clone, Default)]
pub struct PersistBatch {
    pub uin: String,
    pub epoch: u64,
    /// `true` when `threads` is the whole list, so no earlier state is needed.
    pub full: bool,
    pub threads: Vec<Thread>,
    /// IDs of every thread in list order; the thread-list file follows it.
    pub order: Vec<String>,
    /// How many submissions this batch stands for (1, more once later ones were absorbed).
    pub tickets: u64,
}

/// Write submissions handed to the queue, and those settled (written, skipped or failed).
static SUBMITTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SETTLED: (std::sync::Mutex<u64>, std::sync::Condvar) =
    (std::sync::Mutex::new(0), std::sync::Condvar::new());

/// Count `n` submissions about to be queued.
pub fn note_submitted(n: u64) {
    SUBMITTED.fetch_add(n, std::sync::atomic::Ordering::SeqCst);
}

/// Count `n` submissions as done with, whatever their outcome.
pub fn note_settled(n: u64) {
    let (lock, cvar) = &SETTLED;
    let mut settled = lock.lock().unwrap_or_else(|e| e.into_inner());
    *settled = settled.saturating_add(n);
    cvar.notify_all();
}

/// Whether the last write of messages failed, so that some are only in RAM.
static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Note how the last write of messages went.
pub fn note_failing(failing: bool) {
    FAILING.store(failing, std::sync::atomic::Ordering::SeqCst);
}

/// Whether messages could not be written and are still only in RAM.
pub fn is_failing() -> bool {
    FAILING.load(std::sync::atomic::Ordering::SeqCst)
}

/// Shown when the database of the account is damaged.
pub const DAMAGED_TEXT: &str = "Tệp lịch sử trên máy bị hỏng nên tin mới chưa lưu được. Hãy khôi phục từ một bản sao lưu trong Cài đặt.";

/// What to tell the user about a failed write of messages.
pub fn failure_text(error: &anyhow::Error) -> &'static str {
    use rusqlite::ErrorCode;
    let code = error.chain().find_map(|e| e.downcast_ref::<rusqlite::Error>()).and_then(rusqlite::Error::sqlite_error_code);
    match code {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => DAMAGED_TEXT,
        Some(ErrorCode::DiskFull) => "Ổ đĩa đã đầy nên tin mới chưa lưu được trên máy. Hãy giải phóng dung lượng, ứng dụng sẽ tự thử lại.",
        Some(ErrorCode::ReadOnly | ErrorCode::PermissionDenied | ErrorCode::CannotOpen) => {
            "Không ghi được vào thư mục dữ liệu nên tin mới chưa lưu được trên máy. Hãy kiểm tra quyền ghi, ứng dụng sẽ tự thử lại."
        }
        _ => "Chưa lưu được tin mới trên máy. Ứng dụng sẽ tự thử lại.",
    }
}

/// Submissions done with so far; a change means stored messages may have changed.
pub fn settled() -> u64 {
    *SETTLED.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wait until every submission made before this call is settled, then write the staged thread
/// list, both within one `timeout` (the exit and the account switch only go on with a bounded
/// wait). The list write starts even when the batches ran out of time and then finishes in the
/// background. True when both are done.
pub fn wait_settled(timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    let target = SUBMITTED.load(std::sync::atomic::Ordering::SeqCst);
    let (lock, cvar) = &SETTLED;
    let settled = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (settled, _) = cvar
        .wait_timeout_while(settled, timeout, |done| *done < target)
        .unwrap_or_else(|e| e.into_inner());
    let done = *settled >= target;
    drop(settled);
    let flushed = flush_thread_list_within(deadline.saturating_duration_since(std::time::Instant::now()));
    done && flushed
}

/// [`flush_thread_list`] on a helper thread, waiting at most `timeout` for it: the caller may be
/// the GUI thread at exit, which must not open SQLite or block on the storage lock. False when the
/// write failed or did not finish in time (it then still completes in the background).
fn flush_thread_list_within(timeout: std::time::Duration) -> bool {
    if list_slot().staged.is_none() {
        return true;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("thread-list-flush".into())
        .spawn(move || {
            let _ = tx.send(flush_thread_list());
        });
    if spawned.is_err() {
        crate::logger::log_sync("thread list: could not start the flush thread");
        return false;
    }
    rx.recv_timeout(timeout).unwrap_or(false)
}

fn is_listed(id: &str) -> bool {
    !id.trim().is_empty() && id.trim() != "0"
}

/// IDs of `threads` in list order, as the thread-list file keeps them.
pub fn list_order(threads: &[Thread]) -> Vec<String> {
    threads
        .iter()
        .filter(|t| is_listed(&t.id))
        .map(|t| t.id.clone())
        .collect()
}

impl PersistBatch {
    /// Every thread of the account.
    pub fn full(uin: String, epoch: u64, threads: Vec<Thread>) -> Self {
        let order = list_order(&threads);
        Self { uin, epoch, full: true, threads, order, tickets: 1 }
    }

    /// Only the threads that changed, with the order of the whole list.
    pub fn changed(uin: String, epoch: u64, threads: Vec<Thread>, order: Vec<String>) -> Self {
        Self { uin, epoch, full: false, threads, order, tickets: 1 }
    }

    pub fn same_account(&self, other: &Self) -> bool {
        self.uin == other.uin && self.epoch == other.epoch
    }

    /// Fold a later batch of the same account into this one. Each thread takes the later copy's
    /// fields and keeps the messages of both copies, the later copy of a message winning: batches
    /// carry only their dirty messages (P2), so replacing a thread or the whole list would drop
    /// the earlier batch's changes. Merging gives the rows writing them one after the other would.
    /// After a whole-list batch, threads only the earlier batch had come first, so when two ids
    /// are stored as one thread the later copy is still written last.
    pub fn absorb(&mut self, later: Self) {
        self.tickets = self.tickets.saturating_add(later.tickets);
        let Self { full, threads, order, .. } = later;
        let mut earlier: Vec<Option<Thread>> = std::mem::take(&mut self.threads).into_iter().map(Some).collect();
        let mut at: HashMap<String, usize> = HashMap::with_capacity(earlier.len());
        for (i, t) in earlier.iter().enumerate() {
            if let Some(t) = t {
                at.entry(t.id.clone()).or_insert(i);
            }
        }
        let mut merged = Vec::with_capacity(earlier.len() + threads.len());
        let mut appended = Vec::new();
        for thread in threads {
            let before = at.get(&thread.id).and_then(|&i| earlier.get_mut(i)).and_then(Option::take);
            let thread = match before {
                Some(before) => merge_thread(before, thread),
                None => thread,
            };
            if full {
                merged.push(thread);
            } else if let Some(slot) = at.get(&thread.id).and_then(|&i| earlier.get_mut(i)) {
                *slot = Some(thread);
            } else {
                appended.push(thread);
            }
        }
        if full {
            let mut threads: Vec<Thread> = earlier.into_iter().flatten().collect();
            threads.append(&mut merged);
            merged = threads;
            self.full = true;
        } else {
            merged.extend(earlier.into_iter().flatten());
            merged.extend(appended);
        }
        self.threads = merged;
        self.order = order;
    }
}

/// Batches between two reconciling writes (every message of every thread).
pub const RECONCILE_EVERY_BATCHES: u32 = 200;
/// Longest time between two reconciling writes.
pub const RECONCILE_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

/// Key of a message in a thread: its stored `msg_id`, as [`crate::store::persist_threads`] picks it.
fn message_key(thread_id: &str, m: &ChatMessage) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let id = m.storage_message_id();
    if id.is_empty() {
        format!("{thread_id}_{}", m.ts).hash(&mut hasher);
    } else {
        id.hash(&mut hasher);
    }
    hasher.finish()
}

/// Feeds serialized bytes straight into a hasher, without building the JSON string.
struct HashWriter<'a>(&'a mut std::collections::hash_map::DefaultHasher);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Hash the serde form of a nested value (enums, wire metadata, cards). `false` when it cannot
/// be serialized.
fn hash_serialized<T: serde::Serialize>(hasher: &mut std::collections::hash_map::DefaultHasher, value: &T) -> bool {
    serde_json::to_writer(HashWriter(hasher), value).is_ok()
}

/// Fingerprint of every serialized field of `m`, a superset of what `StoredMessage::from`
/// reads. Plain fields are hashed directly and nested ones through serde only when present,
/// which costs less than copying the message. The destructuring names every field, so a new
/// field does not compile until it is added here. `None` when a nested value cannot be
/// serialized; such a message is always sent.
fn message_print(m: &ChatMessage) -> Option<u64> {
    let ChatMessage {
        kind,
        wire_ref,
        unread_policy,
        delivery,
        id,
        sender,
        stored_sender_id: _,
        text,
        time,
        is_outgoing,
        ts,
        sticker_id,
        sticker_cate_id,
        sticker_type,
        reply_to_id,
        reply_to_sender,
        reply_to_text,
        reply_to_thumb,
        reactions,
        reaction_summaries,
        reaction_snapshot,
        reaction_authoritative_snapshot,
        reaction_snapshot_fresh: _,
        reaction_snapshot_provenance,
        reaction_versions,
        client_message_id,
        is_pinned,
        board_topic_id,
        is_starred,
        link_url,
        link_title,
        link_desc,
        link_thumb,
        photo_original_url,
        link_src,
        contact_uid,
        location,
        oa_card,
        history_source,
        backup_media_ref,
        backup_local_id,
        resolved_mention_uids,
        media_group,
        media_size,
        translation: _,
        edited,
    } = m;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (id, sender, text, time, is_outgoing, ts, edited).hash(&mut h);
    (sticker_id, sticker_cate_id, sticker_type).hash(&mut h);
    (reply_to_id, reply_to_sender, reply_to_text, reply_to_thumb).hash(&mut h);
    (reactions, reaction_snapshot, reaction_authoritative_snapshot).hash(&mut h);
    (client_message_id, is_pinned, board_topic_id, is_starred).hash(&mut h);
    (link_url, link_title, link_desc, link_thumb, photo_original_url, link_src, contact_uid).hash(&mut h);
    (backup_media_ref, backup_local_id, resolved_mention_uids, media_size).hash(&mut h);
    let mut ok = hash_serialized(&mut h, kind) && hash_serialized(&mut h, delivery);
    let policy_set = *unread_policy != crate::message_model::UnreadPolicy::default();
    let provenance_set = *reaction_snapshot_provenance != crate::reactions::ReactionSnapshotProvenance::default();
    (policy_set, provenance_set).hash(&mut h);
    if policy_set {
        ok &= hash_serialized(&mut h, unread_policy);
    }
    if provenance_set {
        ok &= hash_serialized(&mut h, reaction_snapshot_provenance);
    }
    if *wire_ref != crate::message_model::WireMessageRef::default() {
        ok &= hash_serialized(&mut h, wire_ref);
    }
    reaction_summaries.len().hash(&mut h);
    if !reaction_summaries.is_empty() {
        ok &= hash_serialized(&mut h, reaction_summaries);
    }
    reaction_versions.len().hash(&mut h);
    if !reaction_versions.is_empty() {
        ok &= hash_serialized(&mut h, reaction_versions);
    }
    (location.is_some(), oa_card.is_some(), history_source.is_some(), media_group.is_some()).hash(&mut h);
    if let Some(v) = location {
        ok &= hash_serialized(&mut h, v);
    }
    if let Some(v) = oa_card {
        ok &= hash_serialized(&mut h, v);
    }
    if let Some(v) = history_source {
        ok &= hash_serialized(&mut h, v);
    }
    if let Some(v) = media_group {
        ok &= hash_serialized(&mut h, v);
    }
    ok.then(|| h.finish())
}

/// Fingerprint of the thread fields that change how its messages are stored.
fn context_print(t: &Thread) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&t.id, t.is_group, &t.name).hash(&mut hasher);
    hasher.finish()
}

/// Hasher for keys that are already hashes (message keys): passes the value through.
#[derive(Debug, Default, Clone, Copy)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = self.0.rotate_left(8) ^ u64::from(*b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

/// Message key → fingerprint, without hashing the keys a second time.
type PrintMap = HashMap<u64, u64, std::hash::BuildHasherDefault<KeyHasher>>;

/// What was last queued for one thread.
#[derive(Debug, Default, Clone)]
struct ThreadPrints {
    context: u64,
    messages: PrintMap,
}

/// What the GUI last queued for each message of each thread of one account turn, so a batch
/// carries only the messages that changed since (P2). Every [`RECONCILE_EVERY_BATCHES`] batches,
/// after [`RECONCILE_EVERY`], and first for each `(uin, epoch)`, a batch carries everything.
#[derive(Debug, Default)]
pub struct PersistLedger {
    account: Option<(String, u64)>,
    threads: HashMap<String, ThreadPrints>,
    batches_since_reconcile: u32,
    last_reconcile: Option<std::time::Instant>,
}

/// Fingerprints to remember once a planned batch is queued ([`PersistLedger::commit`]).
#[derive(Debug)]
pub struct LedgerUpdate {
    account: (String, u64),
    reconcile: bool,
    whole_list: bool,
    threads: Vec<(String, ThreadPrints)>,
    at: std::time::Instant,
}

impl LedgerUpdate {
    /// Whether the planned batch carries every message of every thread.
    pub fn reconcile(&self) -> bool {
        self.reconcile
    }
}

impl PersistLedger {
    /// Fingerprint `t` against what was last queued: the thread's new fingerprints and, per
    /// message, whether it goes into the batch: changed, new, or the newest of the thread (the
    /// thread-list summary and the stored `last_ts` read it). Copies of one message key all go, in list
    /// order, so the last copy wins as in a full write.
    fn scan(&self, t: &Thread) -> (ThreadPrints, Vec<bool>) {
        let context = context_print(t);
        let before = self.threads.get(&t.id).filter(|p| p.context == context);
        let mut messages = PrintMap::with_capacity_and_hasher(t.messages.len(), Default::default());
        let mut send = vec![false; t.messages.len()];
        let mut shared_keys = false;
        for (i, m) in t.messages.iter().enumerate() {
            if !crate::store::is_persisted_message(m) {
                continue;
            }
            let key = message_key(&t.id, m);
            match message_print(m) {
                Some(print) => {
                    send[i] = before.and_then(|b| b.messages.get(&key)) != Some(&print);
                    shared_keys |= messages.insert(key, print).is_some();
                }
                None => send[i] = true,
            }
        }
        if shared_keys {
            let mut seen: HashMap<u64, usize> = HashMap::new();
            for (i, m) in t.messages.iter().enumerate().filter(|(_, m)| crate::store::is_persisted_message(m)) {
                if let Some(earlier) = seen.insert(message_key(&t.id, m), i) {
                    send[earlier] = true;
                    send[i] = true;
                }
            }
        }
        let newest = t
            .messages
            .iter()
            .enumerate()
            .max_by_key(|(_, m)| crate::clock::normalize_ts_ms(m.ts))
            .map(|(i, _)| i);
        let latest = t.messages.iter().enumerate().max_by_key(|(_, m)| m.ts).map(|(i, _)| i);
        for i in newest.into_iter().chain(latest) {
            if let Some(slot) = send.get_mut(i) {
                *slot = true;
            }
        }
        (ThreadPrints { context, messages }, send)
    }

    /// [`Self::plan`] at the current time.
    pub fn plan_now(
        &self,
        uin: &str,
        epoch: u64,
        threads: &mut [Thread],
        changed: Option<&HashSet<String>>,
    ) -> Option<(PersistBatch, LedgerUpdate)> {
        self.plan(uin, epoch, threads, changed, std::time::Instant::now())
    }

    /// Plan the batch for `threads`: only the threads in `changed`, or the whole list when it is
    /// `None`. `None` back when there is nothing to send.
    pub fn plan(
        &self,
        uin: &str,
        epoch: u64,
        threads: &mut [Thread],
        changed: Option<&HashSet<String>>,
        now: std::time::Instant,
    ) -> Option<(PersistBatch, LedgerUpdate)> {
        if changed.is_some_and(HashSet::is_empty) {
            return None;
        }
        let account = (uin.to_string(), epoch);
        let reconcile = self.account.as_ref() != Some(&account)
            || self.batches_since_reconcile >= RECONCILE_EVERY_BATCHES
            || self
                .last_reconcile
                .is_none_or(|at| now.saturating_duration_since(at) >= RECONCILE_EVERY);
        let mut prints = Vec::new();
        let batch = if reconcile {
            for t in threads.iter() {
                prints.push((t.id.clone(), self.scan(t).0));
            }
            PersistBatch::full(uin.to_string(), epoch, threads.to_vec())
        } else {
            let mut out = Vec::new();
            for t in threads.iter_mut() {
                if changed.is_some_and(|ids| !ids.contains(&t.id)) {
                    continue;
                }
                let (fresh, send) = self.scan(t);
                let mut copy = crate::chat::without_messages(t);
                copy.messages = t
                    .messages
                    .iter()
                    .zip(&send)
                    .filter(|(_, send)| **send)
                    .map(|(m, _)| m.clone())
                    .collect();
                out.push(copy);
                prints.push((t.id.clone(), fresh));
            }
            match changed {
                None => PersistBatch::full(uin.to_string(), epoch, out),
                Some(_) => PersistBatch::changed(uin.to_string(), epoch, out, list_order(threads)),
            }
        };
        let update = LedgerUpdate {
            account,
            reconcile,
            whole_list: changed.is_none(),
            threads: prints,
            at: now,
        };
        Some((batch, update))
    }

    /// Remember the fingerprints of a planned batch once the queue took it. A whole-list batch
    /// also forgets threads gone from the list, so one coming back is written again.
    pub fn commit(&mut self, update: LedgerUpdate) {
        let LedgerUpdate { account, reconcile, whole_list, threads, at } = update;
        if reconcile || self.account.as_ref() != Some(&account) {
            self.account = Some(account);
            self.threads.clear();
            self.batches_since_reconcile = 0;
            self.last_reconcile = Some(at);
        } else {
            self.batches_since_reconcile = self.batches_since_reconcile.saturating_add(1);
            if whole_list {
                let listed: HashSet<&str> = threads.iter().map(|(id, _)| id.as_str()).collect();
                self.threads.retain(|id, _| listed.contains(id.as_str()));
            }
        }
        for (id, prints) in threads {
            self.threads.insert(id, prints);
        }
    }

    /// Forget everything (any account reset: switch, wipe, logout); the next batch reconciles.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Forget one thread (its history cleared or the conversation deleted), so every message it
    /// holds again is written again.
    pub fn forget_thread(&mut self, thread_id: &str) {
        self.threads.remove(thread_id);
    }
}

/// `later`'s copy of a thread over `earlier`'s: later fields, every message of both, the later
/// copy of a message winning (the same rows as writing the two one after the other).
fn merge_thread(earlier: Thread, mut later: Thread) -> Thread {
    let newer: HashSet<u64> = later.messages.iter().map(|m| message_key(&later.id, m)).collect();
    let mut messages: Vec<ChatMessage> = earlier
        .messages
        .into_iter()
        .filter(|m| !newer.contains(&message_key(&earlier.id, m)))
        .collect();
    messages.append(&mut later.messages);
    later.messages = messages;
    later
}

/// Failed writes of a kept batch before it is dropped; the next reconciling write (at most
/// [`RECONCILE_EVERY`] later) sends its messages again from RAM.
pub const RETRY_LIMIT: u32 = 3;

/// A batch whose write failed, kept by the writer and written again with the next batch of the
/// same account turn and local-data generation, so its dirty messages are not lost.
#[derive(Debug, Default)]
pub struct RetryQueue {
    kept: Option<PersistBatch>,
    generation: u64,
    failures: u32,
}

impl RetryQueue {
    /// The batch to write now: `batch` folded over a kept batch of the same account turn and
    /// `generation` (bumped when local data is wiped). Any other kept batch is dropped.
    pub fn merge(&mut self, batch: PersistBatch, generation: u64) -> PersistBatch {
        match self.kept.take() {
            Some(mut kept) if kept.same_account(&batch) && self.generation == generation => {
                kept.absorb(batch);
                kept
            }
            _ => {
                self.failures = 0;
                batch
            }
        }
    }

    /// Keep a batch whose write failed. Its submissions were settled already. After
    /// [`RETRY_LIMIT`] failures in a row it is dropped, so a batch that can never be written
    /// does not hold back every later one.
    pub fn keep(&mut self, mut batch: PersistBatch, generation: u64) {
        batch.tickets = 0;
        self.failures = self.failures.saturating_add(1);
        if self.failures >= RETRY_LIMIT {
            crate::logger::log_error("persist_threads", "dropped a batch that failed to write repeatedly");
            self.kept = None;
            self.failures = 0;
            return;
        }
        self.generation = generation;
        self.kept = Some(batch);
    }

    /// Note a successful write: the failure count starts over.
    pub fn written(&mut self) {
        self.failures = 0;
    }

    /// Drop one thread from the kept batch: its conversation was cleared or deleted.
    pub fn forget_thread(&mut self, thread_id: &str) {
        if let Some(kept) = self.kept.as_mut() {
            kept.threads.retain(|t| t.id != thread_id);
        }
    }

    /// The batch kept for the next write, if any.
    pub fn kept(&self) -> Option<&PersistBatch> {
        self.kept.as_ref()
    }
}

/// Summaries of every thread of the account, kept between batches by the writer.
/// (`peek` reads the list for an order without changing the cache.)
#[derive(Debug, Default)]
pub struct SummaryCache {
    account: Option<(String, u64)>,
    rows: HashMap<String, Thread>,
    rehomed: Vec<crate::message_home::Rehomed>,
}

impl SummaryCache {
    /// The messages that the writes since the last call moved to their own group.
    pub fn take_rehomed(&mut self) -> Vec<crate::message_home::Rehomed> {
        std::mem::take(&mut self.rehomed)
    }

    /// Take in a batch's threads. Returns the thread list in `order` once every thread in it is
    /// known; until a full batch arrives for the account the list is incomplete and not written.
    pub fn update(
        &mut self,
        uin: &str,
        epoch: u64,
        full: bool,
        threads: Vec<Thread>,
        order: &[String],
    ) -> Option<Vec<Thread>> {
        let account = Some((uin.to_string(), epoch));
        if full || self.account != account {
            self.rows.clear();
            self.account = account;
        }
        for thread in threads.into_iter().filter(|t| is_listed(&t.id)) {
            self.rows.insert(thread.id.clone(), crate::chat::thread_summary(thread));
        }
        let listed: HashSet<&str> = order.iter().map(String::as_str).collect();
        self.rows.retain(|id, _| listed.contains(id.as_str()));
        order.iter().map(|id| self.rows.get(id).cloned()).collect()
    }

    /// The thread list in `order` from the cached summaries, without changing the cache; `None`
    /// for another account or while any listed thread is unknown.
    pub fn peek(&self, uin: &str, epoch: u64, order: &[String]) -> Option<Vec<Thread>> {
        if self.account != Some((uin.to_string(), epoch)) {
            return None;
        }
        order.iter().map(|id| self.rows.get(id).cloned()).collect()
    }
}

/// Whether the activation `(uin, epoch)` is the active one, read inside the account storage
/// lock by every queued write so a superseded turn never writes after a newer one (A2).
pub fn turn_is_active(uin: &str, epoch: u64) -> bool {
    crate::turn::stamp_is_active(
        &crate::account_manager::AccountStamp::new(uin, epoch),
        &crate::account_manager::active_stamp(),
    )
}

/// Write a batch: messages to SQLite, then stage the thread list when it is complete (it reaches
/// the file within [`THREAD_LIST_FLUSH_EVERY`]).
///
/// # Errors
/// Returns an error for an unsafe UIN or when SQLite fails.
pub fn write(batch: PersistBatch, cache: &mut SummaryCache) -> anyhow::Result<usize> {
    write_from(&mut Some(batch), cache)
}

/// [`write`] the batch in `slot`. It is taken out once written, or when it can never be
/// (unsafe UIN, superseded account turn); on an SQLite error it stays in `slot`, so the writer
/// can keep it for the next write ([`RetryQueue::keep`]).
///
/// # Errors
/// Returns an error for an unsafe UIN or when SQLite fails.
pub fn write_from(slot: &mut Option<PersistBatch>, cache: &mut SummaryCache) -> anyhow::Result<usize> {
    let Some((uin, epoch)) = slot.as_ref().map(|b| (b.uin.clone(), b.epoch)) else {
        return Ok(0);
    };
    if !crate::account_manager::is_safe_uin(&uin) {
        *slot = None;
        anyhow::bail!("từ chối lưu dữ liệu khi thiếu UIN hợp lệ");
    }
    let generation = list_generation(&uin);
    crate::chat::with_account_storage_lock(|| {
        if !turn_is_active(&uin, epoch) {
            *slot = None;
            crate::logger::log_sync("persist: dropped a batch of a superseded account turn");
            return Ok(0);
        }
        let db_path = crate::store::db_path_for_account(&uin);
        let mut store = crate::store::MessageStore::open(&db_path)?;
        store.ensure_storage_owner(&uin)?;
        let written = match slot.as_ref() {
            Some(batch) => crate::store::persist_threads(&mut store, &batch.threads)?,
            None => 0,
        };
        cache.rehomed.extend(store.take_rehomed());
        if let Some(PersistBatch { full, threads, order, .. }) = slot.take() {
            if let Some(list) = cache.update(&uin, epoch, full, threads, &order) {
                stage_thread_list(&uin, epoch, list, generation);
            }
        }
        Ok(written)
    })
}

/// Delete one conversation's local data for the account that asked, in queue order.
#[derive(Debug, Clone)]
pub struct DeleteJob {
    pub origin: crate::account_manager::AccountStamp,
    /// Matches the GUI's pending delete.
    pub op_id: u64,
    pub thread_id: String,
    pub is_group: bool,
    /// IDs of every remaining thread in list order; the thread-list file follows it.
    pub order: Vec<String>,
    /// Messages the GUI held for the conversation; storage marks them deleted too.
    pub held: crate::tombstone::HeldMessages,
}

/// Why a conversation's local history is cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearKind {
    /// The user cleared the chat history; the conversation stays in the list.
    History,
    /// The user left the group; the conversation is gone from the list.
    LeftGroup,
}

/// Clear one conversation's local messages (the scope of
/// [`crate::store::MessageStore::delete_thread_marked`]) for the account that asked, in queue order.
#[derive(Debug, Clone)]
pub struct ClearJob {
    pub origin: crate::account_manager::AccountStamp,
    /// Matches the GUI's pending clear.
    pub op_id: u64,
    pub thread_id: String,
    pub kind: ClearKind,
    pub is_group: bool,
    /// Messages the GUI held for the conversation; storage marks them deleted too.
    pub held: crate::tombstone::HeldMessages,
}

impl ClearJob {
    /// Whether the conversation stays hidden while it has no message (left group).
    pub fn hides_when_empty(&self) -> bool {
        self.kind == ClearKind::LeftGroup
    }
}

/// One item of the thread-persistence queue. Jobs run in the order they were queued, so a
/// batch queued before a delete is written before the delete removes it.
#[derive(Debug, Clone)]
pub enum PersistJob {
    Write(PersistBatch),
    Delete(DeleteJob),
    Clear(ClearJob),
}

/// Run queued jobs in order, starting with `first` and continuing while `next` has more.
/// Consecutive write batches of one account are merged; a delete first flushes the batch held
/// before it, so nothing queued earlier is written after the delete.
pub fn drain(
    first: PersistJob,
    mut next: impl FnMut() -> Option<PersistJob>,
    mut run: impl FnMut(PersistJob),
) {
    let mut held: Option<PersistBatch> = None;
    let mut job = Some(first);
    while let Some(current) = job.take().or_else(&mut next) {
        match current {
            PersistJob::Write(batch) => match held.as_mut() {
                Some(h) if h.same_account(&batch) => h.absorb(batch),
                _ => {
                    if let Some(h) = held.replace(batch) {
                        run(PersistJob::Write(h));
                    }
                }
            },
            delete @ (PersistJob::Delete(_) | PersistJob::Clear(_)) => {
                if let Some(h) = held.take() {
                    run(PersistJob::Write(h));
                }
                run(delete);
            }
        }
    }
    if let Some(h) = held {
        run(PersistJob::Write(h));
    }
}

/// The writer thread's loop: take jobs from `rx` and [`drain`] them through `run`, waking up when
/// the staged thread list is due and writing it between jobs once due, so a backlog that never
/// empties does not hold it back. When `rx` is
/// closed the staged list is written and the loop ends.
pub fn serve(rx: &std::sync::mpsc::Receiver<PersistJob>, mut run: impl FnMut(PersistJob)) {
    loop {
        let first = match thread_list_flush_in() {
            Some(left) => match rx.recv_timeout(left) {
                Ok(job) => job,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    flush_due_thread_list();
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(job) => job,
                Err(_) => break,
            },
        };
        drain(
            first,
            || {
                flush_due_thread_list();
                rx.try_recv().ok()
            },
            &mut run,
        );
    }
    flush_thread_list();
}

/// Apply one job's SQLite part to `store`.
///
/// # Errors
/// Returns the SQLite error; a failed delete leaves the conversation intact.
pub fn apply_to_store(store: &mut crate::store::MessageStore, job: &PersistJob) -> anyhow::Result<()> {
    match job {
        PersistJob::Write(batch) => crate::store::persist_threads(store, &batch.threads).map(|_| ()),
        PersistJob::Delete(job) => store
            .delete_conversation_data_marked(&job.origin.uin, &job.thread_id, job.is_group, &job.held, || Ok(()))
            .map(|_| ()),
        PersistJob::Clear(job) => store
            .delete_thread_marked(&job.thread_id, job.is_group, job.hides_when_empty(), &job.held)
            .map(|_| ()),
    }
}

/// Clear a conversation's local messages for the account of `job` and write its delete marks.
/// Store jobs queued earlier are drained first so none of them writes the messages back
/// afterwards. Returns the marks written.
///
/// # Errors
/// Returns an error for an unsafe UIN, when queued store jobs do not drain, or when SQLite fails;
/// nothing is then deleted.
pub fn clear(job: &ClearJob) -> anyhow::Result<crate::tombstone::TombstoneRecord> {
    let uin = &job.origin.uin;
    if !crate::account_manager::is_safe_uin(uin) {
        anyhow::bail!("từ chối xoá dữ liệu khi thiếu UIN hợp lệ");
    }
    if !crate::store_jobs::shared().flush(std::time::Duration::from_secs(5)) {
        anyhow::bail!("các thao tác lưu trước đó chưa xong");
    }
    crate::chat::with_account_storage_lock(|| {
        if !turn_is_active(uin, job.origin.epoch) {
            anyhow::bail!("tài khoản đã đổi");
        }
        let mut store = crate::store::MessageStore::open(&crate::store::db_path_for_account(uin))?;
        store.ensure_storage_owner(uin)?;
        store.delete_thread_marked(&job.thread_id, job.is_group, job.hides_when_empty(), &job.held)
    })
}

/// Delete a conversation with its related data, then (only after the commit) remove its
/// registered bridge cache files under `root`, the data directory.
///
/// # Errors
/// Returns the SQLite or `before_commit` error. SQLite is then unchanged and no bridge cache file
/// is touched; a thread-list file that `before_commit` already wrote stays written (the GUI puts
/// the conversation back and rewrites the list).
pub fn delete_and_clean(
    store: &mut crate::store::MessageStore,
    root: &std::path::Path,
    account_id: &str,
    thread_id: &str,
    is_group: bool,
    before_commit: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<crate::store::ConversationDeleteReport> {
    delete_and_clean_marked(store, root, account_id, thread_id, is_group, &crate::tombstone::HeldMessages::default(), before_commit)
}

/// [`delete_and_clean`] that also marks the `held` messages the GUI had.
///
/// # Errors
/// As [`delete_and_clean`].
pub fn delete_and_clean_marked(
    store: &mut crate::store::MessageStore,
    root: &std::path::Path,
    account_id: &str,
    thread_id: &str,
    is_group: bool,
    held: &crate::tombstone::HeldMessages,
    before_commit: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<crate::store::ConversationDeleteReport> {
    let report = store.delete_conversation_data_marked(account_id, thread_id, is_group, held, before_commit)?;
    crate::tg_bridge::remove_account_cache_files(root, account_id, thread_id, is_group, &report.bridge_paths);
    Ok(report)
}

/// Delete a conversation's local data with its related data, then rewrite the thread list
/// without it. Store jobs queued earlier (drafts, edit history) are drained first so none of
/// them writes the conversation back afterwards. Returns how many scheduled messages were
/// cancelled and the delete marks written.
///
/// # Errors
/// Returns an error for an unsafe UIN, when queued store jobs do not drain, or when SQLite fails.
/// The SQLite rows are then unchanged; the thread-list file is written before the commit, so a
/// failing commit can leave it without the conversation until the GUI's restore rewrites it.
pub fn delete(job: &DeleteJob, cache: &mut SummaryCache) -> anyhow::Result<(usize, crate::tombstone::TombstoneRecord)> {
    let uin = &job.origin.uin;
    if !crate::account_manager::is_safe_uin(uin) {
        anyhow::bail!("từ chối xoá dữ liệu khi thiếu UIN hợp lệ");
    }
    if !crate::store_jobs::shared().flush(std::time::Duration::from_secs(5)) {
        anyhow::bail!("các thao tác lưu trước đó chưa xong");
    }
    let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    crate::chat::with_account_storage_lock(|| {
        if !turn_is_active(uin, job.origin.epoch) {
            anyhow::bail!("tài khoản đã đổi");
        }
        let db_path = crate::store::db_path_for_account(uin);
        let mut store = crate::store::MessageStore::open(&db_path)?;
        store.ensure_storage_owner(uin)?;
        let list = match cache.peek(uin, job.origin.epoch, &job.order) {
            Some(list) => list,
            None => {
                let mut stored = crate::chat::load_threads_cache_for(uin);
                stored.retain(|t| t.id != job.thread_id);
                stored
            }
        };
        let closed = store.closed_thread_ids()?;
        let list = crate::thread_delete::storable(&list, &closed);
        let report = delete_and_clean_marked(&mut store, &root, uin, &job.thread_id, job.is_group, &job.held, || {
            drop_thread_list_for(uin);
            write_thread_list(uin, &list)
        })?;
        cache.update(uin, job.origin.epoch, false, Vec::new(), &job.order);
        Ok((report.cancelled_scheduled, report.tombstone))
    })
}

/// Write the account's thread-list file. It runs before the delete commits, so a failure rolls
/// the delete back and a stale file can never outlive the data it lists.
fn write_thread_list(uin: &str, list: &[Thread]) -> anyhow::Result<()> {
    let text = serde_json::to_string(list)?;
    let path = crate::account_manager::threads_snapshot_path(uin);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::data_dir::write_private_atomic(&path, text.as_bytes())
}


/// How long a staged thread list may wait before the writer puts it in the file (D5): every
/// batch used to rewrite the whole file; now one write covers the batches of this window.
pub const THREAD_LIST_FLUSH_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// A thread list whose SQLite batch committed, waiting to be written to the account's file.
struct StagedList {
    uin: String,
    epoch: u64,
    list: Vec<Thread>,
    due: std::time::Instant,
}

/// The staged list, how many times each account's local data was wiped (a list staged across a
/// wipe of its account is refused), and whether the last write failed (so a lasting failure is
/// logged once, not every few seconds).
struct ListSlot {
    staged: Option<StagedList>,
    wipes: Vec<(String, u64)>,
    failing: bool,
}

impl ListSlot {
    fn generation(&self, uin: &str) -> u64 {
        self.wipes.iter().find(|(u, _)| u == uin).map_or(0, |(_, n)| *n)
    }
}

static LIST_SLOT: std::sync::Mutex<ListSlot> =
    std::sync::Mutex::new(ListSlot { staged: None, wipes: Vec::new(), failing: false });

fn list_slot() -> std::sync::MutexGuard<'static, ListSlot> {
    LIST_SLOT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The wipe generation of `uin`, read by [`write_from`] before its SQLite write.
fn list_generation(uin: &str) -> u64 {
    list_slot().generation(uin)
}

/// Stage `list` for `(uin, epoch)` after its batch committed; the caller holds the account
/// storage lock. A list staged before a wipe of generation `generation` is refused; a list of
/// another account turn is written (or dropped when superseded) first; the due time of the
/// account's earlier list is kept, so a steady stream of batches still writes every window.
fn stage_thread_list(uin: &str, epoch: u64, list: Vec<Thread>, generation: u64) {
    let earlier = {
        let mut slot = list_slot();
        if slot.generation(uin) != generation {
            drop(slot);
            crate::logger::log_sync("thread list: dropped a list staged before a local data wipe");
            return;
        }
        match slot.staged.take() {
            Some(old) if old.uin == uin && old.epoch == epoch => {
                slot.staged = Some(StagedList { uin: uin.to_string(), epoch, list, due: old.due });
                None
            }
            other => {
                let due = std::time::Instant::now() + THREAD_LIST_FLUSH_EVERY;
                slot.staged = Some(StagedList { uin: uin.to_string(), epoch, list, due });
                other
            }
        }
    };
    if let Some(old) = earlier {
        write_staged(old);
    }
}

/// Write one staged list to its file; the caller holds the account storage lock. The list of a
/// turn superseded by a newer turn of the **same** account is dropped (A2): that turn may already
/// have read or written the file. After a switch to another account, a sign-out or an expiry the
/// list still goes to its own account's file, as the batch would have before P10. A failed write
/// is logged and the list kept for the next window, unless a newer one was staged meanwhile.
/// Returns whether nothing is left to retry.
fn write_staged(staged: StagedList) -> bool {
    let active = crate::account_manager::active_stamp();
    if active.uin == staged.uin && !turn_is_active(&staged.uin, staged.epoch) {
        crate::logger::log_sync("thread list: dropped the list of a superseded account turn");
        return true;
    }
    match crate::chat::write_thread_list_file(&staged.uin, &staged.list) {
        Ok(()) => {
            list_slot().failing = false;
            true
        }
        Err(e) => {
            let mut slot = list_slot();
            log_list_write_failure(&e, !slot.failing);
            slot.failing = true;
            if slot.staged.is_none() {
                let due = std::time::Instant::now() + THREAD_LIST_FLUSH_EVERY;
                slot.staged = Some(StagedList { due, ..staged });
            }
            false
        }
    }
}

/// Log a failed thread-list write by I/O error kind only: the path carries the account number.
pub fn log_list_write_failure(e: &anyhow::Error, to_file: bool) {
    let kind = e
        .chain()
        .find_map(|c| c.downcast_ref::<std::io::Error>())
        .map_or_else(|| "not an I/O error".to_string(), |io| format!("{:?}", io.kind()));
    let line = format!("thread list: could not write the thread-list file ({kind})");
    crate::logger::log_error("persist::thread_list", &line);
    if to_file {
        crate::logger::log_sync(&line);
    }
}

/// Time left until the staged thread list is due; `None` when nothing is staged. The writer
/// waits for its next job at most this long.
pub fn thread_list_flush_in() -> Option<std::time::Duration> {
    let now = std::time::Instant::now();
    list_slot().staged.as_ref().map(|s| s.due.saturating_duration_since(now))
}

/// Write the staged thread list if it is due at `now`. Returns whether a list was written.
pub fn flush_due_thread_list_at(now: std::time::Instant) -> bool {
    crate::chat::with_account_storage_lock(|| {
        let due = {
            let mut slot = list_slot();
            match slot.staged.as_ref() {
                Some(s) if s.due <= now => slot.staged.take(),
                _ => None,
            }
        };
        due.is_some_and(write_staged)
    })
}

/// [`flush_due_thread_list_at`] the current time.
pub fn flush_due_thread_list() -> bool {
    flush_due_thread_list_at(std::time::Instant::now())
}

/// Write the staged thread list now, due or not (account switch, exit). Returns false when the
/// write failed and the list is kept.
pub fn flush_thread_list() -> bool {
    crate::chat::with_account_storage_lock(|| {
        let staged = list_slot().staged.take();
        staged.is_none_or(write_staged)
    })
}

/// Write the staged list of `uin` now, so a reader of its file sees the latest list.
pub fn flush_thread_list_for(uin: &str) -> bool {
    crate::chat::with_account_storage_lock(|| {
        let staged = {
            let mut slot = list_slot();
            match slot.staged.as_ref() {
                Some(s) if s.uin == uin => slot.staged.take(),
                _ => None,
            }
        };
        staged.is_none_or(write_staged)
    })
}

/// Drop the staged list of `uin`: a newer list for it is being written directly (as before, the
/// later write wins) or by a delete.
pub fn drop_thread_list_for(uin: &str) {
    let mut slot = list_slot();
    if slot.staged.as_ref().is_some_and(|s| s.uin == uin) {
        slot.staged = None;
    }
}

/// Drop the staged list of `uin` and refuse lists of its batches that started before this call
/// (local data wipe of that account), so its wiped file is not written back. Another account's
/// staged list is kept.
pub fn discard_thread_list(uin: &str) {
    crate::chat::with_account_storage_lock(|| {
        let mut slot = list_slot();
        if slot.staged.as_ref().is_some_and(|s| s.uin == uin) {
            slot.staged = None;
        }
        match slot.wipes.iter_mut().find(|(u, _)| u == uin) {
            Some((_, n)) => *n = n.wrapping_add(1),
            None => slot.wipes.push((uin.to_string(), 1)),
        }
    });
}
