//! Multi-account management for 1807zalo.
//!
//! Stores isolated account sessions, thread caches, and history databases in `accounts/<uin>.*`.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountProfile {
    pub uin: String,
    /// Human-readable label: profile name, else phone number, else a generic label.
    /// Never the raw account id.
    pub display_name: String,
    /// Phone number of the account, empty when unknown.
    pub phone: String,
    pub avatar: Option<String>,
    pub last_active_ts: i64,
    pub is_current: bool,
}

impl AccountProfile {
    /// Secondary line under the label: the phone number when it adds information,
    /// otherwise the account id.
    pub fn subtitle(&self) -> String {
        if !self.phone.is_empty() && self.phone != self.display_name {
            self.phone.clone()
        } else {
            format!("ID: {}", self.uin)
        }
    }
}

/// Label shown for an account that has neither a profile name nor a phone number.
const UNNAMED_ACCOUNT_LABEL: &str = "Tài khoản Zalo";

/// Pick the label of a saved account: profile name, else phone number, else a generic
/// label. A name that merely repeats the account id counts as missing.
fn account_label(uin: &str, display_name: &str, phone: &str) -> String {
    let name = display_name.trim();
    if !name.is_empty() && name != uin {
        return name.to_string();
    }
    let phone = phone.trim();
    if !phone.is_empty() {
        return phone.to_string();
    }
    UNNAMED_ACCOUNT_LABEL.to_string()
}

pub fn accounts_dir() -> PathBuf {
    PathBuf::from("accounts")
}

/// Return the accounts directory inside `data_dir`.
fn accounts_dir_in(data_dir: &Path) -> PathBuf {
    data_dir.join("accounts")
}

/// Return the isolated session snapshot file path (`<data_dir>/accounts/<uin>.json`).
fn session_snapshot_path_in(data_dir: &Path, uin: &str) -> PathBuf {
    accounts_dir_in(data_dir).join(format!("{uin}.json"))
}

/// Return the isolated threads snapshot file path (`<data_dir>/accounts/<uin>_threads.json`).
fn threads_snapshot_path_in(data_dir: &Path, uin: &str) -> PathBuf {
    accounts_dir_in(data_dir).join(format!("{uin}_threads.json"))
}

/// Copy the live `session.json` under `data_dir` over the snapshot of `uin` without taking
/// [`CREDENTIAL_WIPE_LOCK`]; callers must already hold it.
fn refresh_session_snapshot_unlocked(data_dir: &Path, uin: &str) -> Result<bool> {
    if !is_safe_uin(uin) {
        return Ok(false);
    }
    let live = data_dir.join("session.json");
    let snapshot = session_snapshot_path_in(data_dir, uin);
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(live_ts) = modified(&live) else {
        return Ok(false);
    };
    if modified(&snapshot).is_some_and(|snap_ts| snap_ts >= live_ts) {
        return Ok(false);
    }
    let raw = std::fs::read_to_string(&live)?;
    let opened = crate::session_vault::open_session_json(&raw)?;
    let owner = serde_json::from_str::<serde_json::Value>(opened.plaintext.as_str())
        .ok()
        .and_then(|v| {
            v.pointer("/login/uin")
                .and_then(|u| u.as_str())
                .map(str::to_string)
        });
    if owner.as_deref() != Some(uin) {
        return Ok(false);
    }
    std::fs::create_dir_all(accounts_dir_in(data_dir))?;
    let out_bytes = if opened.was_legacy_plaintext {
        crate::session_vault::seal_session_json(opened.plaintext.as_bytes())?
    } else {
        raw.into_bytes()
    };
    crate::data_dir::write_private_atomic(&snapshot, &out_bytes)?;
    Ok(true)
}

/// Copy the live `session.json` over the snapshot of `uin` when it is newer.
///
/// The profile name, avatar and phone number are filled in after login, so a snapshot
/// taken earlier would keep labelling the account by its id. Returns `true` when the
/// snapshot was (re)written.
///
/// # Errors
/// Returns an error when the live session cannot be read or the snapshot cannot be written.
pub fn refresh_session_snapshot(uin: &str) -> Result<bool> {
    let _wipe_guard = lock_credential_wipe();
    refresh_session_snapshot_unlocked(Path::new("."), uin)
}

/// Legacy shared image cache, still used while no account is signed in.
const SHARED_MEDIA_CACHE_DIR: &str = "stickers_cache";

// The media cache is written by worker tasks and probed by the UI when it paints
// avatars, so the active account id is a tiny shared-read value rather than a
/// message; the critical section only clones or replaces one short string.
static ACTIVE_UIN: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());
static ACCOUNT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static CREDENTIAL_WIPE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static CREDENTIAL_WIPE_EPOCH: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Acquire the cross-thread lock serializing credential snapshot writes against wipes.
fn lock_credential_wipe() -> std::sync::MutexGuard<'static, ()> {
    CREDENTIAL_WIPE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Monotonic generation counter incremented every time saved credentials are wiped.
