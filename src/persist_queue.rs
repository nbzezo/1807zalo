//! Thread persistence in batches: the UI sends only the threads that changed.
//!
//! Copying every thread on each incoming message cost tens of milliseconds on the UI thread
//! with a few hundred conversations. A batch now carries the changed threads plus the list
//! order; the writer keeps the summaries of the rest for the thread-list file.

use std::collections::{HashMap, HashSet};

use crate::chat::Thread;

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

/// Wait until every submission made before this call is settled, at most `timeout`.
/// True when they all are (the exit and the account switch only go on with a bounded wait).
pub fn wait_settled(timeout: std::time::Duration) -> bool {
    let target = SUBMITTED.load(std::sync::atomic::Ordering::SeqCst);
    let (lock, cvar) = &SETTLED;
    let settled = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (settled, _) = cvar
        .wait_timeout_while(settled, timeout, |done| *done < target)
        .unwrap_or_else(|e| e.into_inner());
    *settled >= target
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

    /// Fold a later batch of the same account into this one; the later copy of a thread wins.
    pub fn absorb(&mut self, later: Self) {
        let tickets = self.tickets.saturating_add(later.tickets);
        if later.full {
            *self = later;
            self.tickets = tickets;
            return;
        }
        self.tickets = tickets;
        for thread in later.threads {
            match self.threads.iter_mut().find(|t| t.id == thread.id) {
                Some(slot) => *slot = thread,
                None => self.threads.push(thread),
            }
        }
        self.order = later.order;
    }
}

/// Summaries of every thread of the account, kept between batches by the writer.
/// (`peek` reads the list for an order without changing the cache.)
#[derive(Debug, Default)]
pub struct SummaryCache {
    account: Option<(String, u64)>,
    rows: HashMap<String, Thread>,
}

impl SummaryCache {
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

/// Write a batch: messages to SQLite, then the thread list when it is complete.
///
/// # Errors
/// Returns an error for an unsafe UIN or when SQLite fails.
pub fn write(batch: PersistBatch, cache: &mut SummaryCache) -> anyhow::Result<usize> {
    if !crate::account_manager::is_safe_uin(&batch.uin) {
        anyhow::bail!("từ chối lưu dữ liệu khi thiếu UIN hợp lệ");
    }
    let PersistBatch { uin, epoch, full, threads, order, .. } = batch;
    crate::chat::with_account_storage_lock(|| {
        if !turn_is_active(&uin, epoch) {
            crate::logger::log_sync("persist: dropped a batch of a superseded account turn");
            return Ok(0);
        }
        let db_path = crate::store::db_path_for_account(&uin);
        let mut store = crate::store::MessageStore::open(&db_path)?;
        store.ensure_storage_owner(&uin)?;
        let written = crate::store::persist_threads(&mut store, &threads)?;
        if let Some(list) = cache.update(&uin, epoch, full, threads, &order) {
            crate::chat::write_threads_cache_for(&uin, &list);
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
/// [`crate::store::MessageStore::delete_thread`]) for the account that asked, in queue order.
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
        let list: Vec<Thread> = list.into_iter().filter(|t| !closed.contains(&t.id)).collect();
        let report = delete_and_clean_marked(&mut store, &root, uin, &job.thread_id, job.is_group, &job.held, || write_thread_list(uin, &list))?;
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
