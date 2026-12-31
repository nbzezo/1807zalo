//! The user's settings, kept in `app_settings.json`.

use std::collections::{HashMap, HashSet};

use crate::ui_core::appearance::{self, ConversationDensity, ThemeStyle, DEFAULT_FONT_CHOICE};
use crate::ui_core::palette::ThemePalette;
use crate::ui_core::scroll_motion::{self, normalized_speed, ScrollSpeeds};
use crate::ui_core::tokens::Rgba;

fn settings_default_true() -> bool {
    true
}

fn settings_default_animation_speed() -> f32 {
    1.0
}

fn default_scroll_speed() -> f32 {
    scroll_motion::DEFAULT_WHEEL_SPEED
}

fn default_trackpad_scroll_speed() -> f32 {
    scroll_motion::DEFAULT_TRACKPAD_SPEED
}

/// Ready answers offered while a call rings.
pub(crate) fn default_quick_reply_items() -> Vec<String> {
    vec![
        "Anh/em đang bận chút, lát gọi lại nhé!".into(),
        "Đang trong cuộc họp, nhắn tin giúp mình nhé.".into(),
        "Hiện không tiện nghe máy, có việc gì gấp không ạ?".into(),
        "Đang ngoài đường ồn quá, lát về mình gọi lại nha.".into(),
    ]
}

/// Filter of one chat folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ChatFolder {
    /// Display name, trimmed and unique.
    pub name: String,
    /// Legacy label names, read only during account migration.
    pub labels: Vec<String>,
    /// Direct conversations only.
    pub only_direct: bool,
    /// Groups only.
    pub only_groups: bool,
    /// Only conversations with unread messages.
    pub only_unread: bool,
    /// Conversations added by hand from the context menu.
    pub thread_ids: Vec<String>,
}

impl ChatFolder {
    pub fn contains(&self, thread_id: &str) -> bool {
        self.thread_ids.iter().any(|id| id == thread_id)
    }

    /// Add or remove a conversation by hand. Returns what to tell the user.
    pub fn assign(&mut self, thread_id: &str, add: bool) -> String {
        if !add {
            self.thread_ids.retain(|id| id != thread_id);
            return format!("Đã bỏ khỏi thư mục hội thoại “{}”", self.name);
        }
        if !self.contains(thread_id) {
            self.thread_ids.push(thread_id.to_owned());
        }
        format!("Đã thêm vào thư mục hội thoại “{}”", self.name)
    }
}

/// Display mode for the floating notification bubble near the system tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TrayBubbleMode {
    /// Rich corner chat bubble with sender name, message preview, and quick reply.
    #[default]
    Full,
    /// Compact single-line count notice ("Có n tin nhắn mới") without message content.
    Simple,
    /// Disable the tray notification bubble completely so it never overlaps other windows.
    Off,
}

impl TrayBubbleMode {
    /// Vietnamese option title shown in the Notifications settings panel.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Full => "Bong bóng chat đầy đủ",
            Self::Simple => "Thông báo đơn giản (Có n tin nhắn mới)",
            Self::Off => "Tắt bong bóng ở khay hệ thống",
        }
    }

    /// Vietnamese description explaining how the mode behaves.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Full => {
                "Hiển thị bong bóng xem trước người gửi, nội dung tin nhắn và trả lời nhanh"
            }
            Self::Simple => {
                "Chỉ hiển thị thông báo gọn nhẹ dạng \"Có n tin nhắn mới\", ẩn nội dung tin nhắn"
            }
            Self::Off => {
                "Không hiển thị bong bóng nổi ở khay hệ thống để tránh đè lên các màn hình khác"
            }
        }
    }
}

