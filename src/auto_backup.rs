//! Scheduled encrypted backup of one account to a folder or to Google Drive.
//!
//! The choices, the backup password and the Drive permission live in
//! `accounts/<uin>/auto_backup.json`, sealed by [`crate::session_vault`] so that only this OS user
//! on this machine can read them. The password is kept rather than a key because every backup
//! file derives its own key from it. Old backups are removed only after a new one is complete,
//! and only those made by this installation for this account.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::drive_backup::{until_cancelled, Drive, Grant};
use crate::local_backup::{self, AccountPaths, BackupOptions, BackupSummary, WorkDir};

/// Automatic backups kept per account and installation.
pub const KEEP: usize = 5;
const DAY_SECS: i64 = 24 * 60 * 60;
const RETRY_SECS: i64 = 60 * 60;
const CONFIG_FILE: &str = "auto_backup.json";

/// Serializes read-modify-write of the settings files.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Serde of a secret string that is wiped from memory when dropped.
pub(crate) mod secret {
    use serde::{Deserialize, Deserializer, Serializer};
    use zeroize::Zeroizing;

    pub fn serialize<S: Serializer>(value: &Zeroizing<String>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(value)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Zeroizing<String>, D::Error> {
        String::deserialize(d).map(Zeroizing::new)
    }
}

/// Where automatic backups go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destination {
    #[default]
    Folder,
    Drive,
}

/// How often a backup runs by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Period {
    #[default]
    Daily,
    Weekly,
    Monthly,
    /// Only when the user asks for one.
    Manual,
}

impl Period {
    pub const ALL: [Self; 4] = [Self::Daily, Self::Weekly, Self::Monthly, Self::Manual];

    /// Name shown in the settings.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Daily => "Hằng ngày",
            Self::Weekly => "Hằng tuần",
            Self::Monthly => "Hằng tháng",
            Self::Manual => "Chỉ khi tôi bấm",
        }
    }

    /// Seconds between two runs, `None` when nothing runs by itself. A month is 30 days.
    #[must_use]
    pub fn secs(self) -> Option<i64> {
        match self {
            Self::Daily => Some(DAY_SECS),
            Self::Weekly => Some(7 * DAY_SECS),
            Self::Monthly => Some(30 * DAY_SECS),
            Self::Manual => None,
        }
    }
}

/// One stored backup that can be restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCopy {
    pub source: BackupSource,
    /// Unix seconds.
    pub created_at: i64,
    pub bytes: u64,
    /// Whether this installation made it.
    pub own: bool,
}

/// Where a backup is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupSource {
    File(PathBuf),
    /// File id on Google Drive.
    Drive(String),
}

/// Stored settings of one account.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoBackup {
    pub enabled: bool,
    pub period: Period,
    pub destination: Destination,
    pub folder: Option<PathBuf>,
    pub include_media: bool,
    #[serde(with = "secret")]
    pub password: Zeroizing<String>,
    pub drive: Option<Grant>,
    /// Random mark of this installation on the files it makes.
    pub device: String,
    /// Unix seconds, 0 for never.
    pub last_success: i64,
    pub last_attempt: i64,
    pub last_error: String,
    /// Chat files kept on Google Drive.
    pub files: crate::drive_store::FileStore,
}

/// The settings without their secrets, for the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoBackupView {
    pub enabled: bool,
    pub period: Period,
    pub destination: Destination,
    pub folder: Option<PathBuf>,
    pub include_media: bool,
    pub drive_email: Option<String>,
    pub last_success: i64,
    pub last_error: String,
    /// Without the keys.
    pub files: crate::drive_store::FileStore,
}

impl AutoBackupView {
    /// Whether chat files go to Drive: the store is on, its Google account is connected, and
    /// backups run that carry its key and catalogue.
    #[must_use]
    pub fn keeps_files(&self) -> bool {
        self.enabled && self.files.enabled && self.drive_email.as_ref() == Some(&self.files.account)
    }
}

impl AutoBackup {
    /// The settings without their secrets.
    #[must_use]
    pub fn view(&self) -> AutoBackupView {
        AutoBackupView {
            enabled: self.enabled,
            period: self.period,
            destination: self.destination,
            folder: self.folder.clone(),
            include_media: self.include_media,
            drive_email: self.drive.as_ref().map(|grant| grant.email.clone()),
            last_success: self.last_success,
            last_error: self.last_error.clone(),
            files: self.files.without_keys(),
        }
    }

    /// Whether a run should start at `now`: one period after the last success, and an hour after
    /// a failed try. A clock that went back counts as due.
    #[must_use]
    pub fn is_due(&self, now: i64) -> bool {
        let elapsed = |since: i64, period: i64| since > now || now - since >= period;
        self.enabled
            && self.period.secs().is_some_and(|period| elapsed(self.last_success, period))
            && elapsed(self.last_attempt, RETRY_SECS)
    }

    /// Turn the backup off and forget its password; the Drive connection stays.
    pub fn disable(&mut self) {
        self.enabled = false;
        self.password = Zeroizing::default();
        self.last_error.clear();
    }

