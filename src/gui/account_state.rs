//! Account-scoped GUI state. `reset_account_scoped_state` resets each group by assigning its
//! `Default`, so a field added to a group is reset without editing the reset function. State
//! whose reset must keep a sequence counter or a cache capacity stays in `ZaloGuiApp`.

use super::*;
use crate::app_core::model::group_invite::GroupInvite;

/// Every account-scoped group, one per `ResetGroup` that only holds plain state.
#[derive(Default)]
pub(crate) struct AccountState {
    pub(super) thread_data: ThreadDataState,
    pub(super) workspace: GroupWorkspaceState,
    pub(super) dialogs: OpenDialogsState,
    pub(super) profile: AccountProfileState,
    pub(super) saved: SavedScheduledState,
    pub(super) composer: ComposerState,
    pub(super) drafts: composer::Drafts,
    /// "Kho" view of the Cloud conversation; cleared with the thread data.
    pub(super) cloud_library: cloud_library::CloudLibraryState,
}

/// The composer, with the preview textures of its files.
pub(super) type ComposerState = composer::Composer<egui::TextureHandle>;

pub(super) type Removals = crate::app_core::model::removal::Removals<egui::TextureHandle>;

/// Saved messages, scheduled messages and reminders.
#[derive(Default)]
pub(crate) struct SavedScheduledState {
    pub(crate) saved_items: Vec<crate::store::SavedItem>,
    pub(crate) saved_note_drafts: std::collections::HashMap<String, String>,
    pub(crate) saved_due_drafts: std::collections::HashMap<String, String>,
    pub(super) planned: crate::app_core::model::planned::Planned,
}

/// Server-side account data that survives a local wipe.
#[derive(Default)]
pub(crate) struct AccountProfileState {
    pub(super) friend_ids: HashSet<String>,
    pub(super) send2me_id: String,
    pub(super) shared_labels: shared_labels::SharedLabelsUi,
}

/// Dialogs, pickers and pending actions that point at one account's data.
#[derive(Default)]
pub(crate) struct OpenDialogsState {
    /// The message being shared.
    pub(super) share: Option<crate::app_core::model::message_actions::Share>,
    pub(super) mention_profile_sheet: Option<crate::app_core::model::profile_sheet::ProfileSheet>,
    /// (thread id, message id) whose reaction list is open.
    pub(super) reactions_dialog: Option<(String, String)>,
    /// Selected reaction type tab in that dialog (None = all).
    pub(super) reactions_tab: Option<i32>,
    pub(super) image_viewer: Option<ImageViewerModal>,
    pub(super) image_print_modal: Option<ImagePrintModal>,
    pub(super) videos: Videos,
    pub(super) doc_viewer: Option<std::sync::Arc<crate::ui_core::document_viewer::Document>>,
    pub(super) pending_delete_thread: Option<DeleteQuestion>,
    /// Conversations and histories whose local delete has not reported yet.
    pub(super) removals: Removals,
    pub(super) pending_leave_group: Option<LeaveQuestion>,
    /// "Thêm thành viên" picker of a group.
    pub(super) group_invite: Option<GroupInvite>,
    /// Modal lịch sử sửa đang mở (msg_id, text hiện tại) (WaveA3).
    pub(crate) edit_history_open: Option<(String, String)>,
    /// Tin đang chọn nhắc (picker nhanh: thread_id, msg_id, preview) (WaveA1).
    pub(super) remind_pick_msg: Option<(String, String, String)>,
    pub(super) remind_custom_input: String,
    pub(super) schedule_modal_open: bool,
    /// Schedule and reminder writes queued and not back yet. Their buttons wait meanwhile, so
    /// a second click cannot queue the same message or reminder twice.
    pub(super) store_writes_in_flight: usize,
    pub(super) phone: crate::app_core::model::phone_lookup::PhoneLookup,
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
#[derive(Default)]
pub(crate) struct GroupWorkspaceState {
    /// Messages picked in multi-select mode (batch delete); `None` when the mode is off.
    pub(super) message_selection: Option<crate::message_selection::MessageSelection>,
    /// Notes, watched words and numbers of the groups.
    pub(super) groups: crate::app_core::model::group_workspace::GroupWorkspace,
    /// Toast tóm tắt nhóm chờ hiển thị sau khi vẽ xong workspace (tránh borrow ui).
    pub(super) group_summary_pending: Option<String>,
    /// Nhảy tới tin khớp chờ thực hiện sau khi vẽ xong workspace.
    pub(super) group_jump_pending: Option<(String, String)>,
    /// Scripts of the conversations and the panel that shows them.
    pub(super) scripts: crate::app_core::model::thread_scripts::ThreadScripts,
    pub(super) doc_viewer_textures: Option<(String, Vec<TextureHandle>)>,
}
