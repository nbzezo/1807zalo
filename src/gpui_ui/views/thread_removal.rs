//! Deleting a conversation and leaving a group: what is asked first, and what follows.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, IntoElement, ParentElement, Render, Styled,
    Window,
};

use super::chat_tools::ToolAsk;
use super::composer::hand_over;
use super::incoming::Changed;
use super::message_windows::WindowClosed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_bind::result_applies;
use crate::account_manager::{account_epoch, AccountStamp};
use crate::account_reset::BEING_WIPED;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::composer::DraftWrite;
use crate::app_core::model::group_admin::GroupQuestion;
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::model::removal::{
    self, group_left, ClearEnd, ClearQuestion, DeleteEnd, DeleteQuestion, LeaveQuestion, Screen, NOT_READY, NOT_SENT,
};
use crate::app_core::worker::WorkerCmd;
use crate::chat::matches_account_activation;
use crate::gpui_ui::components::floating_window::FloatingWindow;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::paint::check_box;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt, view_size};
use crate::persist_queue::ClearJob;
use crate::store_reads::StoreRead;
use crate::thread_delete::SERVER_FAIL_TEXT;
use crate::ui_core::type_scale::TextRole;

const LOGIN_ENDED: &str = "Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.";

/// What a dialog about a conversation is opened for.
#[derive(Clone)]
pub enum ThreadAsk {
    Delete(DeleteQuestion),
    Clear(ClearQuestion),
    Leave(LeaveQuestion),
    /// A change to a group that is hard to take back.
    Group(GroupQuestion),
    /// Friends are picked for a group, see [`Workspace::invite_to_group`] and
    /// [`Workspace::new_group`].
    Invite,
    /// A poll, a shared reminder or something else that is sent from a window of its own.
    Tool(ToolAsk),
}

pub(super) type Removals = removal::Removals<std::sync::Arc<gpui::RenderImage>>;

impl Workspace {
    /// Whether conversations can be changed on the server now; if not the user is told why.
    pub(super) fn can_change_threads(&self, cx: &mut Context<Self>) -> bool {
        if self.stored_only || self.wiping {
            let why = if self.stored_only { LOGIN_ENDED } else { BEING_WIPED };
            cx.emit(WorkspaceEvent::Told(why.to_owned()));
            return false;
        }
        !self.is_switching(cx)
    }

