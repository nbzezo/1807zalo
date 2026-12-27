//! Reading messages over from the phone, the server and backups, which goes on while its page is closed.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task};
use zeroize::Zeroizing;

use super::chat::send;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::events::{BackupOperation, GuiEvent};
use crate::app_core::model::imports::{backup_finished, BACKUP_KEY_LEN};
use crate::app_core::model::phone_sync::{
    chats_finished, live_snapshot, server_history, sync_mark, PhoneSync, SyncMark, ALREADY_RUNNING, CANNOT_RESEND,
    CHATS_RUNNING,
};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::history_import::HistoryImportOutcome;
use crate::history_sync::{CANCEL, PHONE_SYNC_CANCEL, PHONE_SYNC_RUNNING, RUNNING};

/// How often the button in the navigation looks at a running sync.
const LOOK: Duration = Duration::from_millis(250);

/// Work of one account, which ends with its screen.
#[derive(Default)]
pub struct SyncWork {
    pub phone: PhoneSync,
    /// How far reading groups and "Cloud của tôi" from the server is.
    pub chats: String,
    pub backup: DesktopBackup,
    /// Keeps the button in the navigation up to date while a sync runs.
    watch: Option<Task<()>>,
}

impl SyncWork {
    /// What the button in the navigation shows now.
    pub fn mark(&self) -> SyncMark {
        let phone = PHONE_SYNC_RUNNING.load(Ordering::Relaxed);
        let snapshot = if phone { live_snapshot() } else { None };
        sync_mark(phone, RUNNING.load(Ordering::Relaxed), &self.phone, snapshot.as_ref())
    }
}

/// A backup of Zalo Desktop being brought in. Not `Debug`: it holds the key.
#[derive(Default)]
pub struct DesktopBackup {
    operation: Option<Arc<BackupOperation>>,
    pub file: Option<PathBuf>,
    pub key: Zeroizing<String>,
    pub status: String,
}

impl DesktopBackup {
    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    /// Something runs that was not told to stop yet.
    pub fn may_stop(&self) -> bool {
        self.operation.as_ref().is_some_and(|operation| !operation.is_cancelled())
    }

    /// A file and a key as long as keys are.
    pub fn is_ready(&self) -> bool {
        !self.is_busy() && self.file.is_some() && self.key.len() == BACKUP_KEY_LEN
    }

    fn runs(&self, operation: &Arc<BackupOperation>) -> bool {
        self.operation.as_ref().is_some_and(|running| Arc::ptr_eq(running, operation))
    }
}

impl Drop for DesktopBackup {
    fn drop(&mut self) {
        if let Some(operation) = &self.operation {
            operation.cancel();
        }
    }
}

/// Something is being read over from the phone or the server.
pub fn is_syncing() -> bool {
    PHONE_SYNC_RUNNING.load(Ordering::Relaxed) || RUNNING.load(Ordering::Relaxed)
}

impl Workspace {
    pub fn sync(&self) -> &SyncWork {
        &self.sync
    }

    /// How many conversations and messages there are here.
    pub fn stored_counts(&self) -> (usize, usize) {
        (self.data.threads.len(), self.data.threads.iter().map(|thread| thread.messages.len()).sum())
    }

