//! Deleting a conversation, leaving a group and clearing a history, on this machine and the server.

use super::account_state::Removals;
use super::*;
use crate::account_manager::AccountStamp;
use crate::app_core::model::removal::{group_left, ClearEnd, DeleteEnd, Deleting, Screen, NOT_READY, NOT_SENT};
use crate::persist_queue::ClearJob;

impl ZaloGuiApp {
    /// The removals, the screen they change, and the account they are for.
    fn removals(&mut self, visible: &[String], run: impl FnOnce(&mut Removals, &mut Screen<egui::TextureHandle>)) {
        let acct = &mut self.acct;
        let mut screen =
            Screen { data: &mut acct.thread_data, composer: &mut acct.composer, drafts: &mut acct.drafts, visible };
        run(&mut acct.dialogs.removals, &mut screen);
    }

    /// Ids of the listed conversations, in the order shown.
    fn listed_ids(&self) -> Vec<String> {
        let data = &self.acct.thread_data;
        let rows = data.thread_list_cache.as_ref().map(|cache| cache.rows.as_slice()).unwrap_or_default();
        rows.iter().filter_map(|&row| data.threads.get(row).map(|thread| thread.id.clone())).collect()
    }

    /// Another conversation opened without being picked.
    fn neighbour_opened(&mut self) {
        let open = self.selected_thread_id();
        if !open.is_empty() {
            self.show_opened_thread(&open);
        }
    }

    pub(super) fn delete_thread(&mut self, asked: &DeleteQuestion) {
        let (origin, visible, before) = (self.stamp(), self.listed_ids(), self.selected_thread_id());
        let mut job = None;
        self.removals(&visible, |removals, screen| job = removals.delete(asked, screen, origin.clone()));
        let Some(job) = job else { return };
        self.draft_change_log.note_change(&asked.thread_id);
        self.persist_ledger.forget_thread(&asked.thread_id);
        if before == asked.thread_id {
            self.neighbour_opened();
        }
        let op_id = job.op_id;
        if !WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::DeleteThreadLocal(job)).is_ok()) {
            self.finish_delete(op_id, origin, Err(NOT_READY.to_owned()));
        }
    }

    pub(super) fn finish_delete(&mut self, op_id: u64, origin: AccountStamp, result: Result<usize, String>) {
        match self.acct.dialogs.removals.delete_ended(op_id, origin, &result) {
            None => {}
            Some(DeleteEnd::Done { thread_id, command, told, contact }) => {
                self.forget_deleted_thread_data(&thread_id);
                if self.acct.thread_data.keep_contact(contact) {
                    self.persist_threads_async();
                }
                if WORKER_TX.get().is_some_and(|tx| tx.send(*command).is_ok()) {
                    self.show_toast(told);
                } else {
                    crate::logger::log_error("gui::delete_thread", "worker channel closed");
                    self.show_error_toast(crate::thread_delete::SERVER_FAIL_TEXT, None);
                }
            }
            Some(DeleteEnd::Failed { held, why }) => {
                self.restore_deleted_thread(*held);
                self.show_error_toast(why, None);
            }
        }
    }

    fn restore_deleted_thread(&mut self, held: Deleting<egui::TextureHandle>) {
        let id = held.id().to_owned();
        let mut restored = None;
        self.removals(&[], |_, screen| restored = Some(held.restore(screen)));
        let Some(restored) = restored else { return };
        self.draft_change_log.note_change(&id);
        for row in restored.drafts {
            self.write_draft(DraftWrite::leaving(row, &self.outbox_recovery));
        }
        if restored.opened {
            self.show_opened_thread(&id);
        }
        self.persist_threads_async();
    }

    pub(super) fn leave_group(&mut self, asked: &LeaveQuestion) {
        let origin = self.stamp();
        if self.acct.dialogs.removals.start_leaving(&asked.group_id, &origin) {
            let command = WorkerCmd::LeaveGroup {
                uin: self.user_uin.clone(),
                activation_gen: crate::account_manager::account_epoch(),
                group_id: asked.group_id.clone(),
                silent: self.acct.dialogs.removals.silent,
            };
            if !WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok()) {
                self.group_left(&asked.group_id, false, Some(NOT_SENT.to_owned()));
                return;
            }
        }
        self.show_toast(asked.told());
    }

    /// Delete what this machine has of a group that was left.
    fn drop_left_group(&mut self, group_id: &str) {
        let (origin, visible) = (self.stamp(), self.listed_ids());
        let mut left = None;
        self.removals(&visible, |removals, screen| left = Some(removals.leave(group_id, screen, origin)));
        let Some((job, opened)) = left else { return };
        self.send_clear_job(job);
        self.clear_draft(group_id);
        if opened {
            self.neighbour_opened();
        }
        self.persist_threads_async();
    }

    pub(super) fn group_left(&mut self, group_id: &str, success: bool, error: Option<String>) {
        self.acct.dialogs.removals.leaving_ended(group_id);
        if success {
            self.drop_left_group(group_id);
            if self.archived_state.on_group_left(group_id) {
                self.archived_ui_rev = self.archived_ui_rev.wrapping_add(1);
                self.acct.thread_data.thread_list_cache = None;
            }
        }
        match group_left(success, error) {
            Some(Ok(text)) => self.show_toast(text),
            Some(Err(text)) => self.show_error_toast(text, None),
            None => {}
        }
    }

    pub(super) fn clear_history(&mut self, thread_id: &str) {
        let origin = self.stamp();
        let acct = &mut self.acct;
        let Some(job) = acct.dialogs.removals.clear_history(&mut acct.thread_data, thread_id, origin) else { return };
        self.send_clear_job(job);
        self.persist_threads_async();
        self.status_msg = "Đang xoá lịch sử trò chuyện…".into();
    }

    /// Queue the local delete of a history clear or a left group. A job that cannot reach the worker
    /// fails at once.
    fn send_clear_job(&mut self, job: ClearJob) {
        self.persist_ledger.forget_thread(&job.thread_id);
        let op_id = job.op_id;
        if !WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::ClearThreadLocal(job)).is_ok()) {
            self.finish_clear(op_id, Err(NOT_READY.to_owned()));
        }
    }

    pub(super) fn finish_clear(&mut self, op_id: u64, result: Result<(), String>) {
        let acct = &mut self.acct;
        match acct.dialogs.removals.clear_ended(op_id, result, &mut acct.thread_data) {
            None | Some(ClearEnd::GroupGone) => {}
            Some(ClearEnd::HistoryGone { thread_id }) => {
                self.acct.workspace.groups.recount(&thread_id);
                self.show_toast("🗑️ Đã xoá lịch sử trò chuyện");
            }
            Some(ClearEnd::Failed { why, restored }) => {
                if restored {
                    self.chat_data_version.bump();
                    self.persist_threads_async();
                }
                self.show_error_toast(why, None);
            }
        }
    }
}
