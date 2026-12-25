//! The application lock: when it closes, and the passcode entry that opens it.

use crate::app_lock::{is_idle_expired, should_lock_on_startup, AppLockConfig, VerifyOutcome, SLEEP_JUMP_THRESHOLD_SECS};
use crate::ui_core::passcode::format_verify_error;

/// Least time the frontend's clock must fall behind the wall clock to call it sleep.
const SLEEP_CLOCK_GAP: f64 = 30.0;

/// Times are seconds on the clock of the frontend, unless named `unix`. Not `Debug`: it holds the passcode being typed.
pub struct LockModel {
    pub config: AppLockConfig,
    /// The stored configuration could not be read, so no passcode can open the lock.
    pub corrupted: bool,
    pub locked: bool,
    pub input: String,
    pub error: Option<String>,
    /// Put the keyboard focus on the passcode field.
    pub focus_requested: bool,
    pub confirm_forgot: bool,
    last_activity: f64,
    last_tick: f64,
    last_tick_unix: i64,
}

impl LockModel {
    pub fn new(config: AppLockConfig, locked: bool, corrupted: bool, now_unix: i64) -> Self {
        Self {
            config,
            corrupted,
            locked,
            input: String::new(),
            error: None,
            focus_requested: locked,
            confirm_forgot: false,
            last_activity: 0.0,
            last_tick: 0.0,
            last_tick_unix: now_unix,
        }
    }

    /// The stored lock as the app starts. It starts closed when it is set up, or cannot be read,
    /// and there is an account to protect.
    pub fn load(has_saved_accounts: bool, now_unix: i64) -> Self {
        let stored = AppLockConfig::load_default();
        let (locked, corrupted) = should_lock_on_startup(&stored, has_saved_accounts);
        Self::new(stored.ok().flatten().unwrap_or_default(), locked, corrupted, now_unix)
    }

    /// Whether the lock may close: it is set up, and there is an account to protect.
    pub fn may_close(&self, has_saved_accounts: bool) -> bool {
        !self.locked && self.config.enabled && has_saved_accounts
    }

    pub fn close(&mut self) {
        self.locked = true;
        self.input.clear();
        self.error = None;
        self.confirm_forgot = false;
        self.focus_requested = true;
    }

    pub fn note_activity(&mut self, now: f64) {
        self.last_activity = now;
    }

    /// Whether nobody used the app for the time set.
    pub fn idle_expired(&self, now: f64, in_call: bool) -> bool {
        !self.locked
            && self.config.enabled
            && is_idle_expired(self.last_activity, now, self.config.idle_timeout_secs, in_call)
    }

    /// Follow the clocks. Returns whether the lock is due, after sleep or a long idle time.
    pub fn tick(&mut self, now: f64, now_unix: i64, in_call: bool) -> bool {
        let wall = now_unix.saturating_sub(self.last_tick_unix);
        let gap = wall as f64 - (now - self.last_tick).max(0.0);
        self.last_tick = now;
        self.last_tick_unix = now_unix;
        let slept = wall >= SLEEP_JUMP_THRESHOLD_SECS && gap >= SLEEP_CLOCK_GAP;
        let after_sleep = !self.locked && self.config.enabled && self.config.lock_on_sleep && slept;
        after_sleep || self.idle_expired(now, in_call)
    }

    /// Try `candidate` and keep the count of wrong ones on disk. Returns whether the lock opened.
    /// Never writes over a configuration that could not be read: the next start would be unlocked.
    pub fn submit(&mut self, candidate: &str, now: f64, now_unix: i64) -> bool {
        if self.corrupted {
            self.input.clear();
            return false;
        }
        let outcome = self.config.verify_attempt(candidate, now_unix);
        let _ = persist(&self.config);
        self.settle(outcome, now)
    }

    /// Take over the answer to a passcode. Returns whether the lock opened.
    pub fn settle(&mut self, outcome: VerifyOutcome, now: f64) -> bool {
        self.input.clear();
        let open = outcome == VerifyOutcome::Unlocked;
        self.locked = !open;
        self.focus_requested = !open;
        self.error = (!open).then(|| format_verify_error(outcome));
        if open {
            self.corrupted = false;
            self.confirm_forgot = false;
            self.last_activity = now;
        }
        open
    }

    /// Whether previews and names are hidden because the app is locked.
    pub fn masks_notifications(&self) -> bool {
        self.locked && self.config.hide_notifications_when_locked
    }

    /// Start over without a lock, after every account signed out because the passcode was forgotten.
    pub fn forget(&mut self, now: f64, now_unix: i64) {
        *self = Self::new(AppLockConfig::default(), false, false, now_unix);
        self.last_activity = now;
        self.last_tick = now;
    }
}

/// Write `app_lock.json` atomically and log a failure to do so.
pub fn persist(config: &AppLockConfig) -> Result<(), String> {
    config.save_default().map_err(|err| {
        let text = err.to_string();
        crate::logger::log_error("app_lock", &text);
        text
    })
}
