//! What a backup carries besides the message database: the account's settings, auto-reply rules,
//! own stickers, theme and conversation list (contacts included).
//!
//! `app_settings.json` is shared by every account of the installation, so only the keys named here
//! travel: [`SHARED_KEYS`] and the account's own entry of each [`ACCOUNT_KEYS`] map. Other
//! accounts, folder paths, devices, the proxy and API keys stay on their machine
//! ([`LOCAL_KEYS`]); a test checks that every settings key is on exactly one list.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::api_mcp::AutoReplyRule;

const SETTINGS: &str = "app_settings.json";
const THEME: &str = "theme.json";
const STICKERS: &str = "custom_stickers.json";
const THREADS: &str = "threads.json";

/// Preferences that apply to the whole app and mean the same on every machine.
pub const SHARED_KEYS: &[&str] = &[
    "show_all_contacts",
    "prefer_phone_book_names",
    "language",
    "close_to_tray",
    "translate_target",
    "show_birthday",
    "show_online_status",
    "show_seen_status",
    "allow_message_from",
    "block_typing",
    "block_seen",
    "allow_call_from",
    "allow_search_by_phone",
    "friend_src_qr",
    "friend_src_group",
    "friend_src_card",
    "theme_mode",
    "theme_style",
    "use_avatar_as_wallpaper",
    "font_family",
    "font_default_migrated",
    "conversation_density",
    "font_scale",
    "scroll_speed",
    "trackpad_scroll_speed",
    "animations_enabled",
    "animation_speed",
    "custom_primary_color",
    "custom_accent_color",
    "custom_bubble_out_bg",
    "custom_bubble_in_bg",
    "enable_notifications",
    "play_notification_sound",
    "auto_load_external_previews",
    "tray_bubble_mode",
    "quick_messages_enabled",
    "quick_reply_enabled",
    "quick_reply_items",
    "excel_paste_mode",
    "render_markdown",
    "zalo_single_star_bold",
    "double_click_to_reply",
    "show_typing_indicator",
    "send_message_key",
    "suggest_stickers_while_typing",
    "suggest_mentions",
    "enable_gif_search",
    "enable_sticker_keyword_search",
    "auto_record_calls",
    "auto_check_updates",
    "info_drawer_open",
    "cloud_library_view",
    "nav_collapsed",
];

/// PIN of the hidden conversations. The three keys travel together, and a PIN already set on the
/// machine stays: it guards the hidden conversations of every account there.
pub const PIN_KEYS: &[&str] =
    &["hidden_chat_pin_enabled", "hidden_chat_pin_salt", "hidden_chat_pin_hash"];

/// Per-account maps, and the key holding the open account's copy of the same value.
pub const ACCOUNT_KEYS: &[(&str, &str)] = &[
    ("pinned_threads_by_uin", "pinned_threads"),
    ("muted_threads_by_uin", "muted_threads"),
    (HIDDEN_BY_UIN, "hidden_threads"),
    ("thread_labels_by_uin", "thread_labels"),
    ("chat_folders_by_uin", "chat_folders"),
    ("active_chat_folder_by_uin", "active_chat_folder"),
    ("split_priority_inbox_by_uin", "split_priority_inbox"),
    ("feed_enabled_by_uin", ""),
    ("task_column_widths_by_uin", ""),
    ("own_names_by_uin", ""),
];
const HIDDEN_BY_UIN: &str = "hidden_threads_by_uin";

/// Keys that never leave the machine: paths, devices, network, secrets and update state.
pub const LOCAL_KEYS: &[&str] = &[
    "remember_login",
    "download_dir",
    "last_save_dir",
    "storage_root",
    "selected_mic_device",
    "selected_camera_device",
    "mic_gain_percent",
    "echo_cancellation",
    "receive_beta_updates",
    "auto_download_updates",
    "skipped_update_version",
    "release_notes_cache",
    "viewed_release_versions",
    "proxy_url",
    "multi_profile_name",
    "llm_base_url",
    "llm_api_key",
    "llm_model",
    "print_options",
    "google_docs_unasked",
];

/// The archive entry. Fields added later must be optional; a field an older app may not drop
/// silently needs a new archive format version.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Extras {
    /// Values of [`SHARED_KEYS`] and [`PIN_KEYS`].
    shared: Map<String, Value>,
    /// The account's value of each [`ACCOUNT_KEYS`] map, by map name.
    account: Map<String, Value>,
    auto_reply: Vec<AutoReplyRule>,
    stickers: Vec<Value>,
    theme: Option<Map<String, Value>>,
    /// Conversation list without messages, contacts included.
    threads: Vec<Map<String, Value>>,
    /// Settings and keys of the files on Google Drive.
    file_store: Option<crate::drive_store::FileStore>,
}

