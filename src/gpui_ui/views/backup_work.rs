//! Backups of the account and their restore, which go on while the page about them is closed.

use std::sync::Arc;

use gpui::{
    div, relative, App, AppContext, Context, Div, Entity, Hsla, IntoElement, ParentElement, Styled, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};
use zeroize::Zeroizing;

use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::active_uin;
use crate::app_core::events::{BackupOperation, GuiEvent};
use crate::app_core::model::backup_page::{After, BackupPage, Job, MarkLine, Tone, NOT_STARTED};
use crate::app_core::worker::send_command;
use crate::auto_backup::AutoBackupView;
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::paint;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::ui_core::type_scale::{self, TextRole};

/// The page about backups, and the task that runs. It ends with the screen of the account.
#[derive(Default)]
pub struct BackupWork {
    pub(super) page: BackupPage,
    operation: Option<Arc<BackupOperation>>,
}

impl BackupWork {
    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    /// The running task was told to stop.
    pub(super) fn is_stopping(&self) -> bool {
        self.operation.as_ref().is_some_and(|operation| operation.is_cancelled())
    }
}

impl Drop for BackupWork {
    /// What would come back is for an account that is no longer on screen.
    fn drop(&mut self) {
        if let Some(operation) = &self.operation {
            operation.cancel();
        }
    }
}

impl Workspace {
    pub fn backup(&self) -> &BackupPage {
        &self.backup.page
    }

    /// Nothing holds the one-at-a-time slot, which the import of a Zalo Desktop backup shares.
    pub fn may_back_up(&self) -> bool {
        !self.backup.is_busy() && !self.sync.backup.is_busy()
    }

    /// A task about backups or files on Drive runs.
    pub fn is_backing_up(&self) -> bool {
        self.backup.is_busy()
    }

    /// Whether a restore waits for the next start.
    pub(super) fn is_restore_pending(&mut self, _: &Context<Self>) -> bool {
        self.backup.page.is_pending(&self.account.uin)
    }

    /// Close and start again, so the staged restore is put in place.
    pub(super) fn start_again(&mut self, cx: &mut Context<Self>) {
        cx.emit(WorkspaceEvent::StartAgain);
    }

