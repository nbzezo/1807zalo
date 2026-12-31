pub mod account_bind;
pub mod account_manager;
pub mod account_reset;
/// State and background work shared by the window and the other modes; free of UI-framework types.
pub mod app_core;
/// Application passcode lock config, PBKDF2-HMAC-SHA256 verification, and sleep/idle policy.
pub mod app_lock;
pub mod audio;
pub mod auto_backup;
pub mod background_accounts;
/// Compatibility helpers for Zalo Desktop backup files.
pub mod bank_card;
pub mod backup;
pub mod backup_extras;
/// Temporary local recovery of an authorized Desktop backup key.
pub mod backup_recovery;
pub mod cloud_library;
pub mod call;
pub mod call_card;
pub mod call_library;
pub mod call_playback;
pub mod call_recording;
pub mod camera_capture;
pub mod chat;
pub mod chat_motion;
pub mod clock;
pub mod contact_move;
pub mod crypto;
pub mod doc_preview;
pub mod drive_backup;
pub mod drive_fetch;
pub mod drive_local;
pub mod drive_store;
pub mod drive_sync;
pub mod echo_cancel;
pub mod endpoints;
pub mod event_budget;
pub mod external_media;
pub mod feed;
pub mod file_forward;
pub mod generation_cell;
pub mod google_contacts;
pub mod google_copy;
/// Changes of friendship told by `act_type: "fr"` control events.
pub mod friend_events;
pub mod friend_suggestions;
/// Group membership notices built from `act_type: "group"` control events.
pub mod group_events;
#[cfg(feature = "ui-gpui")]
pub mod gpui_ui;
pub mod history_coverage;
/// "Nhập lịch sử" run off the UI thread.
pub mod history_import;
pub mod history_jump;
pub mod history_sync;
pub mod hydrate_match;
pub mod in_chat_db_search;
pub mod in_chat_filter;
/// Password-encrypted backup and restore of one account.
pub mod linked_devices;
pub mod local_backup;
/// Location parsing, Web Mercator tile math, stitching, and cookieless tile fetching.
pub mod location;
pub mod logger;
pub mod labels;
pub mod phone_sync_marks;
pub mod personal_notes;
pub mod note_blocks;
pub mod note_rich;
pub mod note_filter;
pub mod personal_tasks;
pub mod task_calendar;
pub mod task_lists;
pub mod task_reminders;
pub mod release_notes;
pub mod task_work;
pub mod note_reminders;
pub mod note_reminder_work;
pub mod note_files;
pub mod note_draft;
pub mod login;
pub mod login_attempt;
pub mod login_error;
pub mod media;
pub mod message_edit;
pub mod message_home;
pub mod message_model;
/// Message reminders acknowledged only after the GUI really drew them.
pub mod message_reminder_ack;
/// Debounced message search for the thread list.
pub mod message_search;
/// Exact quoted-message references in loaded conversations.
pub mod member_lookup;
pub mod message_navigation;
/// Local echo of outgoing messages and its delivery states.
pub mod outgoing;
pub mod own_profile;
pub mod outgoing_mentions;
pub mod param_cipher;
/// Batched thread persistence: only changed threads leave the UI thread.
pub mod persist_queue;
pub mod pin_pending;
/// Group poll detail, vote state and request params.
pub mod poll;
pub mod late_recall;
pub mod qr;
pub mod quote_index;
pub mod reactions;
pub mod ringback;
pub mod row_layout;
pub mod seen_receipt;
pub mod shared_reminder;
pub mod session;
/// Machine- and OS-user-bound encrypted envelope storage for session credentials.
pub mod session_vault;
/// One GUI process per data folder: instance lock and "show window" requests.
pub mod single_instance;
pub mod proxy_tunnel;
pub mod download;
pub mod auto_reply;
pub mod outbox;
pub mod send_queue;
pub mod socket;
pub mod connection_state;
pub mod contact_book;
pub mod contact_card;
pub mod contact_import;
/// Pure decisions of the GUI's WebSocket supervisor (identity, cooldown, rejection policy).
pub mod ws_supervisor;
pub mod storage_manager;
pub mod storage_stats;
pub mod store;
pub mod store_migration;
/// Ordered background SQLite writes requested by the UI thread.
pub mod store_jobs;
pub mod db_keeper;
pub mod due_gate;
pub mod store_reads;
pub mod store_writes;
pub mod note_jobs;
/// Pure Sync V2 protobuf decoder, message/conversation normalizer, and bounded decompression.
pub mod sync_proto;
/// Typed, `sync_id`-keyed Sync V2 session state machine and Idle/Active timer engine.
pub mod sync_state;
/// Pure-Rust Sync V2 cryptography matching `libzproto_wasm_bg`.
pub mod sync_v2_crypto;
/// Operating-system UI font discovery for the "follow the computer" font choice.
pub mod system_font;
pub mod system_motion;
/// Display-side Unicode normalization (NFC) for text rendered without a shaper.
pub mod text_norm;
pub mod saved_accounts_cache;
pub mod saved_view;
pub mod thread_delete;
pub mod switch_hold;
pub mod tombstone;
pub mod turn;
pub mod thread_draft;
pub mod thread_version;
pub mod group_admin;
pub mod group_create;
pub mod group_invite;
pub mod group_llm;
pub mod group_stats;
pub mod group_watch;
pub mod tui;
pub mod ui;
pub mod ui_core;
pub mod typing_state;
pub mod unread;
pub mod vn_search;
pub mod zalo_tools;
pub mod voip_log;

/// Writable storage selection and private atomic session writes.
pub mod data_dir;
/// Bounded media downloads, cache isolation, and resource admission.
pub mod media_resources;
/// High-ratio Zstd memory compression and bounded cache eviction helpers.
pub mod mem_compact;
pub mod update_flow;
/// Bounded release downloads and transactional installation.
pub mod updater;
/// Scheduled message queue backed by SQLite (#38, #24).
pub mod scheduler;
/// Local HTTP REST API, MCP JSON-RPC 2.0 server, and auto-reply rules (#35).
pub mod agent;
pub mod api_call;
pub mod api_mcp;
pub mod auth;
pub mod llm;
/// Fire-and-forget OS desktop banners + notification sound for chat events.
/// Shared backend for chat/message/reaction banners
/// (DailyNotifier is intentionally NOT used: its payload is hardcoded generic).
pub mod os_notify;
pub mod privacy_flag;
pub mod poll_slot;
pub mod script_panel;
pub mod thread_script;
pub mod tg_bridge;

/// Native notification authorization without delivery.
pub mod native_notifications;
/// Direct cross-platform image layout and OS printing backend (#277).
pub mod image_print;
pub mod legacy_shortcuts;
#[cfg(windows)]
pub mod autostart;

#[cfg(windows)]
mod clipboard_dib;

pub mod clipboard_image_file;
/// Copy a received picture onto the OS clipboard.
pub mod clipboard_image_copy;
/// Where received attachments were saved, for "Mở thư mục".
pub mod downloaded_files;
/// Multi-select of chat messages for batch delete.
pub mod message_selection;
pub mod note_image;
pub mod note_image_work;
pub mod note_message;
pub mod note_history;
pub mod task_editor;