fn data_dir(accounts_root: &Path) -> &Path {
    accounts_root.parent().unwrap_or(Path::new(""))
}

fn rules_path(accounts_root: &Path, uin: &str) -> PathBuf {
    accounts_root.join(uin).join(crate::api_mcp::AUTOREPLY_FILE)
}

fn threads_path(accounts_root: &Path, uin: &str) -> PathBuf {
    accounts_root.join(format!("{uin}_threads.json"))
}

/// Parsed content of `path`, `None` when it is missing or not valid. The app ignores an invalid
/// file as well, so it must not block a backup or a restore.
fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let raw = match fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("Không đọc được tệp {}", path.display())),
    };
    let parsed = serde_json::from_slice(&raw);
    if parsed.is_err() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        crate::logger::log_error("backup_extras::read", &format!("{name} is not valid, skipped"));
    }
    Ok(parsed.ok())
}

fn is_enabled(settings: &Map<String, Value>) -> bool {
    let text = |key: &str| settings.get(key).and_then(Value::as_str).unwrap_or_default();
    crate::app_lock::hidden_chat_requires_pin(
        settings.get("hidden_chat_pin_enabled").and_then(Value::as_bool).unwrap_or(false),
        text("hidden_chat_pin_salt"),
        text("hidden_chat_pin_hash"),
    )
}

impl Extras {
    /// Read what belongs to `uin` on this machine. Unread counters are left out: read state comes
    /// from the database and the server. Settings saved before the per-account maps existed belong
    /// to the only account.
    pub(crate) fn collect(accounts_root: &Path, uin: &str) -> Result<Self> {
        let data = data_dir(accounts_root);
        let settings: Map<String, Value> = read_json(&data.join(SETTINGS))?.unwrap_or_default();
        let mut extras = Self {
            auto_reply: read_json(&rules_path(accounts_root, uin))?.unwrap_or_default(),
            stickers: read_json(&data.join(STICKERS))?.unwrap_or_default(),
            theme: read_json(&data.join(THEME))?,
            threads: read_json(&threads_path(accounts_root, uin))?.unwrap_or_default(),
            file_store: crate::auto_backup::load(accounts_root, uin).ok().map(|c| c.files).filter(|f| f.has_key()),
            ..Self::default()
        };
        for thread in &mut extras.threads {
            thread.remove("unread");
            thread.insert("messages".into(), Value::Array(Vec::new()));
        }
        let pin: &[&str] = if is_enabled(&settings) { PIN_KEYS } else { &[] };
        for key in SHARED_KEYS.iter().chain(pin) {
            if let Some(value) = settings.get(*key) {
                extras.shared.insert((*key).into(), value.clone());
            }
        }
        let single = !ACCOUNT_KEYS.iter().any(|(map, _)| {
            settings.get(*map).and_then(Value::as_object).is_some_and(|m| !m.is_empty())
        });
        for (map, open) in ACCOUNT_KEYS {
            let own = settings.get(*map).and_then(|m| m.get(uin));
            if let Some(value) = own.or_else(|| settings.get(*open).filter(|_| single)) {
                extras.account.insert((*map).into(), value.clone());
            }
        }
        Ok(extras)
    }

    /// The file store, removed from what is staged in the clear.
    pub(crate) fn take_file_store(&mut self) -> Option<crate::drive_store::FileStore> {
        self.file_store.take()
    }