pub fn credential_wipe_epoch() -> u64 {
    CREDENTIAL_WIPE_EPOCH.load(std::sync::atomic::Ordering::SeqCst)
}

/// `true` when `uin` is safe to embed in a file name (ASCII letters, digits, `-`, `_`).
///
/// Account ids come from `session.json`, which is untrusted input for path building.
pub fn is_safe_uin(uin: &str) -> bool {
    !uin.is_empty()
        && uin.len() <= 64
        && uin
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Record which account owns the UI and media written from now on (empty = signed out).
/// Bumps [`account_epoch`] whenever the active account changes so in-flight async tasks
/// from the previous account can be discarded cleanly.
pub fn set_active_uin(uin: &str) {
    let next = if is_safe_uin(uin) { uin } else { "" };
    if let Ok(mut guard) = ACTIVE_UIN.write() {
        if guard.as_str() != next {
            *guard = next.to_string();
            ACCOUNT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// Monotonic generation counter incremented every time [`set_active_uin`] switches account.
pub fn account_epoch() -> u64 {
    ACCOUNT_EPOCH.load(std::sync::atomic::Ordering::SeqCst)
}

/// The account that currently owns the UI, or an empty string when signed out.
pub fn active_uin() -> String {
    ACTIVE_UIN.read().map(|g| g.clone()).unwrap_or_default()
}

/// Identity of the account activation that originated a side-effecting action.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AccountStamp {
    pub uin: String,
    pub epoch: u64,
}

impl AccountStamp {
    pub fn new(uin: impl Into<String>, epoch: u64) -> Self {
        Self { uin: uin.into(), epoch }
    }

    /// Pure check; false when either uin is empty.
    pub fn matches(&self, active_uin: &str, active_epoch: u64) -> bool {
        crate::chat::matches_account_activation(&self.uin, self.epoch, active_uin, active_epoch)
    }
}

/// Reads uin and epoch under the same lock so the pair is consistent.
///
/// The epoch only changes while [`set_active_uin`] holds the write lock of `ACTIVE_UIN`, so
/// loading it under the read lock cannot observe a uin from one activation and an epoch from
/// another.
pub fn active_stamp() -> AccountStamp {
    match ACTIVE_UIN.read() {
        Ok(guard) => AccountStamp::new(guard.as_str(), account_epoch()),
        Err(_) => AccountStamp::new(String::new(), account_epoch()),
    }
}

/// Per-account Sync V2 Curve25519 identity key path (`accounts/<uin>/sync_identity.json`).
pub fn sync_identity_path_for(uin: &str) -> PathBuf {
    if is_safe_uin(uin) {
        let dir = account_dir(uin);
        let _ = std::fs::create_dir_all(&dir);
        dir.join("sync_identity.json")
    } else {
        PathBuf::from("sync_identity.json")
    }
}

/// Per-account Sync V1 RSA-2048 identity key path (`accounts/<uin>/sync_rsa_identity.json`).
pub fn sync_rsa_path_for(uin: &str) -> PathBuf {
    if is_safe_uin(uin) {
        let dir = account_dir(uin);
        let _ = std::fs::create_dir_all(&dir);
        dir.join("sync_rsa_identity.json")
    } else {
        PathBuf::from("sync_rsa_identity.json")
    }
}

/// Saved session snapshot of `uin` (`accounts/<uin>.json`).
pub fn session_snapshot_path(uin: &str) -> PathBuf {
    accounts_dir().join(format!("{uin}.json"))
}

const STARTUP_SNAPSHOT_EXTENSION: &str = "startup-migration";

/// Saved thread-list snapshot of `uin` (`accounts/<uin>_threads.json`).
pub fn threads_snapshot_path(uin: &str) -> PathBuf {
    accounts_dir().join(format!("{uin}_threads.json"))
}

pub fn pending_threads_snapshot_path(uin: &str) -> PathBuf {
    threads_snapshot_path(uin).with_extension(STARTUP_SNAPSHOT_EXTENSION)
}

/// Private storage root of one account (`accounts/<uin>/`).
pub fn account_dir(uin: &str) -> PathBuf {
    accounts_dir().join(uin)
}

/// Image cache directory of `uin`, or the shared cache under `<storage_root>/cache`.
///
/// The directory is not created. Work owned by one account writes through
/// [`ensure_media_cache_dir_for`] with that account's uin, which never falls back to the shared
/// cache.
pub fn media_cache_dir_for(uin: &str) -> PathBuf {
    let _ = SHARED_MEDIA_CACHE_DIR;
    crate::storage_manager::cache_dir_for(uin)
}

/// Image cache directory of the active account (avatars, thumbnails, stickers).
pub fn media_cache_dir() -> PathBuf {
    media_cache_dir_for(&active_uin())
}

/// Image cache directory of the account that owns some media, or `None` when `uin` is empty or
/// unsafe as a folder name. Such media is never written to disk: there is no shared fallback,
/// so it cannot mix with another account's files. Nothing is created.
pub fn owner_media_cache_dir(uin: &str) -> Option<PathBuf> {
    is_safe_uin(uin).then(|| media_cache_dir_for(uin))
}

/// Cache file of the image with texture `key` fetched for account `uin`: HD photos (`hd_*`)
/// go to the account's photo folder, everything else to its image cache. `None` when `uin` is
/// empty or unsafe as a folder name. Nothing is created.
pub fn owner_image_cache_path(uin: &str, key: &str) -> Option<PathBuf> {
    let dir = if key.starts_with("hd_") {
        crate::storage_manager::owner_media_category_dir(
            uin,
            crate::storage_manager::MediaCategory::Photos,
        )?
    } else {
        owner_media_cache_dir(uin)?
    };
    Some(dir.join(format!("{key}.png")))
}

/// [`owner_image_cache_path`] with its folder created on demand.
pub fn ensure_owner_image_cache_path(uin: &str, key: &str) -> Option<PathBuf> {
    let path = owner_image_cache_path(uin, key)?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    Some(path)
}

/// [`media_cache_dir`], created on demand so callers can write into it directly.
pub fn ensure_media_cache_dir() -> PathBuf {
    let dir = media_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Image cache directory of account `uin`, created on demand, or `None` when `uin` is empty or
/// unsafe as a folder name (see [`owner_media_cache_dir`]). Work started for one account writes
/// here with that account's uin, so finishing after a switch cannot land in another account's
/// cache.
pub fn ensure_media_cache_dir_for(uin: &str) -> Option<PathBuf> {
    let dir = owner_media_cache_dir(uin)?;
    // Best effort: a missing cache directory only costs a re-download later.
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

/// The OS user's own Downloads folder, where photos and videos saved from a chat land.
///
/// Linux honours `XDG_DOWNLOAD_DIR` from `user-dirs.dirs`, so a localised folder name
/// (e.g. `~/Tải về`) is respected; other platforms use `<home>/Downloads`. Falls back to the
/// home directory, then the working directory, when no Downloads folder can be resolved.
pub fn os_downloads_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    #[cfg(target_os = "linux")]
    if let Some(home) = &home {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        if let Ok(contents) = std::fs::read_to_string(config.join("user-dirs.dirs")) {
            if let Some(dir) = parse_xdg_download_dir(&contents, home) {
                return dir;
            }
        }
    }
    match home {
        Some(home) => {
            let downloads = home.join("Downloads");
            if downloads.is_dir() {
                downloads
            } else {
                home
            }
        }
        None => PathBuf::from("."),
    }
}

/// Extract `XDG_DOWNLOAD_DIR` from a `user-dirs.dirs` file. The spec only allows `$HOME/...`
/// or absolute paths; a value equal to `$HOME` itself means "disabled" and is ignored.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_xdg_download_dir(contents: &str, home: &Path) -> Option<PathBuf> {
    let value = contents
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix("XDG_DOWNLOAD_DIR="))?
        .trim()
        .trim_matches('"');
    let path = if let Some(rest) = value.strip_prefix("$HOME") {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            return None;
        }
        home.join(rest)
    } else if value.starts_with('/') {
        PathBuf::from(value)
    } else {
        return None;
    };
    Some(path)
}

/// Folder that receives files downloaded by `uin`, nested under the user's download root
/// so attachments of different accounts never mix.
pub fn account_download_dir(base: &Path, uin: &str) -> PathBuf {
    if is_safe_uin(uin) {
        base.join(uin)
    } else {
        base.to_path_buf()
    }
}

/// True when `path` is an isolated per-account session snapshot (`accounts/<uin>.json`),
/// excluding thread cache snapshots (`*_threads.json`) and subdirectories.
fn is_account_credential_snapshot_file(path: &Path) -> bool {
    path.is_file()
        && path.extension().and_then(|s| s.to_str()) == Some("json")
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| !stem.is_empty() && !stem.ends_with("_threads"))
}

