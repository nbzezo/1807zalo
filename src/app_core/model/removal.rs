//! Taking a conversation out of the list: deleting it, leaving a group, and clearing its history.
//!
//! The local data goes first, in the queue of the thread writes. Meanwhile a deleted conversation is
//! held here with all that was being written for it, and comes back if its data could not be deleted.
//! A group is the other way round: it stays as it is until the server says that it was left.
//! See [`crate::thread_delete`] for the rules.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};

use super::arrivals::hold_deleting;
use super::composer::{Composer, Drafts, PendingAttachment, Switched};
use super::threads::ThreadDataState;
use crate::account_manager::AccountStamp;
use crate::app_core::worker::WorkerCmd;
use crate::chat::{ChatMessage, Thread};
use crate::persist_queue::{list_order, ClearJob, ClearKind, DeleteJob};
use crate::store_reads::StoreReadKind;
use crate::text_norm::truncate_chars;
use crate::thread_delete::{self, AfterLocal, Removal};
use crate::thread_draft::PersistDraft;
use crate::tombstone::HeldMessages;

pub const DELETE_TITLE: &str = "Xác nhận xoá hội thoại";
pub const DELETE_BUTTON: &str = "Xoá vĩnh viễn";
pub const CLEAR_TITLE: &str = "Xác nhận xoá lịch sử";
pub const CLEAR_BUTTON: &str = "Xoá lịch sử";
pub const LEAVE_TITLE: &str = "Xác nhận rời nhóm";
pub const LEAVE_BUTTON: &str = "Rời nhóm";
pub const LEAVE_ABOUT: &str = "Bạn sẽ không thể đọc hoặc gửi tin nhắn trong nhóm này nữa trừ khi được mời lại.";
pub const LEAVE_SILENTLY: &str = "Rời nhóm trong im lặng (không báo thành viên)";
pub const KEEP_BUTTON: &str = "Huỷ";
/// Why a group cannot be left when no worker took the request.
pub const NOT_SENT: &str = "ứng dụng chưa sẵn sàng";
/// Why a delete fails that no worker took.
pub const NOT_READY: &str = "chưa sẵn sàng lưu dữ liệu";
/// What a conversation without its history shows in the list.
const CLEARED: &str = "Đã xoá lịch sử trò chuyện";
/// Letters of a name that a question shows.
const NAME_LENGTH: usize = 36;

/// Operations are told apart in the whole process: an answer may come after its account was left or
/// its messages were wiped.
fn next_op() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Asked before a conversation is deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteQuestion {
    pub thread_id: String,
    pub name: String,
    pub is_group: bool,
    pub last_msg_id: String,
    /// Scheduled messages that the delete cancels; `None` when they could not be counted.
    pub scheduled: Option<usize>,
}

impl DeleteQuestion {
    pub fn new(thread: &Thread) -> Self {
        Self {
            thread_id: thread.id.clone(),
            name: thread.name.clone(),
            is_group: thread.is_group,
            last_msg_id: thread.messages.last().map(|message| message.id.clone()).unwrap_or_default(),
            scheduled: None,
        }
    }

    /// What to read from the store before asking.
    pub fn count(&self) -> StoreReadKind {
        StoreReadKind::DeleteThreadConfirm {
            thread_id: self.thread_id.clone(),
            thread_name: self.name.clone(),
            is_group: self.is_group,
            last_msg_id: self.last_msg_id.clone(),
        }
    }

    pub fn question(&self) -> String {
        format!("Xoá cuộc trò chuyện với \"{}\"?", truncate_chars(&self.name, NAME_LENGTH))
    }

    pub fn about(&self) -> String {
        thread_delete::confirm_text(self.scheduled)
    }
}

/// Asked before the messages of a conversation are deleted from this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearQuestion {
    pub thread_id: String,
    pub name: String,
    pub is_group: bool,
}

impl ClearQuestion {
    pub fn new(thread: &Thread) -> Self {
        Self { thread_id: thread.id.clone(), name: thread.name.clone(), is_group: thread.is_group }
    }

    pub fn question(&self) -> String {
        format!("Xoá lịch sử trò chuyện với \"{}\"?", truncate_chars(&self.name, NAME_LENGTH))
    }