    /// Ask whether a conversation is deleted, once its scheduled messages are counted.
    pub(super) fn ask_to_delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(mut question) = self.thread(id).map(DeleteQuestion::new) else { return };
        if !self.can_change_threads(cx) {
            return;
        }
        let (origin, count) = (self.stamp(), question.count());
        let (reply, answer) = std::sync::mpsc::channel();
        let account = origin.uin.clone();
        crate::store_jobs::shared().submit_with_reply(
            crate::store::db_path_for_account(&origin.uin),
            "gpui::delete_question",
            move |store| crate::store_reads::run(count, store, &account),
            move |counted| drop(reply.send(counted)),
        );
        let answer = cx.background_spawn(async move { answer.recv() });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(StoreRead::DeleteThreadConfirm { scheduled, .. })) = answer.await {
                question.scheduled = Some(scheduled);
            }
            let _ = view.update(cx, |view, cx| {
                let locked =
                    |marked| is_hidden_locked(view.settings.read(cx), &view.unlocked, &question.thread_id, marked);
                let thread = view.thread(&question.thread_id);
                if view.stamp() == origin && thread.is_some_and(|thread| !locked(thread.presentation.hidden)) {
                    cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Delete(question)));
                }
            });
        })
        .detach();
    }

    pub(super) fn ask_to_clear(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(question) = self.thread(id).map(ClearQuestion::new) else { return };
        if self.can_change_threads(cx) {
            cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Clear(question)));
        }
    }

    pub(super) fn ask_to_leave(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(group) = self.thread(id).filter(|thread| thread.is_group) else { return };
        let question = LeaveQuestion { group_id: group.id.clone(), name: group.name.clone() };
        if self.can_change_threads(cx) {
            cx.emit(WorkspaceEvent::AskThread(ThreadAsk::Leave(question)));
        }
    }

    /// Run `change` with the conversations on their way out and the screen they leave.
    fn change_screen<R>(
        &mut self,
        change: impl FnOnce(&mut Removals, &mut Screen<std::sync::Arc<gpui::RenderImage>>) -> R,
    ) -> R {
        let shown = self.list.rows.iter().filter_map(|index| self.data.threads.get(*index));
        let visible: Vec<String> = shown.map(|thread| thread.id.clone()).collect();
        let compose = &mut self.compose;
        let (composer, drafts) = (&mut compose.model, &mut compose.drafts);
        change(&mut self.removals, &mut Screen { data: &mut self.data, composer, drafts, visible: &visible })
    }

    fn delete(&mut self, asked: &DeleteQuestion, cx: &mut Context<Self>) {
        let (origin, was_open) = (self.stamp(), self.data.selected().is_some_and(|open| open.id == asked.thread_id));
        self.take_marked(cx);
        let Some(job) = self.change_screen(|removals, screen| removals.delete(asked, screen, origin.clone())) else {
            return;
        };
        self.draft_changed(&asked.thread_id);
        self.ledger.forget_thread(&asked.thread_id);
        if was_open {
            self.chat_switched();
        }
        let op_id = job.op_id;
        if !hand_over(WorkerCmd::DeleteThreadLocal(job)) {
            let changed = self.delete_ended(op_id, origin, Err(NOT_READY.to_owned()), cx);
            self.save(changed);
        }
        self.refresh(cx);
    }

    fn delete_ended(
        &mut self,
        op_id: u64,
        origin: AccountStamp,
        result: Result<usize, String>,
        cx: &mut Context<Self>,
    ) -> Changed {
        match self.removals.delete_ended(op_id, origin, &result) {
            None => Changed::Nothing,
            Some(DeleteEnd::Done { thread_id, command, told, contact }) => {
                self.draft_changed(&thread_id);
                self.compose.drafts.forget(&thread_id);
                self.planned.model.forget_thread(&thread_id);
                self.group_work.model.forget_thread(&thread_id);
                self.script_work.model.forget_thread(&thread_id);
                self.info.model.forget_thread(&thread_id);
                self.desk.due.forget_thread(&thread_id);
                self.desk.reminders.remove(&thread_id);
                self.read_planned(cx);
                self.read_saved(cx);
                if let Some(labels) = &mut self.labels {
                    labels.threads.remove(&thread_id);
                }
                cx.emit(if hand_over(*command) {
                    WorkspaceEvent::Told(told)
                } else {
                    crate::logger::log_error("gpui::delete_thread", "worker channel closed");
                    WorkspaceEvent::Failed(SERVER_FAIL_TEXT.to_owned())
                });
                Changed::one(thread_id, self.data.keep_contact(contact))
            }
            Some(DeleteEnd::Failed { held, why }) => {
                self.take_marked(cx);
                let id = held.id().to_owned();
                let restored = self.change_screen(|_, screen| held.restore(screen));
                self.save_notes_later(cx);
                self.draft_changed(&id);
                for row in restored.drafts {
                    self.keep_draft(row);
                }
                self.track_previews();
                if restored.opened {
                    self.chat_switched();
                }
                cx.emit(WorkspaceEvent::Failed(why));
                Changed::All
            }
        }
    }

    /// Delete the messages of a conversation from this machine.
    pub fn clear_history(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.can_change_threads(cx) {
            return;
        }
        let origin = self.stamp();
        let Some(job) = self.removals.clear_history(&mut self.data, id, origin) else { return };
        self.clear_locally(job, cx);
        self.save(Changed::All);
        self.refresh(cx);
    }

    /// Hand the local delete of a history or of a left group over. A job that cannot reach the worker
    /// fails at once.
    fn clear_locally(&mut self, job: ClearJob, cx: &mut Context<Self>) {
        self.ledger.forget_thread(&job.thread_id);
        let op_id = job.op_id;
        if !hand_over(WorkerCmd::ClearThreadLocal(job)) {
            self.clear_ended(op_id, Err(NOT_READY.to_owned()), cx);
        }
    }

    fn leave(&mut self, asked: &LeaveQuestion, silent: bool, cx: &mut Context<Self>) {
        let command = WorkerCmd::LeaveGroup {
            uin: self.account.uin.clone(),
            activation_gen: account_epoch(),
            group_id: asked.group_id.clone(),
            silent,
        };
        if self.removals.start_leaving(&asked.group_id, &self.stamp()) && !hand_over(command) {
            self.group_left(&asked.group_id, false, Some(NOT_SENT.to_owned()), cx);
            return;
        }
        cx.emit(WorkspaceEvent::Told(asked.told()));
    }

    /// Take the answer to leaving a group. What this machine has of it goes once it was left.
    fn group_left(&mut self, id: &str, success: bool, error: Option<String>, cx: &mut Context<Self>) -> Changed {
        self.removals.leaving_ended(id);
        match group_left(success, error) {
            Some(Ok(text)) => cx.emit(WorkspaceEvent::Told(text.to_owned())),
            Some(Err(text)) => cx.emit(WorkspaceEvent::Failed(text)),
            None => {}
        }
        if success {
            self.group_gone(id, cx)
        } else {
            Changed::Nothing
        }
    }

    /// The account is no longer in the group `id`: what this machine has of it goes.
    pub(super) fn group_gone(&mut self, id: &str, cx: &mut Context<Self>) -> Changed {
        self.group_admin.desk.forget(id);
        self.group_admin.rosters.outdated();
        let origin = self.stamp();
        self.take_marked(cx);
        let (job, opened) = self.change_screen(|removals, screen| removals.leave(id, screen, origin));
        self.write_draft(DraftWrite::Delete(id.to_owned()));
        if opened {
            self.chat_switched();
        }
        self.clear_locally(job, cx);
        self.archived.on_group_left(id);
        Changed::All
    }

    fn clear_ended(&mut self, op_id: u64, result: Result<(), String>, cx: &mut Context<Self>) -> Changed {
        match self.removals.clear_ended(op_id, result, &mut self.data) {
            None | Some(ClearEnd::GroupGone) => Changed::Nothing,
            Some(ClearEnd::HistoryGone { thread_id }) => {
                self.group_work.model.recount(&thread_id);
                cx.emit(WorkspaceEvent::Told("🗑️ Đã xoá lịch sử trò chuyện".to_owned()));
                Changed::Nothing
            }
            Some(ClearEnd::Failed { why, restored }) => {
                cx.emit(WorkspaceEvent::Failed(why));
                if restored {
                    Changed::All
                } else {
                    Changed::Nothing
                }
            }
        }
    }

    /// Take what the worker says of a delete, of leaving a group, of its name or of who is in it. `None` when it is
    /// not for this account and turn.
    pub(super) fn thread_answered(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<Changed> {
        let (uin, epoch) = (self.account.uin.clone(), account_epoch());
        let ours = |origin: &AccountStamp| result_applies(origin, &uin, epoch);
        let same_turn = |of: &str, turn: u64| matches_account_activation(of, turn, &uin, epoch);
        Some(match event {
            GuiEvent::LocalThreadDeleted { origin, op_id, result, tombstone } if ours(&origin) => {
                self.delete_marks.load(&uin, epoch);
                self.delete_marks.absorb(&tombstone, &mut self.data.threads);
                self.delete_ended(op_id, origin, result, cx)
            }
            GuiEvent::LocalThreadCleared { origin, op_id, result, tombstone, .. } if ours(&origin) => {
                self.delete_marks.load(&uin, epoch);
                self.delete_marks.absorb(&tombstone, &mut self.data.threads);
                self.clear_ended(op_id, result, cx)
            }
            GuiEvent::ThreadServerDeleteFailed { origin, .. } if ours(&origin) => {
                cx.emit(WorkspaceEvent::Failed(SERVER_FAIL_TEXT.to_owned()));
                Changed::Nothing
            }
            GuiEvent::GroupLeft { uin: of, activation_gen, group_id, success, error }
                if same_turn(&of, activation_gen) =>
            {
                self.group_left(&group_id, success, error, cx)
            }
            GuiEvent::GroupRead { origin, group_id, result } if ours(&origin) => self.group_read(&group_id, result, cx),
            GuiEvent::GroupChanged { origin, group_id, act, result } if ours(&origin) => {
                self.group_changed(&group_id, &act, result, cx)
            }
            GuiEvent::RostersRead { origin, result } if ours(&origin) => {
                self.rosters_came(result, cx);
                Changed::Nothing
            }
            GuiEvent::GroupInviteDone { uin: of, activation_gen, group_id, result }
                if same_turn(&of, activation_gen) =>
            {
                self.invite_answered(&group_id, result, cx);
                Changed::Nothing
            }
            GuiEvent::GroupRenamed { uin: of, activation_gen, group_id, name, result }
                if same_turn(&of, activation_gen) =>
            {
                self.group_renamed(group_id, name, result, cx)
            }
            GuiEvent::GroupCreated { uin: of, activation_gen, result } if same_turn(&of, activation_gen) => {
                if self.group_created(result, cx) {
                    Changed::All
                } else {
                    Changed::Nothing
                }
            }
            _ => return None,
        })
    }
}