    /// Change what the page shows.
    pub(super) fn on_backup_page<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut BackupPage, &str) -> R,
    ) -> R {
        let done = change(&mut self.backup.page, &self.account.uin);
        cx.notify();
        done
    }

    /// Saved settings of the account, or why they cannot be read.
    pub(super) fn saved_backup(&mut self) -> Result<AutoBackupView, String> {
        self.backup.page.saved(&self.account.uin)
    }

    /// Hand `job` to the worker, unless another task runs. Returns whether it went there.
    pub(super) fn start_job(&mut self, job: Job, cx: &mut Context<Self>) -> bool {
        if !self.may_back_up() {
            return false;
        }
        let operation =
            Arc::new(BackupOperation { account_id: self.account.uin.clone(), cancelled: Default::default() });
        let sent = send_command((job.command)(operation.clone()));
        self.backup.operation = sent.then_some(operation);
        self.backup.page.started(job.task, if sent { job.status } else { NOT_STARTED }, sent);
        cx.notify();
        sent
    }

    pub(super) fn stop_job(&mut self, cx: &mut Context<Self>) {
        if let Some(operation) = &self.backup.operation {
            operation.cancel();
            self.backup.page.stopping();
            cx.notify();
        }
    }

    /// The account that just signed in has no history on this machine.
    pub fn offer_restore(&mut self, cx: &mut Context<Self>) {
        self.backup.page.offer_restore();
        cx.notify();
    }

    /// What was restored, a line each.
    pub(super) fn restored(&mut self, _: &Context<Self>) -> Vec<MarkLine> {
        self.backup.page.restored(&self.account.uin)
    }

    /// Whether `operation` is the running task, of the account that is still signed in.
    fn runs(&self, operation: &Arc<BackupOperation>) -> bool {
        self.account.uin == operation.account_id
            && self.account.uin == active_uin()
            && self.backup.operation.as_ref().is_some_and(|running| Arc::ptr_eq(running, operation))
    }

    /// Take over news about backups.
    pub fn backup_event(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        match event {
            GuiEvent::AutoBackupDue(uin) if uin == self.account.uin && !self.stored_only => {
                self.start_job(Job::backup(true), cx);
            }
            GuiEvent::LocalBackupProgress { operation, phase } => {
                if self.runs(&operation) && !operation.is_cancelled() {
                    self.backup.page.status = phase;
                }
            }
            GuiEvent::LocalBackupFinished { operation, result } if self.runs(&operation) => {
                self.backup.operation = None;
                let news = self.backup.page.finish(&self.account.uin, result);
                let connected = news.iter().any(|after| matches!(after, After::DriveConnected));
                for after in news {
                    match after {
                        After::Told(text) => cx.emit(WorkspaceEvent::Told(text)),
                        After::Failed(text) => cx.emit(WorkspaceEvent::Failed(text)),
                        After::DriveConnected => self.retry_files(),
                        After::Start(job) => {
                            self.start_job(job, cx);
                        }
                    }
                }
                self.turn_store_on(cx);
                self.google_connected(connected, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Something was typed into the field of a password.
    fn type_secret(&mut self, secret: Secret, typed: &str, cx: &mut Context<Self>) {
        let stored = secret.of(&mut self.backup.page);
        if stored.as_str() != typed {
            *stored = Zeroizing::new(typed.to_owned());
            cx.notify();
        }
    }
}

/// A password of the page about backups.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Secret {
    /// For the backups made from now on.
    New,
    /// Of the copy that is restored.
    Restore,
}

impl Secret {
    fn of(self, page: &mut BackupPage) -> &mut Zeroizing<String> {
        match self {
            Self::New => &mut page.password,
            Self::Restore => &mut page.restore_password,
        }
    }
}

/// The field a password is typed into. It lives only as long as the password is asked for.
pub(super) struct SecretField {
    input: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl SecretField {
    /// The field for `secret`, a new one when there is none or its password was used. News of the
    /// field that change no text do not bring a used password back.
    pub fn keep<V: 'static>(
        slot: &mut Option<Self>,
        (secret, hint): (Secret, &'static str),
        workspace: &Entity<Workspace>,
        enter: fn(&mut V, &mut Window, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) {
        let used = workspace.update(cx, |view, _| secret.of(&mut view.backup.page).is_empty());
        if slot.as_ref().is_some_and(|field| !used || field.input.read(cx).value().is_empty()) {
            return;
        }
        workspace.update(cx, |view, _| *secret.of(&mut view.backup.page) = Zeroizing::default());
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).masked(true));
        let page = workspace.clone();
        let mut last = Zeroizing::<String>::default();
        let typed = cx.observe(&input, move |_, input, cx| {
            let typed = Zeroizing::new(input.read(cx).value().to_string());
            if typed == last {
                return;
            }
            last.clone_from(&typed);
            page.update(cx, |view, cx| view.type_secret(secret, &typed, cx));
            cx.notify();
        });
        let entered = cx.subscribe_in(&input, window, move |view, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                enter(view, window, cx);
            }
        });
        *slot = Some(Self { input, _subscriptions: [typed, entered] });
    }

    pub fn show(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.set_masked(!shown, window, cx));
    }

    pub fn draw(&self, name: &'static str) -> TextField {
        TextField::new(&self.input, name).height(super::settings_rows::LINE).tight()
    }
}

pub(super) fn tone_color(tone: Tone, cx: &App) -> Hsla {
    let pal = palette(cx);
    match tone {
        Tone::Good => pal.accent_online,
        Tone::Working => pal.link_text,
        Tone::Warning => pal.warning,
        Tone::Muted => pal.text_muted,
    }
}

/// Icon in its color, then a text that may go over several lines.
pub(super) fn mark_line((glyph, tone, text): MarkLine, cx: &App) -> Div {
    let mark = icon(glyph, type_scale::size(TextRole::Body)).mt(pt(2.0)).text_color(tone_color(tone, cx));
    let text = div().flex_1().min_w_0().child(text);
    div().flex().items_start().gap(pt(8.0)).role_text(TextRole::Body).child(mark).child(text)
}

/// Track that is filled to `done`, from 0 to 1.
pub(super) fn progress_bar(done: f32, cx: &App) -> Div {
    let pal = palette(cx);
    let bar = div().h_full().w(relative(done)).rounded(pt(4.0)).bg(pal.primary);
    div().w_full().h(pt(8.0)).rounded(pt(4.0)).bg(pal.bg_input).child(bar)
}

pub(super) fn working_mark(cx: &App) -> impl IntoElement {
    paint::spinner("backup-spinner", paint::SPINNER, palette(cx).primary)
}