    pub fn about(&self) -> String {
        let kept = if self.is_group { " Ghi chú nhóm và từ khoá theo dõi được giữ lại." } else { "" };
        format!("Tin nhắn đã lưu trên máy này sẽ bị xoá và không lấy lại được. Tin trên Zalo không bị xoá.{kept}")
    }
}

/// Asked before a group is left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeaveQuestion {
    pub group_id: String,
    pub name: String,
}

impl LeaveQuestion {
    pub fn question(&self) -> String {
        format!("Rời nhóm \"{}\"?", truncate_chars(&self.name, NAME_LENGTH))
    }

    /// Told once the request is on its way.
    pub fn told(&self) -> String {
        format!("Đang rời nhóm \"{}\"…", self.name)
    }
}

/// The parts of the main screen that a removal changes.
pub struct Screen<'a, T> {
    pub data: &'a mut ThreadDataState,
    pub composer: &'a mut Composer<T>,
    pub drafts: &'a mut Drafts,
    /// Ids of the listed conversations, in the order shown.
    pub visible: &'a [String],
}

impl<T> Screen<'_, T> {
    fn plan(&self, id: &str) -> Option<Removal> {
        let visible: Vec<&str> = self.visible.iter().map(String::as_str).collect();
        let ids = self.data.threads.iter().map(|thread| thread.id.as_str());
        thread_delete::plan_removal(ids, &visible, self.data.selected_thread_index, id)
    }

    fn reply_id(&self) -> Option<String> {
        Some(self.composer.reply_id()).filter(|id| !id.is_empty())
    }

    /// Take the conversation of `plan` out of the list, with what was being written for it. If it
    /// was open its box is emptied, a recording is cancelled and the chosen neighbour opens.
    fn take(&mut self, plan: &Removal) -> Taken<T> {
        let thread = self.data.threads.remove(plan.pos);
        self.data.selected_thread_index = plan.selected;
        self.data.thread_list_cache = None;
        let id = &thread.id;
        let unread = [self.data.unread_counts.remove(id), self.data.reaction_unread_counts.remove(id)];
        let mut unsent = Unsent {
            text: self.drafts.draft_map.remove(id),
            reply: self.drafts.draft_reply_map.remove(id),
            marked: self.drafts.draft_threads.remove(id),
            files: Vec::new(),
        };
        let waiting = self.composer.take_waiting(id);
        unsent.files = waiting.files;
        if let Some(recorder) = waiting.voice {
            recorder.cancel();
        }
        let mut replacement = None;
        if plan.was_open {
            let composer = &mut *self.composer;
            composer.end_scheduled_edit();
            if let Some(recorder) = composer.voice_recorder.take() {
                recorder.cancel();
            }
            let typed = std::mem::take(&mut composer.input_message);
            let typed = composer.editing_message.take().map_or(typed, |editing| editing.draft);
            unsent.text = (!typed.trim().is_empty()).then_some(typed);
            unsent.reply = composer.take_reply();
            unsent.marked = unsent.text.is_some();
            unsent.files = std::mem::take(&mut composer.pending_attachments);
            replacement = self.data.selected().map(|next| next.id.clone());
            if let Some(next) = &replacement {
                composer.switch(self.data, self.drafts, "", next);
            }
        }
        Taken { thread, unread, unsent, replacement }
    }
}

struct Taken<T> {
    thread: Thread,
    unread: [Option<usize>; 2],
    unsent: Unsent<T>,
    replacement: Option<String>,
}

/// What was being written in a conversation.
struct Unsent<T> {
    text: Option<String>,
    reply: Option<String>,
    /// It had a "nháp" mark.
    marked: bool,
    files: Vec<PendingAttachment<T>>,
}

/// A conversation whose local data is being deleted.
pub struct Deleting<T> {
    thread: Thread,
    name: String,
    is_group: bool,
    last_msg_id: String,
    pos: usize,
    /// Order of the list when it was taken out.
    order_before: Vec<String>,
    /// Unread messages and reactions.
    unread: [Option<usize>; 2],
    unsent: Unsent<T>,
    was_open: bool,
    /// The conversation opened in its place.
    replacement: Option<String>,
    /// Text and reply that one opened with, to tell them from later edits.
    replacement_box: (String, Option<String>),
}

/// What became of a conversation that was put back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// It is open again.
    pub opened: bool,
    /// Drafts to store.
    pub drafts: Vec<PersistDraft>,
}

