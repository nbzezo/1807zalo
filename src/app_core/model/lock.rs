//! The application lock: when it closes, and the passcode entry that opens it.

use zeroize::Zeroizing;

use crate::app_lock::{
    is_idle_expired, should_lock_on_startup, AppLockConfig, ChangePasscodeOutcome, PasscodeMode, VerifyOutcome,
    SLEEP_JUMP_THRESHOLD_SECS,
};
use crate::ui_core::passcode::{
    change_readiness_hint, disable_readiness_hint, format_verify_error, setup_readiness_hint, validate_change_submit,
    validate_disable_submit, validate_setup_submit,
};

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

/// What a form of the lock does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockTask {
    Enable,
    Change,
    Disable,
}

/// What is typed to set, change or take away the passcode. Not `Debug`: it holds passcodes.
pub struct LockForm {
    pub task: LockTask,
    /// Kind of the new passcode.
    pub mode: PasscodeMode,
    pub current: Zeroizing<String>,
    pub new: Zeroizing<String>,
    pub confirm: Zeroizing<String>,
    pub error: Option<String>,
}

impl LockForm {
    pub fn new(task: LockTask, mode: PasscodeMode) -> Self {
        let empty = Zeroizing::default;
        Self { task, mode, current: empty(), new: empty(), confirm: empty(), error: None }
    }

    /// Ask for a passcode of another kind.
    pub fn set_mode(&mut self, mode: PasscodeMode) {
        self.mode = mode;
        self.new.clear();
        self.confirm.clear();
        self.error = None;
    }

    /// What is still missing, or `None` once the form can be sent.
    pub fn missing(&self, config: &AppLockConfig) -> Option<&'static str> {
        match self.task {
            LockTask::Enable => setup_readiness_hint(self.mode, &self.new, &self.confirm),
            LockTask::Change => {
                change_readiness_hint(config.mode, &self.current, self.mode, &self.new, &self.confirm)
            }
            LockTask::Disable => disable_readiness_hint(config.mode, &self.current),
        }
    }

    /// Send the form. Returns what the user is told, or keeps the reason in `error` and returns
    /// the place of the field to correct, counted from the top.
    pub fn submit(
        &mut self,
        lock: &mut LockModel,
        options: &AppLockConfig,
        now_unix: i64,
    ) -> Result<&'static str, Option<u8>> {
        let done = match self.task {
            LockTask::Enable => self.enable(lock, options),
            LockTask::Change => self.change(lock, now_unix),
            LockTask::Disable => self.disable(lock, now_unix),
        };
        done.map_err(|(step, text)| {
            self.error = Some(text);
            step
        })
    }

    fn enable(&mut self, lock: &mut LockModel, options: &AppLockConfig) -> Result<&'static str, (Option<u8>, String)> {
        validate_setup_submit(self.mode, &self.new, &self.confirm).map_err(refused)?;
        let config = AppLockConfig::create_enabled(self.mode, &self.new);
        let mut config = config.map_err(|err| (None, format!("Không thể tạo mã khoá: {err}")))?;
        config.lock_on_sleep = options.lock_on_sleep;
        config.idle_timeout_secs = options.idle_timeout_secs;
        config.hide_notifications_when_locked = options.hide_notifications_when_locked;
        persist(&config).map_err(not_stored)?;
        lock.config = config;
        lock.corrupted = false;
        Ok("Đã bật khoá bảo mật ứng dụng")
    }

    fn change(&mut self, lock: &mut LockModel, now_unix: i64) -> Result<&'static str, (Option<u8>, String)> {
        let old_mode = lock.config.mode;
        validate_change_submit(old_mode, &self.current, self.mode, &self.new, &self.confirm).map_err(refused)?;
        let mut config = lock.config.clone();
        match config.change_passcode(&self.current, self.mode, &self.new, now_unix) {
            Ok(ChangePasscodeOutcome::Changed) => {
                persist(&config).map_err(not_stored)?;
                lock.config = config;
                Ok("Đã đổi mã khoá ứng dụng")
            }
            Ok(ChangePasscodeOutcome::InvalidNew(text)) => Err((Some(1), text.to_owned())),
            Ok(ChangePasscodeOutcome::VerifyFailed(outcome)) => Err(self.wrong(lock, config, outcome)),
            Err(err) => Err((None, format!("Không thể đổi mã khoá: {err}"))),
        }
    }

    fn disable(&mut self, lock: &mut LockModel, now_unix: i64) -> Result<&'static str, (Option<u8>, String)> {
        validate_disable_submit(lock.config.mode, &self.current).map_err(|text| (Some(0), text.to_owned()))?;
        let mut config = lock.config.clone();
        match config.verify_attempt(&self.current, now_unix) {
            VerifyOutcome::Unlocked => {
                AppLockConfig::remove_default().map_err(|err| {
                    crate::logger::log_error("app_lock", &err.to_string());
                    (Some(0), format!("Không thể xoá app_lock.json: {err}"))
                })?;
                lock.config = AppLockConfig::default();
                lock.corrupted = false;
                Ok("Đã tắt khoá bảo mật")
            }
            outcome => Err(self.wrong(lock, config, outcome)),
        }
    }

    /// The current passcode was wrong: keep the count of wrong ones and ask for it again.
    fn wrong(&mut self, lock: &mut LockModel, config: AppLockConfig, outcome: VerifyOutcome) -> (Option<u8>, String) {
        lock.config = config;
        let _ = persist(&lock.config);
        self.current.clear();
        (Some(0), format_verify_error(outcome))
    }
}

fn refused((step, text): (u8, &'static str)) -> (Option<u8>, String) {
    (Some(step), text.to_owned())
}

fn not_stored(err: String) -> (Option<u8>, String) {
    (None, format!("Không thể lưu app_lock.json: {err}"))
}

/// Write `app_lock.json` atomically and log a failure to do so.
pub fn persist(config: &AppLockConfig) -> Result<(), String> {
    config.save_default().map_err(|err| {
        let text = err.to_string();
        crate::logger::log_error("app_lock", &text);
        text
    })
}