    /// Ask the phone for its messages, or remind it while it is being asked.
    pub fn sync_phone(&mut self, again: bool, cx: &mut Context<Self>) {
        if !again && PHONE_SYNC_RUNNING.load(Ordering::Relaxed) {
            return cx.emit(WorkspaceEvent::Warned(ALREADY_RUNNING.to_owned()));
        }
        let (origin, threads) = (self.stamp(), self.data.threads.clone());
        let command = if again {
            WorkerCmd::ResendPhoneSyncRequest { origin, threads }
        } else {
            WorkerCmd::SyncPhoneMessages { origin, threads, send_phone_prompt: true }
        };
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok());
        if again && !sent {
            return cx.emit(WorkspaceEvent::Warned(CANNOT_RESEND.to_owned()));
        }
        let told = self.sync.phone.asked(again);
        cx.emit(WorkspaceEvent::Told(told.to_owned()));
        self.watch_sync(cx);
        cx.notify();
    }

    pub fn stop_phone_sync(&mut self, cx: &mut Context<Self>) {
        PHONE_SYNC_CANCEL.store(true, Ordering::Relaxed);
        cx.emit(WorkspaceEvent::Told("Đang dừng đồng bộ tin nhắn từ điện thoại…".to_owned()));
    }

    pub fn stop_chats_sync(&mut self, cx: &mut Context<Self>) {
        CANCEL.store(true, Ordering::Relaxed);
        cx.emit(WorkspaceEvent::Told("Đang dừng đồng bộ lịch sử Nhóm & Cloud…".to_owned()));
    }

    /// Draw the button in the navigation again when the sync got further, until it is over.
    fn watch_sync(&mut self, cx: &mut Context<Self>) {
        if self.sync.watch.is_some() {
            return;
        }
        let mut shown = self.sync.mark();
        self.sync.watch = Some(cx.spawn(async move |view, cx| loop {
            cx.background_executor().timer(LOOK).await;
            let goes_on = view.update(cx, |view, cx| {
                let mark = view.sync.mark();
                if mark != shown {
                    shown = mark;
                    cx.notify();
                }
                let goes_on = is_syncing();
                if !goes_on {
                    view.sync.watch = None;
                }
                goes_on
            });
            if !goes_on.unwrap_or(false) {
                break;
            }
        }));
    }

    /// Read the older messages of groups and "Cloud của tôi" from the server.
    pub fn sync_chats(&mut self, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        if RUNNING.load(Ordering::Relaxed) {
            return cx.emit(WorkspaceEvent::Warned(CHATS_RUNNING.to_owned()));
        }
        let threads = server_history(&self.data.threads, &self.account.send2me_id);
        let told = format!("Bắt đầu đồng bộ lịch sử {} hội thoại nhóm/Cloud…", threads.len());
        self.sync.chats.clone_from(&told);
        send(WorkerCmd::SyncHistory { origin: self.stamp(), threads });
        cx.emit(WorkspaceEvent::Told(told));
        self.watch_sync(cx);
        cx.notify();
    }

    fn start_backup(
        &mut self,
        status: &str,
        command: impl FnOnce(Arc<BackupOperation>) -> WorkerCmd,
        cx: &mut Context<Self>,
    ) {
        if !self.may_back_up() {
            return;
        }
        let account_id = self.account.uin.clone();
        let operation = Arc::new(BackupOperation { account_id, cancelled: Default::default() });
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(command(operation.clone())).is_ok());
        self.sync.backup.status = if sent { status } else { "Không thể khởi động tác vụ sao lưu" }.to_owned();
        self.sync.backup.operation = sent.then_some(operation);
        cx.notify();
    }

    pub fn pick_backup(&mut self, cx: &mut Context<Self>) {
        self.start_backup("Đang chọn bản sao lưu…", |operation| WorkerCmd::PickDesktopBackup { operation }, cx);
    }

    /// Let Zalo Desktop tell the key of the chosen backup.
    pub fn find_backup_key(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.sync.backup.file.clone() else { return };
        let command = |operation| WorkerCmd::RecoverDesktopBackupKey { path, operation };
        self.start_backup("Đang mở Zalo và tìm khóa…", command, cx);
    }

    pub fn import_backup(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.sync.backup.file.clone().filter(|_| self.sync.backup.is_ready()) else { return };
        let key = std::mem::take(&mut self.sync.backup.key);
        let command = |operation| WorkerCmd::ImportDesktopBackup { path, key, operation };
        self.start_backup("Đang nhập bản sao lưu…", command, cx);
    }

    pub fn stop_backup(&mut self, cx: &mut Context<Self>) {
        if let Some(operation) = &self.sync.backup.operation {
            operation.cancel();
            self.sync.backup.status = "Đang dừng tác vụ…".into();
            cx.notify();
        }
    }

    pub fn type_backup_key(&mut self, key: &str) {
        self.sync.backup.key = Zeroizing::new(key.to_owned());
    }

    /// Add what was brought in from files, when the list could be read again.
    pub fn imported(&mut self, outcome: HistoryImportOutcome, cx: &mut Context<Self>) {
        self.library.data.outdated();
        if outcome.refreshed {
            self.data.merge_imported(outcome.threads);
            self.show_own_names(cx);
            self.save(super::incoming::Changed::All);
            self.refresh(cx);
        }
    }

    /// Take over news about the work, and give back everything else.
    pub(super) fn sync_event(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<GuiEvent> {
        let mut told = None;
        match event {
            GuiEvent::PhoneSyncProgress { uin, progress, status } => {
                if uin.is_empty() || uin == self.account.uin {
                    self.sync.phone.progress = progress;
                    self.sync.phone.status = status;
                    self.watch_sync(cx);
                }
            }
            GuiEvent::StatusUpdate(status) => {
                if RUNNING.load(Ordering::Relaxed) {
                    self.sync.chats = status;
                    self.watch_sync(cx);
                }
            }
            GuiEvent::SyncFinished { added, errors, cancelled } => {
                if added > 0 {
                    self.data.forget_history();
                }
                told = Some(chats_finished(&self.data.threads, added, &errors, cancelled));
            }
            GuiEvent::BackupProgress { operation, phase } => {
                if self.sync.backup.runs(&operation) && !operation.is_cancelled() {
                    self.sync.backup.status = phase;
                }
            }
            GuiEvent::BackupFileSelected { operation, path } => {
                let backup = &mut self.sync.backup;
                if backup.runs(&operation) {
                    backup.operation = None;
                    backup.status.clear();
                    if let Some(path) = path.filter(|_| !operation.is_cancelled()) {
                        backup.key = Zeroizing::default();
                        backup.file = Some(path);
                    }
                }
            }
            GuiEvent::BackupKeyRecovered { operation, result } => {
                let backup = &mut self.sync.backup;
                if backup.runs(&operation) {
                    backup.operation = None;
                    backup.status = match result {
                        Ok(key) if !operation.is_cancelled() => {
                            backup.key = key;
                            "Đã xác minh khóa. Hãy chọn Nhập bản sao lưu.".into()
                        }
                        Ok(_) => "Đã hủy tìm khóa".into(),
                        Err(error) => error,
                    };
                }
            }
            GuiEvent::BackupImportFinished { operation, result } => {
                self.delete_marks.forget();
                if self.sync.backup.runs(&operation) {
                    self.sync.backup.operation = None;
                    let status = match result {
                        Ok((summary, threads, refreshed)) => {
                            self.data.merge_imported(threads);
                            self.show_own_names(cx);
                            backup_finished(&summary, refreshed)
                        }
                        Err(error) => format!("Không thể nhập bản sao lưu: {error}"),
                    };
                    self.sync.backup.status.clone_from(&status);
                    told = Some(status);
                }
            }
            event => return Some(event),
        }
        if let Some(told) = told {
            cx.emit(WorkspaceEvent::Told(told));
            self.refresh(cx);
        }
        self.turn_store_on(cx);
        cx.notify();
        None
    }
}