    /// Forget the Drive connection, and stop a backup that depends on it.
    pub fn forget_drive(&mut self) {
        self.drive = None;
        if self.destination == Destination::Drive {
            self.disable();
        }
    }
}

fn config_path(accounts_root: &Path, uin: &str) -> Result<PathBuf> {
    if !crate::account_manager::is_safe_uin(uin) {
        bail!("Thiếu mã tài khoản hiện tại");
    }
    Ok(accounts_root.join(uin).join(CONFIG_FILE))
}

/// Settings of `uin`; the defaults when none were saved.
///
/// # Errors
/// Returns an error when the file is damaged or was sealed on another machine.
pub fn load(accounts_root: &Path, uin: &str) -> Result<AutoBackup> {
    let raw = match std::fs::read_to_string(config_path(accounts_root, uin)?) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AutoBackup::default()),
        Err(e) => return Err(e).context("Không đọc được cài đặt tự động sao lưu"),
    };
    let opened = crate::session_vault::open_session_json(&raw)
        .context("Không đọc được cài đặt tự động sao lưu")?;
    serde_json::from_str(&opened.plaintext).context("Không đọc được cài đặt tự động sao lưu")
}

/// Change the settings of `uin` and return them.
///
/// # Errors
/// Returns an error when the settings cannot be read, sealed or written. Unreadable settings are
/// kept; [`remove`] allows a fresh start.
pub fn update(
    accounts_root: &Path,
    uin: &str,
    change: impl FnOnce(&mut AutoBackup),
) -> Result<AutoBackup> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_path(accounts_root, uin)?;
    let mut config = load(accounts_root, uin)?;
    if config.device.is_empty() {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).map_err(|_| anyhow::anyhow!("Không tạo được số ngẫu nhiên"))?;
        config.device = raw.iter().map(|b| format!("{b:02x}")).collect();
    }
    change(&mut config);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let plain = Zeroizing::new(serde_json::to_vec(&config)?);
    crate::data_dir::write_private_atomic(&path, &crate::session_vault::seal_session_json(&plain)?)
        .context("Không lưu được cài đặt tự động sao lưu")?;
    Ok(config)
}

/// Keep backing up daily to the Drive a backup was just restored from, with its password. An
/// installation that already backs up keeps its own settings.
///
/// # Errors
/// Returns the errors of [`update`].
pub fn continue_on_drive(accounts_root: &Path, uin: &str, password: Zeroizing<String>) -> Result<()> {
    update(accounts_root, uin, |c| {
        if !c.enabled && c.drive.is_some() {
            c.enabled = true;
            c.period = Period::Daily;
            c.destination = Destination::Drive;
            c.password = password;
            c.last_error.clear();
        }
    })?;
    Ok(())
}

/// Delete the settings of `uin`, for a local data wipe: a scheduled backup of the emptied account
/// would push the good backups out.
///
/// # Errors
/// Returns the removal error.
pub fn remove(accounts_root: &Path, uin: &str) -> Result<()> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_file(config_path(accounts_root, uin)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn file_prefix(device: &str) -> String {
    format!("1807zalo-auto-{device}-")
}

/// Finished backups that the installation `device` made in `folder`, newest first.
///
/// # Errors
/// Returns an error when the folder cannot be read.
pub fn list_folder(folder: &Path, device: &str) -> Result<Vec<BackupCopy>> {
    let prefix = file_prefix(device);
    let suffix = format!(".{}", local_backup::FILE_EXTENSION);
    let entries = std::fs::read_dir(folder)
        .with_context(|| format!("Không thấy thư mục sao lưu {}", folder.display()))?;
    let mut copies = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|n| n.starts_with(&prefix) && n.ends_with(&suffix));
        let meta = entry.metadata()?;
        if ours && meta.is_file() {
            let modified = meta.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            copies.push(BackupCopy {
                source: BackupSource::File(entry.path()),
                created_at: i64::try_from(modified.as_secs()).unwrap_or(i64::MAX),
                bytes: meta.len(),
                own: true,
            });
        }
    }
    copies.sort_by_key(|copy| std::cmp::Reverse(copy.created_at));
    Ok(copies)
}

/// Remove this installation's automatic backups beyond the newest [`KEEP`], and its unfinished
/// files.
fn prune_folder(folder: &Path, device: &str) -> Result<()> {
    let prefix = file_prefix(device);
    let finished = format!(".{}", local_backup::FILE_EXTENSION);
    let unfinished = format!("{finished}.part");
    let mut names: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        if !name.starts_with(&prefix) || !entry.file_type()?.is_file() {
            continue;
        }
        if name.ends_with(&unfinished) {
            std::fs::remove_file(entry.path())?;
        } else if name.ends_with(&finished) {
            names.push(name);
        }
    }
    names.sort_unstable_by(|a, b| b.cmp(a));
    for name in names.iter().skip(KEEP) {
        std::fs::remove_file(folder.join(name))?;
    }
    Ok(())
}