/// Remove `path` if present, returning `Ok(true)` if removed and `Ok(false)` when absent.
fn remove_file_if_exists(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// True when `data_dir` contains a root `session.json` or any `accounts/<uin>.json` snapshot.
pub fn has_any_saved_credentials_in(data_dir: &Path) -> bool {
    if data_dir.join("session.json").is_file() {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("accounts")) else {
        return false;
    };
    entries
        .flatten()
        .any(|entry| is_account_credential_snapshot_file(&entry.path()))
}

/// True when the active data directory contains any saved session or account snapshot.
pub fn has_any_saved_credentials() -> bool {
    has_any_saved_credentials_in(Path::new("."))
}

/// Delete `session.json`, `app_lock.json`, and all `accounts/<uin>.json` credential snapshots
/// under `data_dir`, preserving `accounts/*_threads.json`, `accounts/*_history.db*`, and
/// `accounts/<uin>/` subdirectories.
pub fn wipe_all_saved_session_credentials_in(data_dir: &Path) -> Result<usize> {
    let _wipe_guard = lock_credential_wipe();
    CREDENTIAL_WIPE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut removed = 0usize;
    for target in [
        data_dir.join("session.json"),
        data_dir.join(crate::app_lock::APP_LOCK_FILE),
    ] {
        if remove_file_if_exists(&target)? {
            removed += 1;
        }
    }
    let entries = match std::fs::read_dir(data_dir.join("accounts")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(removed),
        Err(e) => return Err(e.into()),
    };
    for entry_res in entries {
        let entry = entry_res?;
        let path = entry.path();
        if is_account_credential_snapshot_file(&path) && remove_file_if_exists(&path)? {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Wipe all saved session credentials and `app_lock.json` in the active data directory.
pub fn wipe_all_saved_session_credentials() -> Result<usize> {
    wipe_all_saved_session_credentials_in(Path::new("."))
}

/// List all saved accounts in the `accounts/` directory.
pub fn list_saved_accounts(current_uin: &str) -> Vec<AccountProfile> {
    let dir = accounts_dir();
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_account_credential_snapshot_file(&path) {
            if let Ok(val) = crate::session_vault::read_session_value(&path) {
                if let Some(login) = val.get("login") {
                        let uin = login
                            .get("uin")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        if !uin.is_empty() {
                            let phone = login
                                .get("phone")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .trim()
                                .to_string();
                            let display_name = account_label(
                                &uin,
                                login
                                    .get("display_name")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default(),
                                &phone,
                            );
                            let avatar = login
                                .get("avatar")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            let is_current = uin == current_uin;
                            let last_active_ts = entry
                                .metadata()
                                .and_then(|m| m.modified())
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            out.push(AccountProfile {
                                uin,
                                display_name,
                                phone,
                                avatar,
                                last_active_ts,
                                is_current,
                            });
                        }
                }
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.last_active_ts));
    out
}

/// Remove legacy root cache/DB files under `data_dir` (`threads_cache.json`, `zalo_history.db`
/// + WAL/SHM) so multi-account switches or QR logins never inherit another account's data.
pub fn remove_legacy_shared_caches_in(data_dir: &Path) {
    for legacy in [
        "threads_cache.json",
        "zalo_history.db",
        "zalo_history.db-wal",
        "zalo_history.db-shm",
    ] {
        let _ = std::fs::remove_file(data_dir.join(legacy));
    }
    let _ = crate::store_migration::remove_backups_for(&data_dir.join("zalo_history.db"));
}

/// Remove legacy root cache/DB files (`threads_cache.json`, `zalo_history.db` + WAL/SHM)
/// so multi-account switches or QR logins never inherit another account's data.
pub fn remove_legacy_shared_caches() {
    remove_legacy_shared_caches_in(Path::new("."));
}

fn any_account_history_db_exists(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.path()
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.ends_with("_history.db"))
    })
}

/// Save the live `session.json` under `data_dir` into `accounts/<uin>.json` without acquiring
/// [`CREDENTIAL_WIPE_LOCK`]; callers must already hold it.
fn save_current_account_snapshot_unlocked(data_dir: &Path, uin: &str) -> Result<()> {
    if !is_safe_uin(uin) {
        return Ok(());
    }
    let dir = accounts_dir_in(data_dir);
    std::fs::create_dir_all(&dir)?;

    let live = data_dir.join("session.json");
    if let Ok(raw) = std::fs::read_to_string(&live) {
        if let Ok(opened) = crate::session_vault::open_session_json(&raw) {
            let owner = serde_json::from_str::<serde_json::Value>(opened.plaintext.as_str())
                .ok()
                .and_then(|v| {
                    v.pointer("/login/uin")
                        .and_then(|u| u.as_str())
                        .map(str::to_string)
                });
            if owner.as_deref() == Some(uin) {
                let out_bytes = if opened.was_legacy_plaintext {
                    crate::session_vault::seal_session_json(opened.plaintext.as_bytes())?
                } else {
                    raw.into_bytes()
                };
                crate::data_dir::write_private_atomic(
                    &session_snapshot_path_in(data_dir, uin),
                    &out_bytes,
                )?;
                if let Some(at) = expiry_marker_in(data_dir, uin) {
                    mark_saved_snapshot_expired_unlocked(data_dir, uin, at)?;
                }
            }
        }
    }

    migrate_legacy_history_in(data_dir, uin)?;
    Ok(())
}

/// Preserve legacy history while creating the first isolated account database.
pub fn migrate_legacy_history_in(data_dir: &Path, uin: &str) -> Result<()> {
    if !is_safe_uin(uin) {
        anyhow::bail!("Định danh tài khoản không hợp lệ");
    }
    let dir = accounts_dir_in(data_dir);
    std::fs::create_dir_all(&dir)?;
    // One-time migration when upgrading from legacy single-account (`zalo_history.db` in root)
    // before any `accounts/*_history.db` exists at all.
    let acc_db = dir.join(format!("{uin}_history.db"));
    if !acc_db.exists() && !any_account_history_db_exists(&dir) {
        let acc_threads = threads_snapshot_path_in(data_dir, uin);
        let legacy_threads = data_dir.join("threads_cache.json");
        if !acc_threads.exists() && legacy_threads.exists() {
            let bytes = std::fs::read(&legacy_threads)?;
            crate::data_dir::write_private_atomic(&acc_threads, &bytes)?;
        }
        let legacy_db = data_dir.join("zalo_history.db");
        if legacy_db.exists() {
            let source = rusqlite::Connection::open_with_flags(
                &legacy_db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            // SQLite backup preserves rowids used by FTS and includes committed WAL data.
            let staging = dir.join(format!("{uin}_history.migrating"));
            if staging.exists() {
                std::fs::remove_file(&staging)?;
            }
            source.backup(rusqlite::DatabaseName::Main, &staging, None)?;
            std::fs::rename(&staging, &acc_db)?;
        }
        // Keep legacy files as a recovery copy until explicit cleanup.
    }
    Ok(())
}

/// Save the current session into `accounts/<uin>.json` (only if `session.json` belongs to `uin`).
///
/// Runtime history and thread caches already write directly to `accounts/<uin>_history.db` and
/// `accounts/<uin>_threads.json` — never copy root `zalo_history.db` or `threads_cache.json`
/// over per-account files (except one-time migration from legacy single-account root storage
/// when zero `accounts/*_history.db` existed before).
pub fn save_current_account_snapshot(uin: &str) -> Result<()> {
    let _wipe_guard = lock_credential_wipe();
    save_current_account_snapshot_unlocked(Path::new("."), uin)?;
    clear_unmarked_expiry(uin);
    Ok(())
}

/// A reason a switch was refused, worded for the user (Vietnamese). Other errors in the
/// switch path are technical and are shown with a generic message instead.
#[derive(Debug)]
pub struct SwitchRefusal(pub String);

impl std::fmt::Display for SwitchRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SwitchRefusal {}

fn refuse(msg: impl Into<String>) -> anyhow::Error {
    anyhow::Error::new(SwitchRefusal(msg.into()))
}

/// The user-facing text for a switch error: the refusal reason when there is one.
pub fn switch_error_text(e: &anyhow::Error) -> String {
    e.chain()
        .find_map(|c| c.downcast_ref::<SwitchRefusal>())
        .map(|r| r.0.clone())
        .unwrap_or_else(|| "Không đọc hoặc ghi được dữ liệu phiên trên máy.".to_string())
}

/// Accounts whose server-side expiry could not be written into their saved snapshot, with the
/// expiry time. A switch to one of them retries the mark first and is refused if it still fails,
/// so credentials the server already rejected are never reused.
static UNMARKED_EXPIRY: std::sync::Mutex<Vec<(String, i64)>> = std::sync::Mutex::new(Vec::new());

/// Remember that `uin`'s saved snapshot still lacks the expiry mark.
pub fn note_unmarked_expiry(uin: &str, expired_at: i64) {
    if let Ok(mut list) = UNMARKED_EXPIRY.lock() {
        list.retain(|(u, _)| u != uin);
        list.push((uin.to_string(), expired_at));
    }
}

fn clear_unmarked_expiry(uin: &str) {
    if let Ok(mut list) = UNMARKED_EXPIRY.lock() {
        list.retain(|(u, _)| u != uin);
    }
}

fn retry_unmarked_expiry_in(data_dir: &Path, uin: &str) -> Result<()> {
    let pending = UNMARKED_EXPIRY
        .lock()
        .map_err(|_| refuse("Không kiểm tra được trạng thái phiên đã lưu"))?
        .iter()
        .find(|(u, _)| u == uin)
        .map(|(_, at)| *at)
        .or_else(|| expiry_marker_in(data_dir, uin));
    let Some(expired_at) = pending else {
        return Ok(());
    };
    mark_saved_snapshot_expired_unlocked(data_dir, uin, expired_at)
        .map_err(|_| refuse(format!("Phiên của tài khoản {uin} đã hết hạn, vui lòng đăng nhập lại")))?;
    clear_unmarked_expiry(uin);
    Ok(())
}

fn expiry_marker_path_in(data_dir: &Path, uin: &str) -> PathBuf {
    accounts_dir_in(data_dir).join(format!("{uin}.expired"))
}

/// The time the server refused `uin`'s credentials, from the durable marker
/// `accounts/<uin>.expired`, while no login has replaced them since.
pub fn expiry_marker_in(data_dir: &Path, uin: &str) -> Option<i64> {
    if !is_safe_uin(uin) {
        return None;
    }
    std::fs::read_to_string(expiry_marker_path_in(data_dir, uin)).ok()?.trim().parse().ok()
}

/// Record that the server refused `uin`'s credentials at `expired_at`: the durable marker
/// first, then the saved snapshot. A snapshot that could not be marked is remembered so a
/// switch retries it; the marker keeps the verdict across restarts until a new login.
pub fn record_expiry_in(data_dir: &Path, uin: &str, expired_at: i64) -> Result<()> {
    if !is_safe_uin(uin) {
        anyhow::bail!("Định danh tài khoản không hợp lệ");
    }
    let _wipe_guard = lock_credential_wipe();
    let marker = std::fs::create_dir_all(accounts_dir_in(data_dir))
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            crate::data_dir::write_private_atomic(
                &expiry_marker_path_in(data_dir, uin),
                expired_at.to_string().as_bytes(),
            )
        });
    let snapshot = mark_saved_snapshot_expired_unlocked(data_dir, uin, expired_at);
    if snapshot.is_err() {
        note_unmarked_expiry(uin, expired_at);
    }
    match (marker, snapshot) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(e), _) => Err(e.context("Không ghi được dấu hết hạn phiên")),
        (Ok(()), Err(e)) => Err(e.context("Không đánh dấu hết hạn vào phiên đã lưu")),
    }
}

