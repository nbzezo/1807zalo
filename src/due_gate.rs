//! Lets the worker's 2 s loops skip the database until something can be due.
//!
//! The loops keep their beat and compare wall-clock times, so an item is still on time after the
//! computer slept or its clock was changed.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::account_manager::AccountStamp;

/// The database is looked at this often anyway, for rows written by something else than
/// [`crate::store_writes`] (a restored backup, another process).
pub const RECHECK_SECS: i64 = 60;

static WRITES: AtomicU64 = AtomicU64::new(0);

/// Call after a write that may have added or moved a due time.
pub fn note_write() {
    WRITES.fetch_add(1, Ordering::SeqCst);
}

/// Number of [`note_write`] calls. Read it before the database, so that a write in between is
/// not missed.
pub fn writes() -> u64 {
    WRITES.load(Ordering::SeqCst)
}

/// When one loop has to look into the database again. Starts open.
#[derive(Default)]
pub struct DueGate {
    closed: Option<(AccountStamp, u64, i64)>,
}

impl DueGate {
    /// Also open when the clock was set back past the last look.
    pub fn is_open(&self, account: &AccountStamp, writes: u64, now: i64) -> bool {
        !self.closed.as_ref().is_some_and(|(stamp, seen, until)| {
            stamp == account && *seen == writes && (until - RECHECK_SECS..*until).contains(&now)
        })
    }

    /// Nothing is left that was due at `now`, and `next` is the earliest due time. After an error
    /// leave the gate open instead, to try again at the next beat.
    pub fn close(&mut self, account: AccountStamp, writes: u64, now: i64, next: Option<i64>) {
        let recheck = now + RECHECK_SECS;
        self.closed = Some((account, writes, next.map_or(recheck, |at| at.max(now).min(recheck))));
    }

    pub fn reopen(&mut self) {
        self.closed = None;
    }
}