/// Format the simple count-only tray notification text ("Có n tin nhắn mới").
pub(crate) fn format_simple_tray_notification(unread_total: usize) -> String {
    let count = unread_total.max(1);
    format!("Có {count} tin nhắn mới")
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub show_all_contacts: bool,
    pub(crate) language: String,
    pub(crate) close_to_tray: bool,
    pub(crate) remember_login: bool,
    pub(crate) download_dir: String,
    /// Folder last picked in the "save as" dialog of a received file.
    pub(crate) last_save_dir: String,
    #[serde(default)]
    pub(crate) storage_root: String,
    /// Target language code of message translation (vi/en/zh/ja/ko…); vi by default.
    pub(crate) translate_target: String,
    pub(crate) show_birthday: String,
    pub(crate) show_online_status: bool,
    pub(crate) show_seen_status: bool,
    pub(crate) allow_message_from: String,
    pub(crate) block_typing: bool,
    pub(crate) block_seen: bool,
    pub(crate) allow_call_from: String,
    pub(crate) allow_search_by_phone: bool,
    pub(crate) friend_src_qr: bool,
    pub(crate) friend_src_group: bool,
    pub(crate) friend_src_card: bool,
    pub(crate) theme_mode: String, // "light" | "dark" | "system"
    /// Look of the interface, in every mode.
    #[serde(default)]
    pub(crate) theme_style: ThemeStyle,
    pub(crate) use_avatar_as_wallpaper: bool,
    pub(crate) font_family: String,
    /// One-time move of the old bundled-font default to the system font (see `appearance`).
    #[serde(default)]
    pub(crate) font_default_migrated: bool,
    #[serde(default)]
    pub(crate) conversation_density: ConversationDensity,
    pub(crate) font_scale: f32,
    #[serde(default = "default_scroll_speed")]
    pub(crate) scroll_speed: f32,
    #[serde(default = "default_trackpad_scroll_speed")]
    pub(crate) trackpad_scroll_speed: f32,
    #[serde(default = "settings_default_true")]
    pub(crate) animations_enabled: bool,
    #[serde(default = "settings_default_animation_speed")]
    pub(crate) animation_speed: f32,
    pub(crate) custom_primary_color: Option<String>,
    pub(crate) custom_accent_color: Option<String>,
    pub(crate) custom_bubble_out_bg: Option<String>,
    pub(crate) custom_bubble_in_bg: Option<String>,
    pub(crate) enable_notifications: bool,
    pub(crate) play_notification_sound: bool,
    /// Load link previews from sites outside Zalo without a click.
    #[serde(default = "settings_default_true")]
    pub(crate) auto_load_external_previews: bool,
    #[serde(default)]
    pub(crate) tray_bubble_mode: TrayBubbleMode,
    pub(crate) quick_messages_enabled: bool,
    pub(crate) quick_reply_enabled: bool,
    pub(crate) quick_reply_items: Vec<String>,
    #[serde(skip)]
    pub(crate) quick_reply_draft: String,
    pub hidden_chat_pin_enabled: bool,
    #[serde(default)]
    pub hidden_chat_pin_salt: String,
    #[serde(default)]
    pub hidden_chat_pin_hash: String,
    pub split_priority_inbox: bool,
    #[serde(default)]
    pub(crate) split_priority_inbox_by_uin: HashMap<String, bool>,
    #[serde(default)]
    pub(crate) feed_enabled_by_uin: HashMap<String, bool>,
    pub(crate) excel_paste_mode: String, // "image" | "text" | "ask"
    #[serde(default = "settings_default_true")]
    pub(crate) render_markdown: bool,
    #[serde(default = "settings_default_true")]
    pub(crate) zalo_single_star_bold: bool,
    pub(crate) double_click_to_reply: bool,
    pub(crate) show_typing_indicator: bool,
    pub(crate) send_message_key: String, // "enter" | "cmd_enter"
    pub(crate) suggest_stickers_while_typing: bool,
    pub(crate) suggest_mentions: bool,
    pub(crate) enable_gif_search: bool,
    pub(crate) enable_sticker_keyword_search: bool,
    pub(crate) selected_mic_device: String,
    pub(crate) selected_camera_device: String,
    pub(crate) mic_gain_percent: u32,
    /// Remove the speaker's echo from the microphone during calls.
    #[serde(default)]
    pub(crate) echo_cancellation: bool,
    /// Record every call to an MP3 file under the account's media folder.
    #[serde(default)]
    pub(crate) auto_record_calls: bool,
    pub pinned_threads: Vec<String>,
    pub(crate) muted_threads: HashMap<String, i64>,
    pub hidden_threads: HashSet<String>,
    /// Label of a conversation, set by hand from the context menu.
    #[serde(default)]
    pub thread_labels: HashMap<String, String>,
    #[serde(default)]
    pub chat_folders: Vec<ChatFolder>,
    /// Folder in use; empty shows every conversation.
    #[serde(default)]
    pub active_chat_folder: String,
    #[serde(default)]
    pub(crate) pinned_threads_by_uin: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub(crate) muted_threads_by_uin: HashMap<String, HashMap<String, i64>>,
    #[serde(default)]
    pub(crate) hidden_threads_by_uin: HashMap<String, HashSet<String>>,
    #[serde(default)]
    pub(crate) thread_labels_by_uin: HashMap<String, HashMap<String, String>>,
    #[serde(default)]
    pub(crate) chat_folders_by_uin: HashMap<String, Vec<ChatFolder>>,
    #[serde(default)]
    pub(crate) active_chat_folder_by_uin: HashMap<String, String>,
    /// Names the user gave to conversations, by account.
    #[serde(default)]
    pub own_names_by_uin: HashMap<String, super::model::own_names::OwnNames>,
    /// Contacts of the imported address book show the name it gives them before their Zalo name.
    #[serde(default)]
    pub prefer_phone_book_names: bool,
    pub(crate) auto_check_updates: bool,
    /// Download a new release in the background and ask only before installing it.
    #[serde(default = "settings_default_true")]
    pub auto_download_updates: bool,
    #[serde(default)]
    pub(crate) receive_beta_updates: bool,
    pub(crate) skipped_update_version: String,
    #[serde(default)]
    pub(crate) release_notes_cache: Vec<crate::release_notes::CachedRelease>,
    /// Column widths of the task table per account, by `TaskColumn::index`; an account with
    /// none keeps the defaults.
    pub(crate) task_column_widths_by_uin: HashMap<String, Vec<u16>>,
    #[serde(default)]
    pub(crate) viewed_release_versions: HashSet<String>,
    pub(crate) proxy_url: String,
    pub(crate) multi_profile_name: String,
    /// LLM endpoint (OpenAI-compatible); empty falls back to opencode.json or a local Ollama.
    #[serde(default)]
    pub(crate) llm_base_url: String,
    #[serde(default, with = "crate::auth::stored_key")]
    pub(crate) llm_api_key: String,
    #[serde(default)]
    pub(crate) llm_model: String,
    #[serde(default)]
    pub(crate) print_options: crate::image_print::PrintOptions,
    pub(crate) info_drawer_open: bool,
    /// A document goes to Google Docs without a question first.
    #[serde(default)]
    pub(crate) google_docs_unasked: bool,
    /// The Cloud conversation shows as folders ("Kho") instead of messages.
    pub(crate) cloud_library_view: bool,
    /// User collapsed the labeled source list into the icon rail (wide windows only).
    pub(crate) nav_collapsed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_dl = std::env::var("USERPROFILE")
            .ok()
            .map(|p| format!(r"{p}\Downloads\Zalo Received Files"))
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .map(|h| format!("{h}/Downloads/Zalo Received Files"))
            })
            .unwrap_or_else(|| "Downloads/Zalo Received Files".into());
        Self {
            show_all_contacts: false,
            language: "Tiếng Việt".into(),
            close_to_tray: true,
            remember_login: true,
            download_dir: default_dl,
            last_save_dir: String::new(),
            storage_root: String::new(),
            translate_target: "vi".into(),
            show_birthday: "Không hiện".into(),
            show_online_status: true,
            show_seen_status: true,
            block_typing: false,
            block_seen: false,
            allow_message_from: "Tất cả mọi người".into(),
            allow_call_from: "Bạn bè và người lạ từng liên hệ".into(),
            allow_search_by_phone: true,
            friend_src_qr: true,
            friend_src_group: true,
            friend_src_card: true,
            theme_mode: "dark".into(),
            theme_style: ThemeStyle::Classic,
            use_avatar_as_wallpaper: false,
            font_family: DEFAULT_FONT_CHOICE.into(),
            font_default_migrated: true,
            conversation_density: ConversationDensity::Standard,
            font_scale: 1.0,
            scroll_speed: default_scroll_speed(),
            trackpad_scroll_speed: default_trackpad_scroll_speed(),
            animations_enabled: true,
            animation_speed: 1.0,
            custom_primary_color: None,
            custom_accent_color: None,
            custom_bubble_out_bg: None,
            custom_bubble_in_bg: None,
            enable_notifications: true,
            play_notification_sound: true,
            auto_load_external_previews: true,
            tray_bubble_mode: TrayBubbleMode::Full,
            quick_messages_enabled: true,
            quick_reply_enabled: true,
            quick_reply_items: default_quick_reply_items(),
            quick_reply_draft: String::new(),
            hidden_chat_pin_enabled: false,
            hidden_chat_pin_salt: String::new(),
            hidden_chat_pin_hash: String::new(),
            split_priority_inbox: false,
            split_priority_inbox_by_uin: HashMap::new(),
            feed_enabled_by_uin: HashMap::new(),
            excel_paste_mode: "ask".into(),
            render_markdown: true,
            zalo_single_star_bold: true,
            double_click_to_reply: true,
            show_typing_indicator: true,
            send_message_key: "enter".into(),
            suggest_stickers_while_typing: true,
            suggest_mentions: true,
            enable_gif_search: true,
            enable_sticker_keyword_search: true,
            selected_mic_device: String::new(),
            selected_camera_device: String::new(),
            mic_gain_percent: 100,
            echo_cancellation: false,
            auto_record_calls: false,
            pinned_threads: Vec::new(),
            muted_threads: HashMap::new(),
            hidden_threads: HashSet::new(),
            thread_labels: HashMap::new(),
            chat_folders: Vec::new(),
            active_chat_folder: String::new(),
            pinned_threads_by_uin: HashMap::new(),
            muted_threads_by_uin: HashMap::new(),
            hidden_threads_by_uin: HashMap::new(),
            thread_labels_by_uin: HashMap::new(),
            chat_folders_by_uin: HashMap::new(),
            active_chat_folder_by_uin: HashMap::new(),
            own_names_by_uin: HashMap::new(),
            prefer_phone_book_names: false,
            auto_check_updates: true,
            auto_download_updates: true,
            receive_beta_updates: false,
            skipped_update_version: String::new(),
            release_notes_cache: Vec::new(),
            task_column_widths_by_uin: HashMap::new(),
            viewed_release_versions: HashSet::new(),
            proxy_url: String::new(),
            multi_profile_name: "acc2".into(),
            llm_base_url: String::new(),
            llm_api_key: String::new(),
            llm_model: String::new(),
            print_options: crate::image_print::PrintOptions::default(),
            google_docs_unasked: false,
            info_drawer_open: false,
            cloud_library_view: false,
            nav_collapsed: false,
        }
    }
}