/// Forget `uin`'s expiry once a fresh login replaced the refused credentials.
pub fn clear_expiry_after_login_in(data_dir: &Path, uin: &str) -> Result<()> {
    clear_unmarked_expiry(uin);
    if !is_safe_uin(uin) {
        return Ok(());
    }
    let _wipe_guard = lock_credential_wipe();
    remove_file_if_exists(&expiry_marker_path_in(data_dir, uin))?;
    Ok(())
}

/// Mark a session loaded at startup expired when its account still carries the durable
/// marker (the expiry could not be written into `session.json`). Returns true if it changed.
pub fn apply_expiry_marker_in(data_dir: &Path, session: &mut crate::session::Session) -> bool {
    if session.expired_at.is_some() {
        return false;
    }
    let Some(uin) = session.login.as_ref().map(|l| l.uin.clone()) else {
        return false;
    };
    let Some(at) = expiry_marker_in(data_dir, &uin) else {
        return false;
    };
    session.expired_at = Some(at);
    true
}

/// Guarded background snapshot sync parameterized by `data_dir`, epoch source, and active UIN
/// lookup so tests stay isolated from global `ACTIVE_UIN` and the working directory.
fn sync_background_account_snapshot_in_with<F>(
    data_dir: &Path,
    uin: &str,
    epoch_at_read: u64,
    epoch_counter: &std::sync::atomic::AtomicU64,
    active_uin_fn: F,
) -> Result<bool>
where
    F: FnOnce() -> String,
{
    if !is_safe_uin(uin) {
        return Ok(false);
    }
    let _wipe_guard = lock_credential_wipe();
    if epoch_counter.load(std::sync::atomic::Ordering::SeqCst) != epoch_at_read {
        return Ok(false);
    }
    if active_uin_fn().is_empty() {
        return Ok(false);
    }
    if !data_dir.join("session.json").exists() {
        return Ok(false);
    }
    let snapshot = session_snapshot_path_in(data_dir, uin);
    if !snapshot.exists() {
        save_current_account_snapshot_unlocked(data_dir, uin)?;
        return Ok(snapshot.exists());
    }
    refresh_session_snapshot_unlocked(data_dir, uin)
}