impl<T> Deleting<T> {
    pub fn id(&self) -> &str {
        &self.thread.id
    }

    /// Put the conversation back where it was. If it was open and nothing was done since, it opens
    /// again with its files.
    pub fn restore(self, screen: &mut Screen<T>) -> Restored {
        let Self { thread, pos, order_before, unread, unsent, was_open, replacement, replacement_box, .. } = self;
        let id = thread.id.clone();
        let data = &mut *screen.data;
        let open = data.selected().map(|open| open.id.clone()).unwrap_or_default();
        if let Some(back) = data.threads.iter_mut().find(|shown| shown.id == id) {
            thread_delete::fold_incoming(back, thread);
        } else {
            let ids: Vec<&str> = data.threads.iter().map(|shown| shown.id.as_str()).collect();
            let before: Vec<&str> = order_before.iter().map(String::as_str).collect();
            let pos = thread_delete::restore_position(&ids, &before, &id, pos);
            data.threads.insert(pos, thread);
        }
        data.thread_list_cache = None;
        for (counts, held) in [&mut data.unread_counts, &mut data.reaction_unread_counts].into_iter().zip(unread) {
            if let Some(held) = held {
                *counts.entry(id.clone()).or_insert(0) += held;
            }
        }
        if let Some(index) = data.threads.iter().position(|shown| !open.is_empty() && shown.id == open) {
            data.selected_thread_index = index;
        }
        let row = PersistDraft {
            thread_id: id.clone(),
            text: unsent.text.clone().unwrap_or_default(),
            reply_ref: unsent.reply.clone().unwrap_or_default(),
        };
        let drafts = &mut *screen.drafts;
        if let Some(text) = unsent.text {
            drafts.draft_map.insert(id.clone(), text);
        }
        if let Some(reply) = unsent.reply {
            drafts.draft_reply_map.insert(id.clone(), reply);
        }
        if unsent.marked || drafts.draft_map.contains_key(&id) {
            drafts.draft_threads.insert(id.clone());
        }
        let reply = screen.reply_id();
        let composer = &mut *screen.composer;
        let as_opened = composer.input_message == replacement_box.0 && (reply.is_none() || reply == replacement_box.1);
        let emptied = open.is_empty() && composer.input_message.trim().is_empty() && reply.is_none();
        let untouched = (as_opened || emptied)
            && composer.pending_attachments.is_empty()
            && composer.editing_message.is_none()
            && composer.voice_recorder.is_none();
        let stayed = open.is_empty() || replacement.as_deref() == Some(open.as_str());
        if stayed && untouched {
            let switched = composer.switch(screen.data, screen.drafts, &open, &id);
            composer.pending_attachments = unsent.files;
            let left = match switched {
                Some(Switched::Other(left)) => left,
                Some(Switched::Same) | None => None,
            };
            return Restored { opened: true, drafts: left.into_iter().collect() };
        }
        composer.give_back(screen.data, &id, unsent.files);
        // What was typed in the box is not stored yet, and the box has another text now.
        let drafts = if was_open { vec![row] } else { Vec::new() };
        Restored { opened: false, drafts }
    }
}

/// How a delete on this machine ended.
pub enum DeleteEnd<T> {
    Done {
        thread_id: String,
        /// Asks the server to delete the conversation as well.
        command: Box<WorkerCmd>,
        /// Told once the worker has that command.
        told: String,
        /// The friend it was with, who stays in the contacts. See [`ThreadDataState::keep_contact`].
        contact: Option<Box<Thread>>,
    },
    /// The conversation has to be put back.
    Failed { held: Box<Deleting<T>>, why: String },
}

/// A history that is being cleared, or a group being left.
struct Clearing {
    thread_id: String,
    kind: ClearKind,
    /// Put back when a history could not be cleared.
    messages: Vec<ChatMessage>,
    preview: String,
}

/// How clearing local messages ended.
#[derive(Debug, PartialEq, Eq)]
pub enum ClearEnd {
    HistoryGone {
        thread_id: String,
    },
    /// The answer of the server tells more about a left group.
    GroupGone,
    /// `restored`: messages are back in the list and have to be stored.
    Failed {
        why: String,
        restored: bool,
    },
}

