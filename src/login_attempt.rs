//! Ownership of a sign-in attempt (QR or password).
//!
//! Both login methods authenticate on a private copy of the session and only then publish it.
//! Every new attempt, account switch, logout or data wipe starts a new attempt generation, so
//! an attempt that finishes after it was superseded never installs its session. The check and
//! the installation happen in one critical section of the shared session lock.

use std::sync::atomic::{AtomicU64, Ordering};

/// Proof that a login attempt was started; publishes only while it is still the newest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginTicket(u64);

/// Generation counter shared by every login method, plus the attempt whose session is
/// installed but whose success the GUI may not have shown yet (`0` = none).
#[derive(Debug, Default)]
pub struct LoginAttempts {
    current: AtomicU64,
    installed: AtomicU64,
    /// Successes of attempts up to this one are discarded: the GUI asked for a new QR, which
    /// clears whatever session they installed.
    discard_through: AtomicU64,
}

impl LoginAttempts {
    pub const fn new() -> Self {
        Self { current: AtomicU64::new(0), installed: AtomicU64::new(0), discard_through: AtomicU64::new(0) }
    }

    /// Start a new attempt; every earlier ticket is superseded.
    pub fn begin(&self) -> LoginTicket {
        LoginTicket(self.current.fetch_add(1, Ordering::SeqCst).wrapping_add(1))
    }

    /// Supersede every pending attempt without starting one (switch, logout, wipe).
    pub fn invalidate(&self) {
        self.current.fetch_add(1, Ordering::SeqCst);
    }

    /// Supersede every pending attempt and discard the successes of all of them, even of one
    /// already installed: used when the GUI asks for a new QR, whose request clears the session.
    pub fn invalidate_discarding_installed(&self) {
        let now = self.current.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        self.discard_through.fetch_max(now, Ordering::SeqCst);
    }

    /// True while `ticket` belongs to the newest attempt and nothing invalidated it since.
    pub fn is_current(&self, ticket: LoginTicket) -> bool {
        self.current.load(Ordering::SeqCst) == ticket.0
    }

    /// Forget the installed attempt because the shared session is being cleared or replaced
    /// (logout, a new QR request, switch, expiry, forget). Taking the guard proves the caller
    /// holds the session lock, the same lock under which [`publish_if_current`] sets it.
    pub fn clear_installed<S>(&self, _held: &mut tokio::sync::MutexGuard<'_, S>) {
        self.installed.store(0, Ordering::SeqCst);
    }

    /// True while the shared session is the one `ticket` installed.
    pub fn is_installed(&self, ticket: LoginTicket) -> bool {
        self.installed.load(Ordering::SeqCst) == ticket.0
    }

    /// True when the session `ticket` installed is still installed and no new-QR request
    /// since then asked to discard it.
    pub fn success_applies(&self, ticket: LoginTicket) -> bool {
        self.is_installed(ticket) && ticket.0 > self.discard_through.load(Ordering::SeqCst)
    }
}

/// GUI-side decision for an event tagged with `attempt`, made when it is consumed. A success is
/// delivered iff that attempt's session is still the installed one (even if a newer password
/// attempt has started, so the GUI matches the worker) and no new QR was requested since;
/// progress and failures only while the attempt is current. `None` drops the event.
pub fn consume_tagged<E>(attempts: &LoginAttempts, attempt: LoginTicket, event: E, is_success: bool) -> Option<E> {
    let applies = if is_success { attempts.success_applies(attempt) } else { attempts.is_current(attempt) };
    applies.then_some(event)
}

/// The attempt generation of this process. The GUI invalidates it the moment it asks for a
/// new login, so events already queued for an older attempt are dropped when consumed; the
/// worker starts the new attempt with [`LoginAttempts::begin`].
pub static ATTEMPTS: LoginAttempts = LoginAttempts::new();

/// Install `fresh` into `shared` only if `ticket` is still current, record it as the installed
/// attempt and run `on_install` while the same guard is held (replace poll generations,
/// activate the account). Returns `None`, leaving `shared` untouched, when the attempt was
/// superseded.
pub async fn publish_if_current<S, R>(
    shared: &tokio::sync::Mutex<S>,
    attempts: &LoginAttempts,
    ticket: LoginTicket,
    fresh: S,
    on_install: impl FnOnce(&S) -> R,
) -> Option<R> {
    let mut guard = shared.lock().await;
    if !attempts.is_current(ticket) {
        return None;
    }
    *guard = fresh;
    attempts.installed.store(ticket.0, Ordering::SeqCst);
    Some(on_install(&guard))
}
