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
        Self { uin, epoch, full: true, threads, order }
    }

    /// Only the threads that changed, with the order of the whole list.
    pub fn changed(uin: String, epoch: u64, threads: Vec<Thread>, order: Vec<String>) -> Self {
        Self { uin, epoch, full: false, threads, order }
    }

    pub fn same_account(&self, other: &Self) -> bool {
        self.uin == other.uin && self.epoch == other.epoch
    }

    /// Fold a later batch of the same account into this one; the later copy of a thread wins.
    pub fn absorb(&mut self, later: Self) {
        if later.full {
            *self = later;
            return;
        }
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
}

/// Write a batch: messages to SQLite, then the thread list when it is complete.
///
/// # Errors
/// Returns an error for an unsafe UIN or when SQLite fails.
pub fn write(batch: PersistBatch, cache: &mut SummaryCache) -> anyhow::Result<usize> {
    if !crate::account_manager::is_safe_uin(&batch.uin) {
        anyhow::bail!("từ chối lưu dữ liệu khi thiếu UIN hợp lệ");
    }
    let PersistBatch { uin, epoch, full, threads, order } = batch;
    crate::chat::with_account_storage_lock(|| {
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