/// Percentage reporter that only speaks when the number changes.
pub fn percent_progress<'a>(
    label: &'a str,
    progress: &'a dyn Fn(&str),
) -> impl Fn(u64, u64) + 'a {
    let shown = std::cell::Cell::new(None);
    move |done, total| {
        let percent = done.saturating_mul(100).checked_div(total).unwrap_or(0);
        if shown.replace(Some(percent)) != Some(percent) {
            progress(&format!("{label} {percent}%"));
        }
    }
}

/// Fraction written by [`percent_progress`] at the end of a progress line.
#[must_use]
pub fn progress_fraction(line: &str) -> Option<f32> {
    let percent: f32 = line.strip_suffix('%')?.rsplit(' ').next()?.parse().ok()?;
    Some((percent / 100.0).min(1.0))
}

/// One automatic backup of `uin`.
pub struct Run<'a> {
    pub paths: &'a AccountPaths,
    pub uin: &'a str,
    /// PBKDF2 iterations ([`local_backup::KDF_ITERATIONS`] outside tests).
    pub iterations: u32,
    /// Drives the transfer to Google Drive.
    pub runtime: &'a tokio::runtime::Handle,
    pub cancelled: &'a AtomicBool,
    pub progress: &'a dyn Fn(&str),
}

impl Run<'_> {
    /// Make the backup with the saved settings, record how it went and remove old ones. A run
    /// stopped by the user or an account switch is not recorded as a failure.
    /// `connect` opens the Drive when it is the destination. Blocking.
    ///
    /// # Errors
    /// Returns a Vietnamese error when nothing is set up, the destination is missing, or the
    /// backup or its transfer fails. Older backups are untouched then.
    pub fn start(&self, connect: impl FnOnce(&Grant) -> Result<Drive>) -> Result<BackupSummary> {
        let root = &self.paths.accounts_root;
        let config = load(root, self.uin)?;
        if !config.enabled {
            bail!("Chưa thiết lập sao lưu");
        }
        let now = crate::login::unix_now();
        update(root, self.uin, |c| c.last_attempt = now)?;
        let result = match config.destination {
            Destination::Folder => self.to_folder(&config),
            Destination::Drive => self.to_drive(&config, connect),
        };
        let stopped = self.cancelled.load(Ordering::SeqCst);
        let recorded = update_existing(root, self.uin, |c| match &result {
            Ok(_) => {
                c.last_success = now;
                c.last_error.clear();
            }
            Err(_) if stopped => {}
            Err(e) => c.last_error = local_backup::user_message(e),
        });
        if let Err(e) = recorded {
            crate::logger::log_error("auto_backup::run", &format!("result not recorded: {e:#}"));
        }
        result
    }

    fn create_in(&self, dir: &Path, config: &AutoBackup) -> Result<BackupSummary> {
        let name = format!(
            "{}{}.{}",
            file_prefix(&config.device),
            chrono::Local::now().format("%Y%m%d-%H%M%S"),
            local_backup::FILE_EXTENSION
        );
        local_backup::create(
            self.paths,
            self.uin,
            &dir.join(name),
            &config.password,
            BackupOptions { include_media: config.include_media, iterations: self.iterations },
            self.cancelled,
            self.progress,
        )
    }

    fn to_folder(&self, config: &AutoBackup) -> Result<BackupSummary> {
        let folder = config.folder.as_deref().context("Chưa chọn thư mục sao lưu")?;
        if !folder.is_dir() {
            bail!("Không thấy thư mục sao lưu {}", folder.display());
        }
        let done = self.create_in(folder, config)?;
        log_prune(prune_folder(folder, &config.device));
        Ok(done)
    }

    fn to_drive(
        &self,
        config: &AutoBackup,
        connect: impl FnOnce(&Grant) -> Result<Drive>,
    ) -> Result<BackupSummary> {
        let grant = config.drive.as_ref().context("Chưa kết nối Google Drive")?;
        let drive = connect(grant)?;
        let work = WorkDir::transfer(self.paths, self.uin)?;
        let mut done = self.create_in(work.path(), config)?;
        let sent = percent_progress("Đang tải lên Google Drive…", self.progress);
        self.runtime.block_on(until_cancelled(
            self.cancelled,
            drive.upload(&done.path, self.uin, &config.device, &sent),
        ))?;
        log_prune(self.runtime.block_on(until_cancelled(self.cancelled, async {
            for old in drive.list(self.uin, Some(&config.device)).await?.iter().skip(KEEP) {
                drive.delete(&old.id).await?;
            }
            Ok(())
        })));
        done.path = PathBuf::from("Google Drive");
        Ok(done)
    }
}

fn log_prune(outcome: Result<()>) {
    if let Err(e) = outcome {
        crate::logger::log_error("auto_backup::prune", &format!("{e:#}"));
    }
}

/// [`update`] that does not bring back settings deleted meanwhile.
fn update_existing(root: &Path, uin: &str, change: impl FnOnce(&mut AutoBackup)) -> Result<()> {
    if config_path(root, uin)?.is_file() {
        update(root, uin, change)?;
    }
    Ok(())
}
