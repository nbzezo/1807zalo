//! Account-scoped GUI state. `reset_account_scoped_state` resets each group by assigning its
//! `Default`, so a field added to a group is reset without editing the reset function. State
//! whose reset must keep a sequence counter or a cache capacity stays in `ZaloGuiApp`.

use super::*;

/// Every account-scoped group, one per `ResetGroup` that only holds plain state.
#[derive(Default)]
pub(crate) struct AccountState {
    pub(super) thread_data: ThreadDataState,
    pub(super) workspace: GroupWorkspaceState,
    pub(super) dialogs: OpenDialogsState,
    pub(super) profile: AccountProfileState,
    pub(super) saved: SavedScheduledState,
    pub(super) composer: ComposerState,
    pub(super) drafts: DraftsState,
    /// "Kho" view of the Cloud conversation; cleared with the thread data.
    pub(super) cloud_library: cloud_library::CloudLibraryState,
    /// Imported address book; cleared with the thread data and read again on demand.
    pub(super) phone_book: phone_book::PhoneBookState,
}

/// Composer drafts per conversation.
#[derive(Default)]
pub(crate) struct DraftsState {
    /// Nháp composer theo hội thoại (WaveA1): thread_id → text. Persist SQLite bảng `drafts`.
    pub(super) draft_map: HashMap<String, String>,
    /// reply_to đang treo theo hội thoại (WaveA1): thread_id → msg_id được trả lời.
    pub(super) draft_reply_map: HashMap<String, String>,
    /// Thread đang có nháp (cache từ `list_draft_threads`, để vẽ badge "nháp") (WaveA1).
    pub(super) draft_threads: HashSet<String>,
}

/// The composer: text, reply target, attachments, edit target, mentions, voice recording.
#[derive(Default)]
pub(crate) struct ComposerState {
    pub(super) loading_link_previews: HashSet<String>,
    pub(super) input_message: String,
    pub(super) replying_to: Option<ChatMessage>,
    /// Composer attachment queue (paste, drop, pickers, screenshots), capped at
    /// [`attachments::MAX_PENDING_ATTACHMENTS`].
    pub(super) pending_attachments: Vec<attachments::PendingAttachment>,
    /// Tin đang sửa (WaveA3): None = không sửa; Some = editor mở với text cũ.
    pub(crate) editing_message: Option<EditingMessage>,
    pub(super) confirmed_mentions: mention_draft::MentionDraft,
    pub(super) dismissed_mention_suggest_for: Option<String>,
    pub(super) composer_mention_selected: usize,
    pub(super) composer_sticker_selected: Option<usize>,
    pub(crate) voice_recorder: Option<crate::audio::VoiceRecorder>,
    pub(super) last_typing_sent_at: Option<(String, std::time::Instant)>,
}

/// Saved messages, scheduled messages and reminders.
#[derive(Default)]
pub(crate) struct SavedScheduledState {
    pub(crate) saved_items: Vec<crate::store::SavedItem>,
    pub(crate) saved_note_drafts: std::collections::HashMap<String, String>,
    pub(crate) saved_due_drafts: std::collections::HashMap<String, String>,
    pub(super) scheduled_items: Vec<crate::scheduler::ScheduledMessage>,
    pub(super) reminder_items: Vec<crate::store::ReminderItem>,
    /// Reminder tới giờ chờ click nhảy tới tin (toast click → QuoteJump) (WaveA1).
    pub(super) reminder_due_pending: Vec<crate::store::ReminderItem>,
    /// Claimed reminder ids acknowledged only once the banner is really drawn (E7/W3).
    pub(super) reminder_acks: crate::message_reminder_ack::ReminderAcks,
}

/// Server-side account data that survives a local wipe.
#[derive(Default)]
pub(crate) struct AccountProfileState {
    pub(super) friend_ids: HashSet<String>,
    pub(super) send2me_id: String,
    pub(super) shared_labels: shared_labels::SharedLabelsUi,
    pub(super) forward_category: Vec<i64>,
}

