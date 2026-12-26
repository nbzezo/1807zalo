//! What background work reports to the frontend, and the channel that carries it.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

use super::desktop::{FolderPick, PickPurpose};
use super::model::stored_list::StoredList;
use super::{attachments, cloud_items, drive_files, feed_lifecycle, UiWaker};
use crate::chat::{ChatMessage, Thread};
use crate::qr::QrLogin;

/// One backup request and its cancellation state shared with the worker.
pub struct BackupOperation {
    pub(crate) account_id: String,
    pub(crate) cancelled: std::sync::atomic::AtomicBool,
}

impl BackupOperation {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What a finished encrypted backup task produced.
pub enum LocalBackupDone {
    /// The user closed the file dialog.
    Dismissed,
    Created(crate::local_backup::BackupSummary),
    Staged(crate::local_backup::RestoreSummary),
    DriveConnected,
    DriveDisconnected { revoked: bool },
    Listed(Vec<crate::auto_backup::BackupCopy>),
    FolderPicked(std::path::PathBuf),
    FilePicked(std::path::PathBuf),
    /// A scheduled run that nobody is waiting for failed; `first` when the one before it did not.
    AutoFailed { error: String, first: bool },
}

/// Identifies the account and cache generation for a restored-media request.
pub struct BackupMediaScope {
    pub(crate) account_id: String,
    pub(crate) generation: u64,
    pub(crate) retired: std::sync::atomic::AtomicBool,
}

impl BackupMediaScope {
    pub(crate) fn is_current(&self) -> bool {
        !self.retired.load(std::sync::atomic::Ordering::SeqCst)
            && self.account_id == crate::account_manager::active_uin()
    }
}

/// Classifies a restored image fetch for the UI's existing retry policy.
pub enum BackupImageError {
    Stale,
    Transient,
    Permanent,
}

/// Request token tying an in-flight local SQLite page load to the selected account, conversation, and epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalHistoryRequest {
    account: String,
    thread_id: String,
    epoch: u64,
    sequence: u64,
    limit: usize,
}

impl LocalHistoryRequest {
    /// The newest messages of a conversation, as many as are loaded for the list.
    pub fn new(account: &str, thread_id: &str, epoch: u64, sequence: u64) -> Self {
        Self {
            account: account.into(),
            thread_id: thread_id.into(),
            epoch,
            sequence,
            limit: crate::store::MessageStore::PRELOAD_MSGS,
        }
    }

    /// Ask for the newest `limit` messages instead.
    #[must_use]
    pub fn up_to(self, limit: usize) -> Self {
        Self { limit, ..self }
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn is_current(
        &self,
        pending: Option<&Self>,
        account: &str,
        thread_id: &str,
        epoch: u64,
    ) -> bool {
        pending == Some(self) && self.targets(account, thread_id, epoch)
    }

    pub(crate) fn targets(&self, account: &str, thread_id: &str, epoch: u64) -> bool {
        self.account == account && self.thread_id == thread_id && self.epoch == epoch
    }

    pub(crate) fn account(&self) -> &str {
        &self.account
    }

    pub(crate) fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }
}

#[derive(Debug, Clone)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_title: String,
    pub release_notes: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: u64,
    pub expected_sha256: Option<String>,
    pub published_at: String,
}