    /// Friends in the conversation list.
    pub(crate) fn contacts(&self) -> usize {
        let is_friend = |thread: &&Map<String, Value>| {
            thread
                .get("presentation")
                .and_then(|p| p.get("is_friend"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        self.threads.iter().filter(is_friend).count()
    }

    /// Whether the backup held the app's settings.
    pub(crate) fn has_settings(&self) -> bool {
        !self.shared.is_empty() || !self.account.is_empty()
    }

    /// Turn off the rules that are not already answering on this machine: the old machine may
    /// still run them, and both would answer the same message. Returns the rules turned off.
    pub(crate) fn pause_auto_reply(&mut self, accounts_root: &Path, uin: &str) -> Result<usize> {
        let here: Vec<AutoReplyRule> = read_json(&rules_path(accounts_root, uin))?.unwrap_or_default();
        let mut paused = 0;
        for rule in self.auto_reply.iter_mut().filter(|rule| rule.enabled) {
            if !here.iter().any(|own| own.enabled && own.id == rule.id) {
                rule.enabled = false;
                paused += 1;
            }
        }
        Ok(paused)
    }

    /// Put everything in place for `uin`, first copying each file it replaces to `previous`.
    /// Running it again after an interruption gives the same result. The caller swaps the message
    /// database in afterwards, so hidden conversations are hidden before their messages arrive.
    pub(crate) fn apply(&self, accounts_root: &Path, uin: &str, previous: &Path) -> Result<()> {
        let data = data_dir(accounts_root);
        if !self.threads.is_empty() {
            let path = threads_path(accounts_root, uin);
            let mut merged: Vec<Map<String, Value>> = read_json(&path)?.unwrap_or_default();
            add_missing(&mut merged, &self.threads, |t| t.get("id"));
            replace(&path, &merged, previous, THREADS)?;
        }
        if !self.auto_reply.is_empty() {
            let path = rules_path(accounts_root, uin);
            let here: Vec<AutoReplyRule> = read_json(&path)?.unwrap_or_default();
            let mut merged = self.auto_reply.clone();
            merged.extend(here.into_iter().filter(|own| !self.auto_reply.iter().any(|r| r.id == own.id)));
            replace(&path, &merged, previous, crate::api_mcp::AUTOREPLY_FILE)?;
        }
        if !self.stickers.is_empty() {
            let path = data.join(STICKERS);
            let mut merged: Vec<Value> = read_json(&path)?.unwrap_or_default();
            add_missing(&mut merged, &self.stickers, |pack| pack.get("cate_id"));
            replace(&path, &merged, previous, STICKERS)?;
        }
        if let Some(theme) = &self.theme {
            replace(&data.join(THEME), theme, previous, THEME)?;
        }
        if self.has_settings() {
            let path = data.join(SETTINGS);
            let mut settings: Map<String, Value> = read_json(&path)?.unwrap_or_default();
            self.merge_settings(&mut settings, uin);
            replace(&path, &settings, previous, SETTINGS)?;
        }
        Ok(())
    }

    /// A conversation hidden on this machine stays hidden, and a PIN set here stays.
    fn merge_settings(&self, settings: &mut Map<String, Value>, uin: &str) {
        let pin: &[&str] = if is_enabled(settings) { &[] } else { PIN_KEYS };
        for key in SHARED_KEYS.iter().chain(pin) {
            if let Some(value) = self.shared.get(*key) {
                settings.insert((*key).into(), value.clone());
            }
        }
        for (map, _) in ACCOUNT_KEYS {
            let Some(value) = self.account.get(*map) else { continue };
            let entry = settings.entry(*map).or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            let Some(accounts) = entry.as_object_mut() else { continue };
            let mut value = value.clone();
            if let (HIDDEN_BY_UIN, Some(hidden), Some(Value::Array(here))) =
                (*map, value.as_array_mut(), accounts.get(uin))
            {
                let added: Vec<Value> = here.iter().filter(|id| !hidden.contains(id)).cloned().collect();
                hidden.extend(added);
            }
            accounts.insert(uin.into(), value);
        }
    }
}

/// Append the entries of `from` whose key `into` does not have yet.
fn add_missing<T: Clone>(into: &mut Vec<T>, from: &[T], key: impl Fn(&T) -> Option<&Value>) {
    let known: std::collections::HashSet<String> =
        into.iter().filter_map(|item| key(item).map(Value::to_string)).collect();
    let missing = from
        .iter()
        .filter(|item| key(item).is_some_and(|value| !known.contains(&value.to_string())));
    into.extend(missing.cloned());
}

/// Write `value` to `path`. The copy in `previous` is made by the first try only, which alone sees
/// the file as it was before the restore.
fn replace(path: &Path, value: &impl Serialize, previous: &Path, name: &str) -> Result<()> {
    let kept = previous.join(name);
    if path.is_file() && !kept.exists() {
        fs::create_dir_all(previous)?;
        let old = fs::read(path)?;
        crate::data_dir::write_private_atomic(&kept, &old)?;
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    crate::data_dir::write_private_atomic(path, &serde_json::to_vec_pretty(value)?)
        .with_context(|| format!("Không ghi được tệp {}", path.display()))
}