/// Create or refresh `accounts/<uin>.json` for `background_accounts::supervise`, aborting
/// immediately if a credential wipe bumped [`credential_wipe_epoch`] since `epoch_at_read`,
/// if [`active_uin`] was cleared, or if `session.json` no longer exists.
pub fn sync_background_account_snapshot(uin: &str, epoch_at_read: u64) -> Result<bool> {
    sync_background_account_snapshot_in_with(
        Path::new("."),
        uin,
        epoch_at_read,
        &CREDENTIAL_WIPE_EPOCH,
        active_uin,
    )
}

/// A switch prepared by [`stage_switch_in`]: the target's session file contents, not yet live.
#[derive(Debug)]
pub struct StagedSwitch {
    target_uin: String,
    raw: String,
}

impl StagedSwitch {
    pub fn target_uin(&self) -> &str {
        &self.target_uin
    }

    /// Sealed contents of the target's session file.
    pub fn raw(&self) -> &str {
        &self.raw
    }
}

/// Save the live session of `uin` into `accounts/<uin>.json`, failing when it cannot: missing,
/// unreadable or undecodable `session.json`, or one that belongs to another account. Callers hold
/// the credential-wipe lock.
fn save_current_account_snapshot_strict_unlocked(data_dir: &Path, uin: &str) -> Result<()> {
    let live = data_dir.join("session.json");
    let raw = std::fs::read_to_string(&live)
        .map_err(|e| anyhow::Error::from(e).context(SwitchRefusal("Không đọc được phiên hiện tại".to_string())))?;
    let opened = crate::session_vault::open_session_json(&raw)
        .map_err(|e| e.context(SwitchRefusal("Không giải mã được phiên hiện tại".to_string())))?;
    let owner = serde_json::from_str::<serde_json::Value>(opened.plaintext.as_str())
        .ok()
        .and_then(|v| v.pointer("/login/uin").and_then(|u| u.as_str()).map(str::to_string));
    if owner.as_deref() != Some(uin) {
        return Err(refuse("Phiên hiện tại không thuộc tài khoản đang dùng"));
    }
    let out_bytes = if opened.was_legacy_plaintext {
        crate::session_vault::seal_session_json(opened.plaintext.as_bytes())?
    } else {
        raw.into_bytes()
    };
    std::fs::create_dir_all(accounts_dir_in(data_dir))?;
    crate::data_dir::write_private_atomic(&session_snapshot_path_in(data_dir, uin), &out_bytes)?;
    if let Some(at) = expiry_marker_in(data_dir, uin) {
        mark_saved_snapshot_expired_unlocked(data_dir, uin, at)?;
    }
    clear_unmarked_expiry(uin);
    Ok(())
}