/// Conversations on their way out. `T` is the preview of a waiting file.
pub struct Removals<T> {
    deleting: BTreeMap<u64, Deleting<T>>,
    clearing: HashMap<u64, Clearing>,
    /// Groups the server is being asked to leave, with the sign-in that asked.
    leaving: HashMap<String, AccountStamp>,
    /// The members of a group are not told when the user leaves it: the last choice.
    pub silent: bool,
}

impl<T> Default for Removals<T> {
    fn default() -> Self {
        Self { deleting: BTreeMap::new(), clearing: HashMap::new(), leaving: HashMap::new(), silent: false }
    }
}

impl<T> Removals<T> {
    /// Take a conversation out of the list. If it was open, its unsent text, reply and files leave the
    /// box with it, a recording is cancelled, and its neighbour opens. Returns the job for the
    /// worker, or `None` when the conversation is not in the list.
    pub fn delete(
        &mut self,
        asked: &DeleteQuestion,
        screen: &mut Screen<T>,
        origin: AccountStamp,
    ) -> Option<DeleteJob> {
        let id = &asked.thread_id;
        let plan = screen.plan(id)?;
        let order_before = self.order(&screen.data.threads);
        let Taken { thread, unread, unsent, replacement } = screen.take(&plan);
        let op_id = next_op();
        let job = DeleteJob {
            origin,
            op_id,
            thread_id: id.clone(),
            is_group: asked.is_group,
            order: list_order(&screen.data.threads),
            held: HeldMessages::of(&thread.messages),
        };
        let replacement_box = (screen.composer.input_message.clone(), screen.reply_id());
        let held = Deleting {
            thread,
            name: asked.name.clone(),
            is_group: asked.is_group,
            last_msg_id: asked.last_msg_id.clone(),
            pos: plan.pos,
            order_before,
            unread,
            unsent,
            was_open: plan.was_open,
            replacement,
            replacement_box,
        };
        self.deleting.insert(op_id, held);
        Some(job)
    }

    /// Order of the list with the conversations being deleted in their places.
    fn order(&self, threads: &[Thread]) -> Vec<String> {
        let ids: Vec<&str> = threads.iter().map(|thread| thread.id.as_str()).collect();
        let held: Vec<(&Deleting<T>, Vec<&str>)> =
            self.deleting.values().map(|held| (held, held.order_before.iter().map(String::as_str).collect())).collect();
        let pending: Vec<(&str, &[&str], usize)> =
            held.iter().map(|(held, before)| (held.id(), before.as_slice(), held.pos)).collect();
        thread_delete::order_with_pending(&ids, &pending)
    }

    /// Take the answer to the delete `op_id`. `None` when nothing waits for it.
    pub fn delete_ended(
        &mut self,
        op_id: u64,
        origin: AccountStamp,
        result: &Result<usize, String>,
    ) -> Option<DeleteEnd<T>> {
        let held = self.deleting.remove(&op_id)?;
        Some(match thread_delete::after_local(result) {
            AfterLocal::DeleteOnServer(cancelled) => {
                let Deleting { thread, name, is_group, last_msg_id, .. } = held;
                let (thread_id, last_cli_msg_id) = (thread.id.clone(), last_msg_id);
                DeleteEnd::Done {
                    contact: thread_delete::left_contact(&thread).map(Box::new),
                    thread_id: thread.id,
                    command: Box::new(WorkerCmd::DeleteThread { origin, op_id, thread_id, is_group, last_cli_msg_id }),
                    told: thread_delete::success_toast(&name, cancelled),
                }
            }
            AfterLocal::RestoreAndReport(why) => DeleteEnd::Failed { held: Box::new(held), why },
        })
    }

    /// The conversations being deleted, for what the server says about their messages.
    pub fn held(&mut self) -> impl Iterator<Item = &mut Thread> {
        self.deleting.values_mut().map(|held| &mut held.thread)
    }

    /// Keep conversations on their way out of `batch`: what came for one being deleted waits with
    /// it, and a group being left takes nothing more.
    pub fn hold(&mut self, batch: &mut Vec<Thread>) {
        hold_deleting(batch, self.held());
        let left = |id: &str| self.clearing.values().any(|c| c.kind == ClearKind::LeftGroup && c.thread_id == id);
        batch.retain(|thread| !left(&thread.id));
    }