/// Dialogs, pickers and pending actions that point at one account's data.
#[derive(Default)]
pub(crate) struct OpenDialogsState {
    pub(super) forward_msg: Option<ChatMessage>,
    pub(super) forward_filter: String,
    pub(super) forward_selected_ids: Vec<String>,
    pub(super) forward_note: String,
    pub(super) mention_profile_sheet: Option<MentionProfileSheet>,
    /// (thread id, message id) whose reaction list is open.
    pub(super) reactions_dialog: Option<(String, String)>,
    /// Selected reaction type tab in that dialog (None = all).
    pub(super) reactions_tab: Option<i32>,
    pub(super) image_viewer: Option<ImageViewerModal>,
    pub(super) image_print_modal: Option<ImagePrintModal>,
    pub(crate) video_player: Option<VideoPlayerModal>,
    /// Popup xem đầy đủ text tài liệu (msg_id, file_name, text).
    pub(super) doc_viewer: Option<(String, String, String)>,
    /// Conversation waiting for delete confirmation: id, name, is_group, last message id and the
    /// scheduled messages it would cancel (`None` when that could not be read).
    pub(super) pending_delete_thread: Option<(String, String, bool, String, Option<usize>)>,
    /// Conversations removed from the list whose local delete has not reported yet.
    pub(super) pending_thread_deletes: HashMap<u64, PendingThreadDelete>,
    pub(super) pending_clears: HashMap<u64, PendingClear>,
    /// Pending confirmation before leaving a group (`(idx, group_id, group_name)`).
    pub(crate) pending_leave_group: Option<(usize, String, String)>,
    /// "Thêm thành viên" picker of a group.
    pub(crate) group_invite: Option<super::group_invite::GroupInviteUi>,
    /// Modal lịch sử sửa đang mở (msg_id, text hiện tại) (WaveA3).
    pub(crate) edit_history_open: Option<(String, String)>,
    /// Tin đang chọn nhắc (picker nhanh: thread_id, msg_id, preview) (WaveA1).
    pub(super) remind_pick_msg: Option<(String, String, String)>,
    pub(super) remind_custom_open: bool,
    pub(super) remind_custom_input: String,
    pub(super) schedule_modal_open: bool,
    pub(super) schedule_editing_id: Option<i64>,
    /// Schedule and reminder writes queued and not back yet. Their buttons wait meanwhile, so
    /// a second click cannot queue the same message or reminder twice.
    pub(super) store_writes_in_flight: usize,
    pub(super) phone_modal_open: bool,
    pub(super) phone_lookup_loading: bool,
    pub(super) phone_lookup_result: Option<crate::chat::PhoneLookupResult>,
    pub(super) phone_lookup_error: Option<String>,
    /// Thread id picked in the quick switcher, opened by the sidebar on its next pass.
    pub(super) quick_switch_pick: Option<String>,
    pub(super) in_chat_search_open: bool,
    pub(super) in_chat_search_query: String,
    /// Screen-reader announcement for the latest incoming message and when it was queued (PR-11).
    pub(super) a11y_live_message: Option<(String, std::time::Instant)>,
    /// "Xoá dữ liệu tin nhắn cục bộ" is pending confirmation (#21).
    pub(super) wipe_confirm_open: bool,
    /// "Đăng xuất" is pending confirmation (#130).
    pub(crate) logout_confirm_open: bool,
    pub(super) search_query: String,
    pub(crate) unlocked_hidden_threads: HashSet<String>,
    pub(crate) hidden_pin_modal: Option<HiddenPinModalState>,
    pub(crate) hidden_pin_search_cache: (String, bool),
}