/// Prepare a switch from `current_uin` to `target_uin` under `data_dir` without changing what is
/// live: save the current account strictly (and run the one-time legacy history migration, which
/// must succeed), then read the target's saved session. Nothing else is written.
pub fn stage_switch_in(data_dir: &Path, current_uin: &str, target_uin: &str) -> Result<StagedSwitch> {
    if !is_safe_uin(target_uin) {
        return Err(refuse("Tài khoản cần chuyển tới không hợp lệ"));
    }
    let _wipe_guard = lock_credential_wipe();
    if is_safe_uin(current_uin) {
        migrate_legacy_history_in(data_dir, current_uin)?;
        save_current_account_snapshot_strict_unlocked(data_dir, current_uin)?;
    }
    retry_unmarked_expiry_in(data_dir, target_uin)?;
    let target_session = session_snapshot_path_in(data_dir, target_uin);
    let raw = std::fs::read_to_string(&target_session)
        .map_err(|_| refuse(format!("Không tìm thấy dữ liệu phiên của tài khoản {target_uin}")))?;
    let opened = crate::session_vault::open_session_json(&raw)?;
    serde_json::from_str::<crate::session::SavedSession>(opened.plaintext.as_str())
        .map_err(|e| anyhow::Error::from(e).context(SwitchRefusal("Dữ liệu phiên đã lưu bị hỏng".to_string())))?;
    let raw = if opened.was_legacy_plaintext {
        String::from_utf8(crate::session_vault::seal_session_json(opened.plaintext.as_bytes())?)?
    } else {
        raw
    };
    Ok(StagedSwitch { target_uin: target_uin.to_string(), raw })
}