pub enum GuiEvent {
    /// Local delete of a conversation finished (`op_id` matches the GUI's pending delete).
    /// A history clear or a left group's local delete finished.
    LocalThreadCleared {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        kind: crate::persist_queue::ClearKind,
        /// The Vietnamese reason it failed.
        result: Result<(), String>,
        /// Delete marks written (empty on failure).
        tombstone: crate::tombstone::TombstoneRecord,
    },
    LocalThreadDeleted {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        /// Scheduled messages cancelled, or the Vietnamese reason it failed.
        result: Result<usize, String>,
        /// Delete marks written (empty on failure).
        tombstone: crate::tombstone::TombstoneRecord,
    },
    /// The server did not confirm deleting a conversation that is already gone locally.
    ThreadServerDeleteFailed {
        origin: crate::account_manager::AccountStamp,
        op_id: u64,
        thread_id: String,
    },
    /// Result of a Settings folder/file picker run on a background thread.
    SettingsPathPicked {
        uin: String,
        epoch: u64,
        purpose: PickPurpose,
        pick: FolderPick,
    },
    /// Terminal result of a Settings history import run off the UI thread.
    HistoryImportFinished {
        uin: String,
        epoch: u64,
        result: Result<crate::history_import::HistoryImportOutcome, String>,
    },
    /// Terminal response for a Settings authorization action.
    NotificationAuthorization {
        request_id: u64,
        result: Result<
            crate::native_notifications::AuthorizationStatus,
            crate::native_notifications::NotificationError,
        >,
    },
    /// Result of a user-initiated backup file selection.
    BackupFileSelected {
        operation: std::sync::Arc<BackupOperation>,
        path: Option<std::path::PathBuf>,
    },
    /// Result of temporary local backup-key recovery.
    BackupKeyRecovered {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<zeroize::Zeroizing<String>, String>,
    },
    /// Non-sensitive phase update from the importer.
    BackupProgress {
        operation: std::sync::Arc<BackupOperation>,
        phase: String,
    },
    /// Phase update of an encrypted backup or restore.
    /// The scheduled backup of this account should run now; ignored while another task runs, as the
    /// timer asks again a few minutes later.
    AutoBackupDue(String),
    /// News about chat files on Google Drive of account `uin`.
    DriveFiles {
        uin: String,
        event: drive_files::DriveFilesEvent,
    },
    /// The account that just signed in has no history on this machine.
    OfferRestore { uin: String },
    LocalBackupProgress {
        operation: std::sync::Arc<BackupOperation>,
        phase: String,
    },
    /// Terminal response of an encrypted backup or restore.
    LocalBackupFinished {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<LocalBackupDone, String>,
    },
    /// Terminal response for the local backup import.
    BackupImportFinished {
        operation: std::sync::Arc<BackupOperation>,
        result: Result<(crate::backup::BackupImportSummary, Vec<Thread>, bool), String>,
    },
    QrReady {
        qr_login: QrLogin,
        qr_image: image::RgbaImage,
    },
    QrScanned {
        name: String,
    },
    QrFailed(String),
    /// A login progress, failure or success event of one attempt; dropped when consumed if
    /// that attempt was replaced meanwhile (see `accept_login_attempt_event`).
    ForLoginAttempt {
        attempt: crate::login_attempt::LoginTicket,
        event: Box<GuiEvent>,
    },
    LoginSuccess {
        name: String,
        uin: String,
        avatar: Option<String>,
    },
    LoginFailed(crate::login_error::LoginFailure),
    FriendsLoaded {
        account: String,
        epoch: u64,
        ids: HashSet<String>,
    },
    ThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    /// Account- and epoch-scoped thread update emitted by Phone Sync V1/V2 importers.
    SyncThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    StartupThreadsLoaded {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    /// The list for a frontend whose worker does not receive messages.
    StoredListLoaded(Box<StoredList>),
    LocalHistoryLoaded {
        request: LocalHistoryRequest,
        thread: Option<Thread>,
        /// `thread` has every stored message of the conversation.
        complete: bool,
    },
    /// Stored block around a message that was not in RAM (wave 4c.2).
    AroundMessageLoaded {
        request: crate::history_jump::JumpRequest,
        outcome: crate::history_jump::JumpOutcome,
    },
    /// A batch received directly from a live message transport.
    LiveThreadsUpdated {
        account: String,
        epoch: u64,
        threads: Vec<Thread>,
    },
    /// Hydrated historical messages loaded from SQLite/cloud; merged for display without firing live triggers.
    HistoryThreadsLoaded {
        threads: Vec<Thread>,
        account_uin: String,
        epoch: u64,
        /// From a "Tải thêm" click: draw the rows it adds above the open chat's window.
        user_initiated: bool,
        /// Trim the thread below this (`history_sync::history_window_edge`); `None` keeps all.
        window_edge_ts: Option<i64>,
    },
    /// The Windows settings worker completed the queued write.
    #[cfg(windows)]
    SettingsSaveFailed,
    /// The Windows settings worker finished processing queued writes before exit.
    #[cfg(windows)]
    SettingsFlushed,
    MessageSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        text: String,
        msg_id: String,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
    },
    StickerSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        msg_id: String,
        sticker_id: u64,
        cate_id: u64,
        sticker_type: u32,
    },
    AttachmentSent {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg: ChatMessage,
    },
    /// Files resolved by a picker, paste or drop, ready to join the composer queue.
    AttachmentsPrepared {
        origin: crate::account_manager::AccountStamp,
        batch: attachments::PreparedBatch,
    },
    NoteHistory {
        request: crate::note_history::HistoryRequest,
        result: Result<crate::note_history::HistoryReply, String>,
    },
    PersonalTask {
        request: crate::task_work::TaskRequest,
        result: Result<crate::task_work::TaskReply, String>,
    },
    NoteReminderTick {
        account: String,
        epoch: u64,
    },
    NoteReminder {
        request: crate::note_reminder_work::ReminderRequest,
        job: crate::note_reminder_work::ReminderJob,
        result: Result<crate::note_reminder_work::ReminderReply, String>,
    },
    NoteFileResolved {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
        result: Result<std::path::PathBuf, String>,
    },
    NoteImageLoaded {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<image::RgbaImage>,
    },
    NotePreviewsLoaded {
        task: bool,
        permit: crate::note_image_work::ImagePermit,
        account: String,
        nonce: u64,
        images: Vec<(String, image::RgbaImage)>,
        failed: bool,
    },
    NoteAttachmentsPicked {
        task: bool,
        account: String,
        nonce: u64,
        items: Vec<(crate::personal_notes::NoteAttachment, Option<image::RgbaImage>)>,
        errors: Vec<String>,
    },
    StickerImageReady {
        key: String,
        image: image::RgbaImage,
    },
    StickerImageFailed {
        key: String,
        permanent: bool,
    },
    /// A restored image and the permit covering its decoded pixels until the UI consumes them.
    BackupImageFetched {
        scope: std::sync::Arc<BackupMediaScope>,
        key: String,
        result: Result<(image::RgbaImage, tokio::sync::OwnedSemaphorePermit), BackupImageError>,
    },
    ZInstantCardLoaded {
        msg_id: String,
        card: crate::chat::OaRichCard,
    },
    /// Stitched map preview image is ready for GPU texture upload.
    MapImageReady {
        key: String,
        image: image::RgbaImage,
    },
    /// Map preview fetch or decode failed; UI should transition out of loading state.
    MapImageFailed {
        key: String,
        error: String,
    },
    StickerStoreLoaded(Vec<crate::chat::StickerPackInfo>),
    StickerPackItemsLoaded {
        cate_id: u64,
        name: String,
        items: Vec<crate::chat::StickerItem>,
    },
    StickerSearchResults {
        keyword: String,
        items: Vec<crate::chat::StickerItem>,
    },
    StickerSuggestKeywordsLoaded(Vec<String>),
    ComposerStickerSuggestions {
        keyword: String,
        items: Vec<crate::chat::StickerItem>,
    },
    LinkPreviewReady {
        origin: crate::account_manager::AccountStamp,
        meta: crate::chat::LinkMetadata,
    },
    MessageTranslated {
        thread_id: String,
        msg_id: String,
        /// The translated text, or what to tell the user without one.
        result: Result<String, String>,
        /// Generation lúc request được gửi; stale completion bị bỏ qua.
        generation: u64,
    },
    GroupMembersLoaded {
        group_id: String,
        members: Vec<crate::chat::SidebarMember>,
    },
    /// Answer to `WorkerCmd::LookupPhone` for `phone`.
    PhoneLookupFinished {
        origin: crate::account_manager::AccountStamp,
        phone: String,
        result: Result<crate::chat::PhoneLookupResult, String>,
    },
    FriendStatusChecked {
        origin: crate::account_manager::AccountStamp,
        user_id: String,
        status: crate::chat::FriendshipStatus,
        online: Option<(bool, String)>,
        is_oa: bool,
    },
    QuoteSent {
        origin: crate::account_manager::AccountStamp,
        client_message_id: String,
        thread_id: String,
        text: String,
        msg_id: String,
        quoted: ChatMessage,
    },
    Reacted {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
        reaction: String,
    },
    ReactionEventsReceived(Vec<crate::reactions::ReactionEvent>),
    MessageDeleted {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
    },
    MessageRecalled {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        ts: i64,
    },
    /// Sửa tin xong (WaveA3): tin cũ đã recall + tin mới đã gửi.
    /// GUI: thay text cũ = text mới, gắn `edited`, lưu bản cũ vào SQLite.
    MessageEdited {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        old_msg_id: String,
        old_text: String,
        new_text: String,
        new_msg_id: String,
        new_ts: i64,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
    },
    /// An edit stopped at `stage`; `new_text` must be given back to the user.
    EditFailed {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        old_msg_id: String,
        new_text: String,
        mentions: Vec<crate::outgoing_mentions::OutgoingMention>,
        stage: crate::message_edit::EditFailStage,
        reason: String,
    },
    /// Tin nhắn tự xoá đã hết hạn (worker sweep 2s) — apply text biến mất vào GUI.
    VanishExpired {
        thread_id: String,
        expired_ids: Vec<String>,
    },
    /// Worker đã persist vanish xong — apply `VanishSetting` vào thread RAM.
    VanishSettingChanged {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        duration_sec: i64,
        started_at_sec: i64,
    },
    ForwardFinished {
        origin: crate::account_manager::AccountStamp,
        target_name: String,
        error: Option<String>,
    },
    ScreenshotCaptured {
        origin: crate::account_manager::AccountStamp,
        path: std::path::PathBuf,
        width: u32,
        height: u32,
        image: image::RgbaImage,
    },
    /// Typing indicators received by the `origin` activation; dropped for any other.
    TypingEventsReceived {
        origin: crate::account_manager::AccountStamp,
        events: Vec<crate::chat::TypingEvent>,
    },
    /// Seen receipts received by the `origin` activation; dropped for any other, since a thread
    /// id (the peer UID) is shared between accounts.
    SeenEventsReceived {
        origin: crate::account_manager::AccountStamp,
        events: Vec<crate::chat::SeenEvent>,
    },
    SendFailed {
        origin: crate::account_manager::AccountStamp,
        /// Client ID of the send, empty when it has no local echo.
        client_message_id: String,
        delivery: crate::message_model::DeliveryState,
        thread_id: String,
        text: String,
        error: String,
    },
    /// The store writer's answer to restoring an unsent text as its thread's draft (E5).
    OutboxDraftRecovered {
        origin: crate::account_manager::AccountStamp,
        client_id: String,
        thread_id: String,
        text: String,
        result: Result<crate::outbox::Recovery, String>,
    },
    SessionExpired {
        origin: crate::account_manager::AccountStamp,
        reason: String,
    },
    /// The active account's profile was refreshed from the server; not a login.
    SessionRefreshed {
        origin: crate::account_manager::AccountStamp,
        name: String,
        uin: String,
        avatar: Option<String>,
    },
    /// The server could not be reached: the session is intact, show it and retry (#21).
    SessionUnreachable { origin: crate::account_manager::AccountStamp, reason: String },
    /// `zalo_history.db` + `threads_cache.json` were removed on request (#21).
    LocalDataWiped,
    /// The worker refused to wipe local data (queued writes did not finish); nothing was deleted.
    LocalDataWipeFailed(String),
    CallStateChanged(String),
    /// A call-history line (dialled, missed, declined, ended) for `thread_id`, owned by `origin`.
    CallNotice {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        text: String,
        msg_id: String,
    },
    IncomingCall {
        origin: crate::account_manager::AccountStamp,
        call_id: i64,
        caller_id: String,
        caller_name: String,
        is_video: bool,
        is_group: bool,
    },
    CallRejected {
        code: i64,
        reason: String,
    },
    StatusUpdate(String),
    /// How an action on messages (react, recall, delete) ended when no other event tells it.
    MessageActionTold {
        origin: crate::account_manager::AccountStamp,
        text: String,
        failed: bool,
    },
    /// Progress of a send, shown only to the activation that started it.
    SendProgress {
        origin: crate::account_manager::AccountStamp,
        text: String,
    },
    RefreshFinished {
        origin: crate::account_manager::AccountStamp,
        threads: usize,
        messages: usize,
        errors: Vec<String>,
        manual: bool,
    },
    ScheduledListUpdated {
        origin: crate::account_manager::AccountStamp,
    },
    SyncFinished {
        added: usize,
        errors: Vec<String>,
        cancelled: bool,
    },
    UpdateCheckFinished {
        result: Result<UpdateCheckResult, String>,
        silent: bool,
    },
    UpdateDownloadStatus {
        downloading: bool,
        message: String,
    },
    UpdateDownloadProgress {
        downloaded: u64,
        total: u64,
    },
    UpdateAppliedAndRestarting {
        version: String,
        /// Executable the update replaced, started once this process ends.
        program: std::path::PathBuf,
    },
    /// The profile asked for by this account id.
    SocialProfileLoaded(feed_lifecycle::FeedPermit, String, Result<crate::feed::SocialUserProfile, String>),
    SocialAvatarsLoaded(feed_lifecycle::FeedPermit, Result<Vec<crate::feed::FeedMedia>, String>),
    SocialTimelineLoaded(
        feed_lifecycle::FeedPermit,
        Result<
            (
                Vec<crate::feed::SocialUserProfile>,
                Vec<crate::feed::FeedItem>,
            ),
            String,
        >,
    ),
    MuteSnapshotSynced {
        account: String,
        epoch: u64,
        mute_map: HashMap<String, i64>,
    },
    PinnedSnapshotSynced {
        account: String,
        epoch: u64,
        pinned_ids: Vec<String>,
    },
    MuteEventsReceived {
        account: String,
        epoch: u64,
        events: Vec<crate::chat::MuteControlEvent>,
    },
    /// Server-synced `archived_chat_status` setting for the active account.
    ArchivedChatStatusSynced {
        uin: String,
        activation_gen: u64,
        enabled: bool,
    },
    /// Completion event for toggling `split_priority_inbox` (`archivedChatStatus`).
    ArchivedChatStatusUpdated {
        uin: String,
        activation_gen: u64,
        enabled: bool,
        previous: bool,
        op_seq: u64,
        error: Option<String>,
    },
    /// Server-synced archived conversation list snapshot (`/api/archivedchat/list`).
    ArchivedChatListSynced {
        uin: String,
        activation_gen: u64,
        items: Option<Vec<crate::chat::ArchivedChatItem>>,
        version: i64,
    },
    /// Completion event for moving a conversation between "Ưu tiên" and "Khác".
    ArchivedThreadUpdated {
        uin: String,
        activation_gen: u64,
        thread_id: String,
        is_group: bool,
        archived: bool,
        previous_archived: bool,
        op_seq: u64,
        version: i64,
        synced_snapshot: Option<(Vec<crate::chat::ArchivedChatItem>, i64)>,
        error: Option<String>,
    },
    PhoneSyncProgress {
        uin: String,
        progress: f32,
        status: String,
    },
    PhoneSyncFinished {
        uin: String,
        threads: Vec<Thread>,
        protocol: crate::history_sync::PhoneSyncProtocol,
        added: usize,
        phone_added: usize,
        cloud_added: usize,
        active_threads: usize,
        conversations_discovered: usize,
        cancelled: bool,
        failure_reason: Option<crate::sync_state::SyncFailureReason>,
        error: Option<String>,
        /// Why the phone (Sync V2) step could not start, captured by the worker for this run.
        phone_error: Option<String>,
        warnings: Vec<String>,
    },
    /// Result of pinning/unpinning a single chat message through the group-board API.
    MessagePinResult {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        msg_id: String,
        pin: bool,
        topic_id: String,
        error: Option<String>,
        /// Number of the board call this answers (see [`crate::pin_pending::PinTracker`]).
        seq: u64,
    },
    /// Detail of one group poll, or why it could not be read.
    PollDetailLoaded {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
        result: Result<crate::poll::PollDetail, String>,
    },
    /// Outcome of `WorkerCmd::VotePoll`: the reply's options, or the error.
    PollVoted {
        origin: crate::account_manager::AccountStamp,
        poll_id: String,
        result: Result<Vec<crate::poll::PollOption>, String>,
    },
    /// Server-side pinned board items for one conversation.
    BoardPinsUpdated {
        thread_id: String,
        topics: Vec<crate::chat::BoardTopic>,
        error: Option<String>,
    },
    ProxyUpdated(Result<Option<String>, String>),
    /// A restored backup file was saved; `result` is `(file_name, full_path)`.
    FileDownloaded {
        url: String,
        result: Result<(String, String), String>,
    },
    /// The "save as" dialog for the attachment at `url` closed.
    SaveTargetPicked {
        origin: crate::account_manager::AccountStamp,
        url: String,
        pick: FolderPick,
        /// The picked path already existed (the dialog asked before replacing it).
        replace: bool,
    },
    /// Answer to `WorkerCmd::CopyImageToClipboard`.
    ImageCopied(Result<(), String>),
    /// An attachment download for account `origin` started; `id` cancels it with
    /// `WorkerCmd::CancelDownload`.
    DownloadStarted {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        file_name: String,
        /// Attachment URL, so the saved path can be remembered for "Mở thư mục".
        url: String,
    },
    /// Bytes received so far of download `id`; `total` when the server sent a length.
    DownloadProgress {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        received: u64,
        total: Option<u64>,
    },
    /// Download `id` ended: `result` is `(file_name, full_path)` or the error, `None` when the
    /// task was dropped before it finished.
    DownloadFinished {
        id: u64,
        origin: crate::account_manager::AccountStamp,
        result: Option<Result<(String, String), String>>,
    },
    /// Answer to `WorkerCmd::SaveMedia`; `result` is `(file_name, full_path)`.
    MediaSaved {
        url: String,
        result: Result<(String, String), String>,
    },
    /// Decoded preview texture + original image payload + OS printer list for print dialog.
    PrintImageReady {
        request_id: u64,
        printers: Vec<crate::image_print::PrinterInfo>,
        image_bytes: std::sync::Arc<Vec<u8>>,
        image_dims: (u32, u32),
        preview: image::RgbaImage,
    },
    /// Failed to fetch/decode image for printing; still surfaces detected OS printers.
    PrintImageFailed {
        request_id: u64,
        printers: Vec<crate::image_print::PrinterInfo>,
        error: String,
    },
    /// Completion of `WorkerCmd::ExecuteImagePrint`.
    ImagePrintFinished {
        request_id: u64,
        result: Result<String, String>,
    },
    /// Completion of `WorkerCmd::ExportPrintPagePng`; `result` is `(file_name, full_path)`.
    PrintPageExported {
        request_id: u64,
        result: Result<(String, String), String>,
    },
    /// Worker đã tải + trích text xem trước tài liệu (session-only).
    DocPreviewReady {
        msg_id: String,
        text: String,
        thumb: Option<image::RgbaImage>,
        pages_png: Vec<Box<[u8]>>,
    },
    /// Worker báo lỗi xem trước tài liệu (quá lớn / định dạng cũ / lỗi mạng).
    DocPreviewFailed {
        msg_id: String,
        err: String,
    },
    LoggedOut,
    HistoryReachedStart {
        thread_id: String,
        account_uin: String,
    },
    /// Every stored message of a 1-1 thread was delivered; nothing older is on this machine.
    HistoryLocalEnd {
        thread_id: String,
        account_uin: String,
    },
    /// Worker finished a `LoadGroupHistory` request; `completed` is false on retryable error/drop.
    HistoryLoadFinished {
        thread_id: String,
        account_uin: String,
        completed: bool,
    },
    /// Account-scoped status bar update emitted by history loading tasks.
    HistoryStatusUpdate {
        text: String,
        account_uin: String,
    },
    /// An account that is signed in but not shown received new messages.
    BackgroundAccountActivity(crate::background_accounts::BackgroundActivity),
    AccountSwitched {
        uin: String,
        epoch: u64,
        name: String,
        avatar: Option<String>,
        send2me_id: String,
        threads: Vec<Thread>,
        /// The switch this answers, from [`crate::account_bind::raise_switch`].
        seq: u64,
    },
    /// The switch did not happen; `current` is the activation the worker still holds.
    AccountSwitchFailed {
        message: String,
        current: crate::account_manager::AccountStamp,
    },
    /// Worker thread đã nạp xong note + watch của 1 nhóm (DB off UI thread).
    /// `note: None` = DB lỗi → disable editor, hiện retry.
    GroupNoteLoaded {
        thread_id: String,
        uin: String,
        note: Option<String>,
        watch: Vec<String>,
        error: Option<String>,
    },
    /// Kết quả auto-save note (debounce) từ worker thread.
    GroupNoteSaved {
        thread_id: String,
        saved_at_label: String,
        error: Option<String>,
    },
    /// Background read of a group's "LLM may read images/files" flag finished.
    PrivacyFlagLoaded {
        stamp: crate::account_manager::AccountStamp,
        thread_id: String,
        seq: u64,
        result: Result<bool, String>,
    },
    /// Background write of a group's "LLM may read images/files" flag finished.
    PrivacyFlagSaved {
        stamp: crate::account_manager::AccountStamp,
        thread_id: String,
        seq: u64,
        result: Result<(), String>,
    },
    /// Worker thread đã tính xong stats nhóm (DB + RAM snapshot).
    GroupStatsReady {
        thread_id: String,
        uin: String,
        stats: crate::group_stats::GroupStats,
    },
    /// 1..n reminder tới giờ (worker tick claim) → toast + click nhảy tới tin (WaveA1).
    /// Message reminders of `origin` claimed for display; acknowledged once shown.
    ReminderDue {
        origin: crate::account_manager::AccountStamp,
        items: Vec<crate::store::ReminderItem>,
    },
    /// Danh sách reminder thay đổi (thêm/xoá) → refresh modal (WaveA1).

    ReminderListUpdated,
    /// Script per-thread chạy xong → toast output (worker tick / on_message / chạy thử).
    ScriptToast { thread_id: String, message: String },
    /// Kết quả rời nhóm gửi từ worker thread
    GroupLeft {
        uin: String,
        activation_gen: u64,
        group_id: String,
        success: bool,
        error: Option<String>,
    },
    /// Result of adding people to a group.
    GroupInviteDone {
        uin: String,
        activation_gen: u64,
        group_id: String,
        result: Result<crate::group_invite::InviteOutcome, String>,
    },
    /// Log script của thread đang mở thay đổi → drawer Scripts refresh.
    ScriptLogsUpdated { thread_id: String },
    /// Kết quả tóm tắt nhóm chạy off-UI-thread (`INV-3`).
    GroupSummaryReady { message: String },
    /// Danh sách script của thread đã nạp từ SQLite off-UI-thread (`INV-3`).
    ThreadScriptsLoaded {
        thread_id: String,
        scripts: Vec<crate::thread_script::ThreadScript>,
        logs: Vec<crate::thread_script::ScriptLog>,
    },
    /// Kết quả lưu / xoá / bật-tắt script trong SQLite off-UI-thread (`INV-3`).
    ThreadScriptSaved {
        thread_id: String,
        close_editor: bool,
        ok: bool,
        toast: Option<String>,
        logs: Option<Vec<crate::thread_script::ScriptLog>>,
    },
    /// Kết quả chạy thử script Rhai off-UI-thread (`INV-3`).
    /// SQLite results of a thread-list message search.
    /// One batch of the in-chat search over stored history (wave 4c.3); `None` on failure.
    InChatDbSearchDone {
        request: crate::in_chat_db_search::DbSearchRequest,
        batch: Option<crate::in_chat_db_search::ScanBatch>,
    },
    MessageSearchDone {
        uin: String,
        query: String,
        /// `Err` when SQLite could not be read.
        hits: Result<Vec<crate::message_search::DbHit>, String>,
    },
    /// A display read queued by `request_store_read`, back from the store writer.
    StoreReadDone {
        origin: crate::account_manager::AccountStamp,
        kind: crate::store_reads::StoreReadKind,
        result: Result<crate::store_reads::StoreRead, String>,
    },
    /// A write queued by `request_store_write`, back from the store writer.
    StoreWriteDone {
        origin: crate::account_manager::AccountStamp,
        kind: crate::store_writes::StoreWriteKind,
        result: Result<crate::store_writes::StoreWritten, String>,
    },
    /// A read or folder change of the Cloud library, back from the store writer.
    CloudLibrary {
        origin: crate::account_manager::AccountStamp,
        event: cloud_items::CloudLibraryEvent,
    },
    /// A personal-note write queued by `queue_note_job`, back from the store writer.
    NoteJobDone {
        origin: crate::account_manager::AccountStamp,
        done: crate::note_jobs::NoteJobDone,
    },
    /// Saved-account list read off the UI thread for [`crate::saved_accounts_cache`].
    SavedAccountsLoaded {
        ticket: crate::saved_accounts_cache::LoadTicket,
        list: Vec<crate::account_manager::AccountProfile>,
    },
    /// New messages of threads that have a message script, found by the store writer.
    MessageScriptsDue {
        epoch: u64,
        uin: String,
        pending: Vec<(String, Vec<ChatMessage>)>,
    },
    ThreadScriptRunResult {
        origin: crate::account_manager::AccountStamp,
        thread_id: String,
        output: String,
        outbox: Vec<crate::thread_script::OutboxMsg>,
        toasts: Vec<String>,
        is_group: bool,
        logs: Vec<crate::thread_script::ScriptLog>,
    },
    /// Worker detected an OS sleep/hibernate wall-clock jump exceeding the threshold.
    SystemWakeDetected { jump_secs: i64 },
    /// Periodic 5-second watchdog heartbeat emitted only when idle auto-lock is active.
    LockWatchdogTick,
    /// Worker completed credential wipe and session teardown after forgot-passcode sign-out.
    ForgotLockSignedOut,
}