impl AppSettings {
    /// Whether stickers are suggested for the text being typed.
    pub fn suggests_stickers(&self) -> bool {
        self.suggest_stickers_while_typing && self.enable_sticker_keyword_search
    }

    pub(crate) fn normalized_font_scale(&self) -> f32 {
        if self.font_scale.is_nan() || self.font_scale.is_infinite() || self.font_scale <= 0.0 {
            1.0
        } else {
            self.font_scale.clamp(0.5, 3.0)
        }
    }

    pub(crate) fn normalized_animation_speed(&self) -> f32 {
        if !self.animation_speed.is_finite() || self.animation_speed <= 0.0 {
            1.0
        } else {
            self.animation_speed.clamp(0.5, 2.0)
        }
    }

    pub fn scroll_speeds(&self) -> ScrollSpeeds {
        ScrollSpeeds {
            wheel: normalized_speed(self.scroll_speed, default_scroll_speed()),
            trackpad: normalized_speed(self.trackpad_scroll_speed, default_trackpad_scroll_speed()),
        }
    }

    pub(crate) fn has_hidden_chat_pin(&self) -> bool {
        crate::app_lock::hidden_chat_requires_pin(
            self.hidden_chat_pin_enabled,
            &self.hidden_chat_pin_salt,
            &self.hidden_chat_pin_hash,
        )
    }