/// Make a staged switch live on disk: replace `session.json`. Publishing the active account is
/// the caller's job, right after replacing the worker session.
pub fn commit_switch_in(data_dir: &Path, staged: &StagedSwitch) -> Result<()> {
    let _wipe_guard = lock_credential_wipe();
    crate::data_dir::write_private_atomic(&data_dir.join("session.json"), staged.raw.as_bytes())
}

/// Check a session loaded from a staged switch before it goes live: it must be logged in as
/// `target_uin`, not marked expired, and still hold a usable `zpw_sek`.
pub fn validate_staged(session: &crate::session::Session, target_uin: &str) -> Result<()> {
    if session.login.as_ref().map(|l| l.uin.as_str()) != Some(target_uin) {
        return Err(refuse(format!("Dữ liệu phiên đã lưu không thuộc tài khoản {target_uin}")));
    }
    if session.expired_at.is_some() || session.effective_zpw_sek().is_none() {
        return Err(refuse("Phiên đã lưu của tài khoản này đã hết hạn, vui lòng đăng nhập lại"));
    }
    Ok(())
}

/// Record in `accounts/<uin>.json` that the server refused this account's credentials, so a
/// later switch back does not reuse them. The rest of the snapshot is kept.
pub fn mark_saved_snapshot_expired_in(data_dir: &Path, uin: &str, expired_at: i64) -> Result<()> {
    if !is_safe_uin(uin) {
        anyhow::bail!("Định danh tài khoản không hợp lệ");
    }
    let _wipe_guard = lock_credential_wipe();
    mark_saved_snapshot_expired_unlocked(data_dir, uin, expired_at)
}

