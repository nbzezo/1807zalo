//! Saved-account list shown on the login screen and in Settings, loaded off the UI thread.
//!
//! `account_manager::list_saved_accounts` reads and decrypts every stored session file (DPAPI on
//! Windows). The login screen and the Settings account tab called it on every frame. The list is
//! now kept here and reloaded in the background when it is missing, when the shown account
//! changes, after [`SavedAccountsCache::invalidate`] (login, switch, delete), and every
//! [`REFRESH_EVERY`] while it is on screen. A load started before an invalidation is discarded.

use std::time::{Duration, Instant};

/// How old a shown list may get before it is reloaded, to pick up changes made outside this
/// window (another instance, a file copied in).
pub const REFRESH_EVERY: Duration = Duration::from_secs(3);

/// Permission to install one load result; only the newest ticket is accepted, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadTicket(u64);

#[derive(Debug)]
pub struct SavedAccountsCache<T> {
    list: Vec<T>,
    loaded: bool,
    /// Account the list was loaded for (`is_current` depends on it).
    for_uin: String,
    loaded_at: Option<Instant>,
    generation: u64,
    in_flight: Option<(u64, Instant)>,
}

impl<T> Default for SavedAccountsCache<T> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            loaded: false,
            for_uin: String::new(),
            loaded_at: None,
            generation: 0,
            in_flight: None,
        }
    }
}

impl<T> SavedAccountsCache<T> {
    /// Called by each frame that shows the list. Returns a ticket when a background load should
    /// start now; `None` while the list is fresh or a load for it is running.
    pub fn request(&mut self, current_uin: &str, now: Instant) -> Option<LoadTicket> {
        if self.for_uin != current_uin {
            self.for_uin = current_uin.to_owned();
            self.generation += 1;
            self.loaded_at = None;
        }
        if let Some((gen, started)) = self.in_flight {
            if gen == self.generation && now.saturating_duration_since(started) < REFRESH_EVERY {
                return None;
            }
        }
        let fresh = self
            .loaded_at
            .is_some_and(|at| now.saturating_duration_since(at) < REFRESH_EVERY);
        if fresh {
            return None;
        }
        self.in_flight = Some((self.generation, now));
        Some(LoadTicket(self.generation))
    }

    /// [`Self::request`] at the current time.
    pub fn request_now(&mut self, current_uin: &str) -> Option<LoadTicket> {
        self.request(current_uin, Instant::now())
    }

    /// [`Self::install`] at the current time.
    pub fn install_now(&mut self, ticket: LoadTicket, list: Vec<T>) -> bool {
        self.install(ticket, list, Instant::now())
    }

    /// Install a finished load. Returns false (and keeps the shown list) when the ticket is not
    /// the newest one or was already used.
    pub fn install(&mut self, ticket: LoadTicket, list: Vec<T>, now: Instant) -> bool {
        match self.in_flight {
            Some((gen, _)) if gen == ticket.0 && gen == self.generation => {}
            _ => return false,
        }
        self.in_flight = None;
        self.list = list;
        self.loaded = true;
        self.loaded_at = Some(now);
        true
    }

    /// The stored accounts changed: the next frame reloads, and a running load is discarded.
    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.loaded_at = None;
    }

    pub fn list(&self) -> &[T] {
        &self.list
    }

    /// Whether a list was ever installed (an empty list then means "no saved account").
    pub fn loaded(&self) -> bool {
        self.loaded
    }
}