    /// `sent` was sent to a conversation that is being deleted: its draft must not come back.
    /// Returns whether it had that draft.
    pub fn draft_sent(&mut self, thread_id: &str, sent: &str) -> bool {
        let mut found = false;
        for held in self.deleting.values_mut().filter(|held| held.thread.id == thread_id) {
            if held.unsent.text.as_deref().is_some_and(|draft| draft.trim() == sent.trim()) {
                (held.unsent.text, held.unsent.reply, held.unsent.marked) = (None, None, false);
                found = true;
            }
        }
        found
    }

    /// Empty the history of a conversation, which stays in the list.
    pub fn clear_history(&mut self, data: &mut ThreadDataState, id: &str, origin: AccountStamp) -> Option<ClearJob> {
        let thread = data.threads.iter_mut().find(|thread| thread.id == id)?;
        let messages = std::mem::take(&mut thread.messages);
        let preview = std::mem::replace(&mut thread.preview, CLEARED.to_owned());
        crate::history_coverage::note_changed(id);
        let held = HeldMessages::of(&messages);
        let is_group = thread.is_group;
        Some(self.clear(
            Clearing { thread_id: id.to_owned(), kind: ClearKind::History, messages, preview },
            is_group,
            held,
            origin,
        ))
    }

    fn clear(&mut self, clearing: Clearing, is_group: bool, held: HeldMessages, origin: AccountStamp) -> ClearJob {
        let op_id = next_op();
        let (thread_id, kind) = (clearing.thread_id.clone(), clearing.kind);
        self.clearing.insert(op_id, clearing);
        ClearJob { origin, op_id, thread_id, kind, is_group, held }
    }

    /// Remember that the server is asked to leave a group. Returns whether it has to be asked: an
    /// earlier request of this sign-in may still wait for its answer.
    pub fn start_leaving(&mut self, group_id: &str, origin: &AccountStamp) -> bool {
        self.leaving.insert(group_id.to_owned(), origin.clone()).as_ref() != Some(origin)
    }

    /// The server answered, or could not be asked.
    pub fn leaving_ended(&mut self, group_id: &str) {
        self.leaving.remove(group_id);
    }

    /// Take a group that was left out of the list, with all that was being written for it. If it
    /// was open its neighbour opens. Returns the job for the worker and whether another
    /// conversation opened.
    pub fn leave(&mut self, group_id: &str, screen: &mut Screen<T>, origin: AccountStamp) -> (ClearJob, bool) {
        let plan = screen.plan(group_id);
        let held = plan.as_ref().map(|plan| HeldMessages::of(&screen.take(plan).thread.messages)).unwrap_or_default();
        let clearing = Clearing {
            thread_id: group_id.to_owned(),
            kind: ClearKind::LeftGroup,
            messages: Vec::new(),
            preview: String::new(),
        };
        let opened = plan.is_some_and(|plan| plan.was_open);
        (self.clear(clearing, true, held, origin), opened)
    }

    /// Take the answer to the job `op_id`. A history that could not be cleared is put back. `None`
    /// when nothing waits for it.
    pub fn clear_ended(
        &mut self,
        op_id: u64,
        result: Result<(), String>,
        data: &mut ThreadDataState,
    ) -> Option<ClearEnd> {
        let Clearing { thread_id, kind, messages, preview } = self.clearing.remove(&op_id)?;
        Some(match (result, kind) {
            (Ok(()), ClearKind::History) => ClearEnd::HistoryGone { thread_id },
            (Ok(()), ClearKind::LeftGroup) => ClearEnd::GroupGone,
            (Err(why), ClearKind::LeftGroup) => {
                ClearEnd::Failed { why: thread_delete::leave_local_fail_text(&why), restored: false }
            }
            (Err(why), ClearKind::History) => {
                if let Some(thread) = data.threads.iter_mut().find(|thread| thread.id == thread_id) {
                    if !thread_delete::restore_cleared_messages(&mut thread.messages, messages) {
                        thread.preview = preview;
                    }
                    crate::history_coverage::note_changed(&thread_id);
                }
                ClearEnd::Failed { why: thread_delete::clear_fail_text(&why), restored: true }
            }
        })
    }
}

/// What the user is told of the server's answer to leaving a group.
pub fn group_left(success: bool, error: Option<String>) -> Option<Result<&'static str, String>> {
    if success {
        Some(Ok("Đã rời nhóm thành công"))
    } else {
        error.map(|why| Err(format!("Rời nhóm thất bại: {why}")))
    }
}