/// Asks before a conversation or its history is deleted, or a group is left.
pub struct RemovalWindow {
    workspace: Entity<Workspace>,
    ask: RemovalAsk,
    focus: FocusHandle,
}

pub enum RemovalAsk {
    Delete(DeleteQuestion),
    Clear(ClearQuestion),
    Leave(LeaveQuestion),
}

impl EventEmitter<WindowClosed> for RemovalWindow {}

impl RemovalWindow {
    /// Takes the focus.
    pub fn new(ask: RemovalAsk, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { workspace, ask, focus }
    }

    /// The question and what it means, as shown.
    pub fn texts(&self) -> [String; 2] {
        match &self.ask {
            RemovalAsk::Delete(asked) => [asked.question(), asked.about()],
            RemovalAsk::Clear(asked) => [asked.question(), asked.about()],
            RemovalAsk::Leave(asked) => [asked.question(), removal::LEAVE_ABOUT.to_owned()],
        }
    }

    fn agreed(&mut self, cx: &mut Context<Self>) {
        self.workspace.update(cx, |page, cx| {
            if !page.can_change_threads(cx) {
                return;
            }
            match &self.ask {
                RemovalAsk::Delete(asked) => page.delete(asked, cx),
                RemovalAsk::Clear(asked) => page.clear_history(&asked.thread_id, cx),
                RemovalAsk::Leave(asked) => page.leave(asked, page.removals.silent, cx),
            }
        });
        cx.emit(WindowClosed);
    }