/// Body of [`mark_saved_snapshot_expired_in`] for callers already holding the wipe lock.
fn mark_saved_snapshot_expired_unlocked(data_dir: &Path, uin: &str, expired_at: i64) -> Result<()> {
    let path = session_snapshot_path_in(data_dir, uin);
    let mut value = crate::session_vault::read_session_value(&path)?;
    let Some(obj) = value.as_object_mut() else {
        anyhow::bail!("Dữ liệu phiên đã lưu bị hỏng");
    };
    obj.insert("expired_at".into(), serde_json::Value::from(expired_at));
    let sealed = crate::session_vault::seal_session_json(serde_json::to_string(&value)?.as_bytes())?;
    crate::data_dir::write_private_atomic(&path, &sealed)
}

/// Switch to a target account:
/// 1. Saves current account's `session.json` snapshot (if `session.json` matches `current_uin`)
/// 2. Removes stale root `threads_cache.json` / `zalo_history.db` so accounts stay strictly isolated
/// 3. Restores `accounts/<target_uin>.json` into `session.json`
pub fn switch_to_account(current_uin: &str, target_uin: &str) -> Result<()> {
    if !is_safe_uin(target_uin) {
        anyhow::bail!("Target UIN không hợp lệ");
    }
    if is_safe_uin(current_uin) {
        save_current_account_snapshot(current_uin)?;
    }
    remove_legacy_shared_caches();

    let target_session = session_snapshot_path(target_uin);
    if !target_session.exists() {
        anyhow::bail!("Không tìm thấy dữ liệu phiên của tài khoản {target_uin}");
    }
    let raw = std::fs::read_to_string(&target_session)?;
    let opened = crate::session_vault::open_session_json(&raw)?;
    let out_bytes = if opened.was_legacy_plaintext {
        crate::session_vault::seal_session_json(opened.plaintext.as_bytes())?
    } else {
        raw.into_bytes()
    };
    crate::data_dir::write_private_atomic(Path::new("session.json"), &out_bytes)?;
    set_active_uin(target_uin);
    Ok(())
}

/// Remove `path` recursively if present, returning `Ok(true)` if removed and `Ok(false)` when absent.
fn remove_dir_all_if_exists(path: &Path) -> Result<bool> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Delete a saved account and all of its isolated history/cache/sync files from `<data_dir>/accounts/`.
///
/// Refused, before anything is removed, while a background history import writes this
/// account's database ([`crate::history_import::is_importing_into`]): it would recreate the file.
pub fn delete_saved_account_in(data_dir: &Path, uin: &str) -> Result<()> {
    if !is_safe_uin(uin) {
        return Ok(());
    }
    let dir = accounts_dir_in(data_dir);
    if crate::history_import::is_importing_into(&dir.join(format!("{uin}_history.db"))) {
        anyhow::bail!("Đang nhập lịch sử vào tài khoản này; hãy chờ nhập xong rồi xoá tài khoản");
    }
    let mut errors = Vec::<String>::new();
    crate::db_keeper::release();

    let session_file = dir.join(format!("{uin}.json"));
    if let Err(e) = remove_file_if_exists(&session_file) {
        errors.push(format!("{}: {e}", session_file.display()));
    }

    for suffix in ["_threads.json", "_history.db", "_history.db-wal", "_history.db-shm"] {
        let target = dir.join(format!("{uin}{suffix}"));
        if let Err(e) = remove_file_if_exists(&target) {
            errors.push(format!("{}: {e}", target.display()));
        }
    }
    if let Err(e) = crate::store_migration::remove_backups_for(&dir.join(format!("{uin}_history.db"))) {
        errors.push(format!("{uin}_history.db.v*.bak: {e}"));
    }

    let pending =
        threads_snapshot_path_in(data_dir, uin).with_extension(STARTUP_SNAPSHOT_EXTENSION);
    if let Err(e) = remove_file_if_exists(&pending) {
        errors.push(format!("{}: {e}", pending.display()));
    }
    let marker = expiry_marker_path_in(data_dir, uin);
    if let Err(e) = remove_file_if_exists(&marker) {
        errors.push(format!("{}: {e}", marker.display()));
    }

    let account_subdir = dir.join(uin);
    if let Err(e) = remove_dir_all_if_exists(&account_subdir) {
        errors.push(format!("{}: {e}", account_subdir.display()));
    }

    if !errors.is_empty() {
        anyhow::bail!(
            "Không thể xóa hoàn toàn dữ liệu tài khoản {uin}: {}",
            errors.join("; ")
        );
    }
    Ok(())
}

/// Delete a saved account and all of its isolated history/cache/sync files from `accounts/`.
pub fn delete_saved_account(uin: &str) -> Result<()> {
    if !is_safe_uin(uin) {
        return Ok(());
    }
    let res = delete_saved_account_in(Path::new("."), uin);
    crate::background_accounts::request_reconcile();
    res
}