/// Group workspace (notes, watch, stats, scripts) and document preview state.
pub(crate) struct GroupWorkspaceState {
    /// Messages picked in multi-select mode (batch delete); `None` when the mode is off.
    pub(super) message_selection: Option<crate::message_selection::MessageSelection>,
    /// Group Workspace: ghi chú đang sửa theo thread (thread_id → text).
    pub(super) group_note_drafts: HashMap<String, String>,
    /// Thread đã nạp ghi chú từ SQLite (tránh đọc lại mỗi frame).
    pub(super) group_note_loaded: HashSet<String>,
    /// Lần sửa ghi chú cuối (thread_id → instant) để auto-save debounce ~1s.
    /// Giữ pending khi save fail → tick sau thử lại (không mất draft).
    pub(super) group_note_edited_at: HashMap<String, std::time::Instant>,
    /// Mốc save fail gần nhất (thread_id → instant): debounce retry, tránh spam DB.
    pub(super) group_note_save_retry_at: HashMap<String, std::time::Instant>,
    /// Trạng thái lưu ghi chú hiển thị dưới editor ("Đã lưu HH:MM" / "Đang lưu…").
    pub(super) group_note_saved_label: HashMap<String, String>,
    /// Nhóm đang nạp note/watch async (tránh spawn trùng mỗi frame).
    pub(super) group_note_loading: HashSet<String>,
    /// Nhóm nạp note/watch lỗi DB (thread_id → message): editor disable + nút thử lại.
    pub(super) group_note_load_error: HashMap<String, String>,
    /// Từ khóa mới đang nhập trong ô theo dõi (theo thread).
    pub(super) group_watch_inputs: HashMap<String, String>,
    /// Cache keyword DB để render list (thread_id → keywords).
    pub(super) group_watch_cache: HashMap<String, Vec<String>>,
    /// Stats nhóm đang hiển thị (thread_id → (fetched_at, stats)).
    pub(super) group_stats_cache: HashMap<String, (std::time::Instant, crate::group_stats::GroupStats)>,
    /// Nhóm đang tính stats async (tránh spawn trùng mỗi frame).
    pub(super) group_stats_loading: HashSet<String>,
    /// Toast tóm tắt nhóm chờ hiển thị sau khi vẽ xong workspace (tránh borrow ui).
    pub(super) group_summary_pending: Option<String>,
    /// Nhảy tới tin khớp chờ thực hiện sau khi vẽ xong workspace.
    pub(super) group_jump_pending: Option<(String, String)>,
    pub(super) script_list_cache: HashMap<String, Vec<crate::thread_script::ThreadScript>>,
    pub(super) script_logs_cache: HashMap<String, Vec<crate::thread_script::ScriptLog>>,
    pub(super) script_loading_threads: HashSet<String>,
    pub(super) script_editing_id: Option<i64>,
    pub(super) script_name_draft: String,
    pub(super) script_trigger_draft: String,
    pub(super) script_arg_draft: String,
    pub(super) script_code_draft: String,
    pub(super) script_output: String,
    /// Scripts per-thread: tab drawer (0 = list, 1 = editor), script đang sửa, draft code.
    pub(super) script_tab: usize,
    /// Conversation whose script the editor holds (set when the editor is opened).
    pub(super) script_editor_thread: String,
    /// Scripts panels of the conversations not shown (the fields above hold the shown one).
    pub(super) script_panels: crate::script_panel::ScriptPanels,
    pub(super) doc_viewer_textures: Option<(String, Vec<TextureHandle>)>,
    /// msg_id đang tải xem trước (tránh gửi trùng mỗi frame).
    pub(super) doc_preview_loading: HashSet<String>,
    /// msg_id xem trước lỗi (msg_id → message): hiện lỗi + cho thử lại.
    pub(super) doc_preview_errors: HashMap<String, String>,
}