    fn silence(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let on = self.workspace.read(cx).removals.silent;
        let flip = cx.listener(move |view, _, _, cx| {
            view.workspace.update(cx, |page, _| page.removals.silent = !on);
            cx.notify();
        });
        let row = Press::new("leave-silently", removal::LEAVE_SILENTLY)
            .toggle(gpui::accesskit::Role::CheckBox, on)
            .radius(6.0)
            .on_click(Some(std::rc::Rc::new(flip)))
            .render(window, cx)
            .gap(pt(5.0))
            .child(check_box(on, &palette(cx)))
            .child(div().min_w_0().role_text(TextRole::Body).child(removal::LEAVE_SILENTLY));
        div().flex().pt(pt(16.0)).child(row)
    }
}

impl Render for RemovalWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let (id, title, agree, wide, widest): (_, _, _, _, f32) = match &self.ask {
            RemovalAsk::Delete(_) => ("delete-window", removal::DELETE_TITLE, removal::DELETE_BUTTON, 118.0, 380.0),
            RemovalAsk::Clear(_) => ("clear-window", removal::CLEAR_TITLE, removal::CLEAR_BUTTON, 118.0, 380.0),
            RemovalAsk::Leave(_) => ("leave-window", removal::LEAVE_TITLE, removal::LEAVE_BUTTON, 104.0, 390.0),
        };
        let [question, about] = self.texts();
        let agree = FormButton::danger("removal-agree", agree).width(wide).height(32.0);
        let agree = agree.on_click(cx.listener(|view, _, _, cx| view.agreed(cx)));
        let keep = FormButton::plain("removal-keep", removal::KEEP_BUTTON).width(88.0).height(32.0);
        let keep = keep.on_click(cx.listener(|_, _, _, cx| cx.emit(WindowClosed)));
        let is_leave = matches!(self.ask, RemovalAsk::Leave(_));
        let content = div()
            .child(div().role_text(TextRole::Body).text_color(pal.text_primary).child(question))
            .child(div().pt(pt(12.0)).role_text(TextRole::Label).text_color(pal.text_secondary).child(about))
            .when(is_leave, |el| el.child(self.silence(window, cx)))
            .child(div().flex().justify_between().pt(pt(20.0)).child(keep).child(agree));
        let width = (view_size(window).0 - 32.0).clamp(260.0, widest.max(260.0));
        FloatingWindow::asking(id, title, content, width).track_focus(&self.focus)
    }
}
