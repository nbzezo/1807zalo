//! Long-poll cursor state that belongs to one account generation.
//!
//! An account switch, logout or session expiry swaps in a fresh state instead of waiting for
//! the lock that an in-flight long poll (up to 35 s) holds on the old one. The old poll keeps
//! writing into its orphaned state, and its batch is dropped because the generation it
//! captured is no longer current.

use std::sync::{Arc, RwLock};

use crate::account_manager::AccountStamp;

/// Cursor state of the current account generation, replaceable without awaiting.
pub struct GenerationCell<T> {
    current: RwLock<Arc<tokio::sync::Mutex<T>>>,
}

impl<T> GenerationCell<T> {
    /// Start with `value` as the first generation.
    pub fn new(value: T) -> Self {
        Self {
            current: RwLock::new(Arc::new(tokio::sync::Mutex::new(value))),
        }
    }

    /// The state of the current generation. Never awaits; the guard is not held across await.
    pub fn current(&self) -> Arc<tokio::sync::Mutex<T>> {
        match self.current.read() {
            Ok(g) => Arc::clone(&g),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    /// Start a new generation holding `fresh`. Never awaits, even while a poll holds the old
    /// generation's lock.
    pub fn replace(&self, fresh: T) {
        let next = Arc::new(tokio::sync::Mutex::new(fresh));
        match self.current.write() {
            Ok(mut g) => *g = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }

    /// True while `captured` is still the current generation.
    pub fn is_current(&self, captured: &Arc<tokio::sync::Mutex<T>>) -> bool {
        match self.current.read() {
            Ok(g) => Arc::ptr_eq(&g, captured),
            Err(poisoned) => Arc::ptr_eq(&poisoned.into_inner(), captured),
        }
    }
}

impl<T: Default> Default for GenerationCell<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

/// True when a poll batch fetched with generation `captured` under account `captured_stamp`
/// may still have effects: its generation was not superseded and the account is still active
/// (never while signed out).
/// A pending (uncommitted) switch alone does not drop it, so a failed switch loses nothing.
pub fn batch_applies<T>(
    cell: &GenerationCell<T>,
    captured: &Arc<tokio::sync::Mutex<T>>,
    captured_stamp: &AccountStamp,
    active: &AccountStamp,
) -> bool {
    cell.is_current(captured) && captured_stamp.matches(&active.uin, active.epoch)
}