/// Worker → GUI channel that wakes the UI on every send. The GUI no longer repaints on a
/// 1.2 s timer, so an event sent without a repaint would sit unseen until the next mouse move.
#[derive(Clone)]
pub struct GuiTx {
    tx: Sender<GuiEvent>,
    waker: UiWaker,
}

impl GuiTx {
    pub fn new(tx: Sender<GuiEvent>, waker: UiWaker) -> Self {
        Self { tx, waker }
    }

    pub(super) fn waker(&self) -> &UiWaker {
        &self.waker
    }

    /// Wake the GUI for a change it reads from shared state rather than from an event.
    pub fn wake(&self) {
        self.waker.wake();
    }

    /// Same contract as `Sender::send` (callers already `let _ =` it), plus the wake-up.
    #[allow(clippy::result_large_err)]
    pub fn send(&self, ev: GuiEvent) -> Result<(), std::sync::mpsc::SendError<GuiEvent>> {
        crate::ui_perf::mark_event_sent();
        let res = self.tx.send(ev);
        self.waker.wake();
        res
    }
}

/// Unwrap a [`GuiEvent::ForLoginAttempt`] whose attempt is still current; `None` drops an
/// event of a replaced attempt before it can change any state. Other events pass through.
pub fn accept_login_attempt_event(
    attempts: &crate::login_attempt::LoginAttempts,
    event: GuiEvent,
) -> Option<GuiEvent> {
    match event {
        GuiEvent::ForLoginAttempt { attempt, event } => {
            let is_success = matches!(*event, GuiEvent::LoginSuccess { .. });
            crate::login_attempt::consume_tagged(attempts, attempt, *event, is_success)
        }
        other => Some(other),
    }
}