    pub(crate) fn normalize_muted_threads_at(&mut self, now_unix: i64) {
        crate::unread::normalize_muted_threads(&mut self.muted_threads, now_unix);
    }

    /// The built-in palette of the chosen style with the changes from `theme.json` and the user's own colors.
    pub fn palette(&self, dark: bool) -> ThemePalette<Rgba> {
        let mut palette = ThemePalette::<Rgba>::load_with_custom_override(dark, self.theme_style);
        palette.apply_custom_colors(
            self.custom_primary_color.as_deref(),
            self.custom_accent_color.as_deref(),
            self.custom_bubble_out_bg.as_deref(),
            self.custom_bubble_in_bg.as_deref(),
        );
        palette
    }

    /// Read settings written by any version. A value this version does not know, as in settings
    /// restored from a newer app, falls back to its default alone instead of losing the rest.
    fn parse(raw: &str) -> serde_json::Result<Self> {
        let error = match serde_json::from_str(raw) {
            Ok(settings) => return Ok(settings),
            Err(error) => error,
        };
        let Ok(saved) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw) else {
            return Err(error);
        };
        let mut known = serde_json::Map::new();
        for (key, value) in saved {
            let one = serde_json::Map::from_iter([(key.clone(), value.clone())]);
            if serde_json::from_value::<Self>(one.into()).is_ok() {
                known.insert(key, value);
            }
        }
        serde_json::from_value(known.into())
    }

    pub(crate) fn load() -> Self {
        let raw = std::fs::read_to_string("app_settings.json").ok();
        let first_run = raw.is_none();
        let mut settings = raw
            .and_then(|s| Self::parse(&s).ok())
            .unwrap_or_default();
        if first_run {
            settings.animations_enabled = crate::system_motion::default_animations_enabled(
                crate::system_motion::os_reduce_motion(),
            );
        }
        settings.pinned_threads =
            crate::chat::sanitize_pinned_thread_ids(&settings.pinned_threads);
        settings.normalize_muted_threads_at(crate::login::unix_now());
        let (font_family, migrated) = appearance::migrate_font_choice(
            &settings.font_family,
            settings.font_default_migrated,
        );
        settings.font_family = font_family;
        settings.font_default_migrated = migrated;
        crate::storage_manager::set_storage_root(&settings.storage_root);
        crate::external_media::set_auto_load_external(settings.auto_load_external_previews);
        if let Ok(Some(release)) = crate::release_notes::load_installed(std::path::Path::new("."), env!("CARGO_PKG_VERSION")) {
            settings.release_notes_cache.retain(|cached| cached.version != release.version);
            settings.release_notes_cache.push(release);
        }
        settings
    }


    /// Hand the settings that work outside the window to the parts of the app that obey them: what
    /// is not told to others, the devices of calls and the channel of updates. Each frontend does this when it starts.
    pub fn apply_to_process(&self) {
        crate::session::set_privacy_blocker(self.block_typing, self.block_seen);
        crate::media::set_selected_mic_device(&self.selected_mic_device);
        crate::media::set_selected_camera_device(&self.selected_camera_device);
        crate::media::set_mic_gain_percent(self.mic_gain_percent);
        crate::echo_cancel::set_enabled(self.echo_cancellation);
        crate::call_recording::set_auto_record(self.auto_record_calls);
        super::worker::set_receive_beta_updates(self.receive_beta_updates);
    }

    pub(crate) fn save_account_preferences(&mut self, uin: &str) {
        if !crate::account_manager::is_safe_uin(uin) {
            return;
        }
        let uin_key = uin.to_owned();
        self.pinned_threads = crate::chat::sanitize_pinned_thread_ids(&self.pinned_threads);
        self.pinned_threads_by_uin
            .insert(uin_key.clone(), self.pinned_threads.clone());
        self.muted_threads_by_uin
            .insert(uin_key.clone(), self.muted_threads.clone());
        self.hidden_threads_by_uin
            .insert(uin_key.clone(), self.hidden_threads.clone());
        self.thread_labels_by_uin
            .insert(uin_key.clone(), self.thread_labels.clone());
        self.chat_folders_by_uin
            .insert(uin_key.clone(), self.chat_folders.clone());
        self.active_chat_folder_by_uin
            .insert(uin_key, self.active_chat_folder.clone());
    }

    pub(crate) fn switch_account_preferences(
        &mut self,
        prev_uin: Option<&str>,
        next_uin: &str,
        now_unix: i64,
    ) {
        if let Some(prev) = prev_uin.filter(|u| crate::account_manager::is_safe_uin(u) && *u != next_uin) {
            self.save_account_preferences(prev);
        }
        if crate::account_manager::is_safe_uin(next_uin) {
            let has_saved = self.pinned_threads_by_uin.contains_key(next_uin)
                || self.muted_threads_by_uin.contains_key(next_uin)
                || self.hidden_threads_by_uin.contains_key(next_uin)
                || self.thread_labels_by_uin.contains_key(next_uin)
                || self.chat_folders_by_uin.contains_key(next_uin)
                || self.active_chat_folder_by_uin.contains_key(next_uin);
            let all_maps_empty = self.pinned_threads_by_uin.is_empty()
                && self.muted_threads_by_uin.is_empty()
                && self.hidden_threads_by_uin.is_empty()
                && self.thread_labels_by_uin.is_empty()
                && self.chat_folders_by_uin.is_empty()
                && self.active_chat_folder_by_uin.is_empty();
            if has_saved {
                self.pinned_threads = self
                    .pinned_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.muted_threads = self
                    .muted_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.hidden_threads = self
                    .hidden_threads_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.thread_labels = self
                    .thread_labels_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.chat_folders = self
                    .chat_folders_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
                self.active_chat_folder = self
                    .active_chat_folder_by_uin
                    .get(next_uin)
                    .cloned()
                    .unwrap_or_default();
            } else if prev_uin.is_none() && all_maps_empty {
                self.save_account_preferences(next_uin);
            } else {
                self.pinned_threads.clear();
                self.muted_threads.clear();
                self.hidden_threads.clear();
                self.thread_labels.clear();
                self.chat_folders.clear();
                self.active_chat_folder.clear();
                self.save_account_preferences(next_uin);
            }
        } else {
            self.pinned_threads.clear();
            self.muted_threads.clear();
            self.hidden_threads.clear();
            self.thread_labels.clear();
            self.chat_folders.clear();
            self.active_chat_folder.clear();
        }
        self.pinned_threads = crate::chat::sanitize_pinned_thread_ids(&self.pinned_threads);
        self.normalize_muted_threads_at(now_unix);
    }

    /// Give `session` the proxy of these settings, or take over the one it was saved with.
    pub(crate) fn share_proxy_with(&mut self, session: &mut crate::session::Session) {
        match &session.proxy_url {
            None if !self.proxy_url.trim().is_empty() => {
                let _ = session.restore_proxy(&self.proxy_url);
            }
            Some(url) if self.proxy_url.trim().is_empty() => self.proxy_url.clone_from(url),
            _ => {}
        }
    }

    pub(crate) fn save(&self) {
        let mut to_save = self.clone();
        let active_uin = crate::account_manager::active_uin();
        if crate::account_manager::is_safe_uin(&active_uin) {
            to_save.save_account_preferences(&active_uin);
        }
        to_save.save_global();
    }

    pub(crate) fn save_global(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            #[cfg(windows)]
            super::worker::save_app_settings(json);
            #[cfg(not(windows))]
            let _ = crate::data_dir::write_private_atomic(std::path::Path::new("app_settings.json"), json.as_bytes());
        }
    }
}

/// Apply an account preference switch on serialized `AppSettings` JSON and return the updated JSON.
pub fn switch_account_settings_json(
    settings_json: &str,
    prev_uin: Option<&str>,
    next_uin: &str,
    now_unix: i64,
) -> serde_json::Result<String> {
    let mut settings = AppSettings::parse(settings_json)?;
    settings.switch_account_preferences(prev_uin, next_uin, now_unix);
    serde_json::to_string(&settings)
}