impl Default for GroupWorkspaceState {
    fn default() -> Self {
        Self {
            message_selection: None,
            group_note_drafts: Default::default(),
            group_note_loaded: Default::default(),
            group_note_edited_at: Default::default(),
            group_note_save_retry_at: Default::default(),
            group_note_saved_label: Default::default(),
            group_note_loading: Default::default(),
            group_note_load_error: Default::default(),
            group_watch_inputs: Default::default(),
            group_watch_cache: Default::default(),
            group_stats_cache: Default::default(),
            group_stats_loading: Default::default(),
            group_summary_pending: Default::default(),
            group_jump_pending: Default::default(),
            script_list_cache: Default::default(),
            script_logs_cache: Default::default(),
            script_loading_threads: Default::default(),
            script_editing_id: Default::default(),
            script_name_draft: Default::default(),
            script_trigger_draft: crate::script_panel::DEFAULT_TRIGGER.to_string(),
            script_arg_draft: Default::default(),
            script_code_draft: Default::default(),
            script_output: Default::default(),
            script_tab: Default::default(),
            script_editor_thread: Default::default(),
            script_panels: Default::default(),
            doc_viewer_textures: Default::default(),
            doc_preview_loading: Default::default(),
            doc_preview_errors: Default::default(),
        }
    }
}

/// Conversations, unread state, hydration bookkeeping and per-conversation caches.
#[derive(Default)]
pub(crate) struct ThreadDataState {
    /// Thread batches of the shown account held while a switch is in flight.
    pub(super) switch_held: crate::switch_hold::SwitchHold<GuiEvent>,
    pub(super) threads: Vec<Thread>,
    pub(super) selected_thread_index: usize,
    pub(super) unread_counts: HashMap<String, usize>,
    pub(super) reaction_unread_counts: HashMap<String, usize>,
    /// Newest message id per thread already reported as seen in this session.
    pub(super) seen_sent: HashMap<String, String>,
    /// Message IDs that have already triggered an unread bump/notification in this session (#146).
    pub(super) notified_msg_ids: HashSet<String>,
    /// Event ledger for reaction counts (see `reactions::ReactionInbox`).
    pub(super) reaction_inbox: crate::reactions::ReactionInbox,
    /// `(uin, banner progress)`: persisted so replayed reactions do not re-banner.
    pub(super) reaction_banner_mark: (String, crate::reactions::BannerMark),
    /// Rich corner notification popup for incoming messages
    pub(super) incoming_popup: Option<IncomingPopupState>,
    pub(super) history_reached_start: HashSet<String>,
    /// 1-1 threads whose every stored message is loaded. Older ones exist only on the phone or
    /// in a Zalo PC backup, so asking the server again cannot bring them.
    pub(super) history_local_end: HashSet<String>,
    /// Threads whose initial auto-hydration completed successfully; prevents repeated SQLite/HTTP work on 1-1 DMs.
    pub(super) hydrated_threads: HashSet<String>,
    /// Threads with an in-flight auto-hydration request awaiting worker completion.
    pub(super) hydrating_threads: HashSet<String>,
    pub(super) local_history_request: Option<LocalHistoryRequest>,
    pub(super) local_history_failed: bool,
    pub(super) quote_jump: Option<QuoteJump>,
    /// Threads whose vanish timer was explicitly disabled by the user in this session;
    /// prevents stale in-flight history snapshots from re-enabling the timer during merge.
    pub(super) vanish_user_disabled: HashSet<String>,
    /// Sidebar list cache (query, filter, len, fingerprint, selected, indices, at).
    /// Avoids re-filter+sort (~1300 threads) every repaint (#135).
    pub(super) thread_list_cache: crate::gui::workspace::ThreadListCache,
    pub(crate) typing: crate::typing_state::TypingState,
    pub(super) user_online_map: HashMap<String, (bool, String)>,
    pub(super) friend_status_map: HashMap<String, crate::chat::FriendshipStatus>,
    pub(super) checking_friend_status: HashSet<String>,
    pub(super) group_members_map: HashMap<String, Vec<crate::chat::SidebarMember>>,
    pub(super) fetching_group_members: HashSet<String>,
    /// Group poll cards (session-only), keyed by poll id.
    pub(super) polls: HashMap<String, PollCardState>,
    /// Lịch sử bản cũ đã nạp (msg_id → records) để vẽ modal (WaveA3).
    pub(crate) edit_history_cache: HashMap<String, Vec<crate::store::MessageEditRecord>>,
    pub(super) message_search: crate::message_search::MessageSearch,
}
