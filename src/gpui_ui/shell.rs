//! Root view of the main window: owns the settings, the event stream and what is on screen.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, AnyElement, AnyView, App, AppContext, Context, DispatchPhase, Empty, Entity, EventEmitter,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseDownEvent, MouseEvent, MouseMoveEvent,
    ParentElement, Render, ScrollEvent, Styled, Subscription, Task, WeakEntity, Window, WindowAppearance,
};
use gpui_component::WindowExt;

use super::bridge::{self, EventSource};
use super::components::floating_window::FloatingWindow;
use super::components::live::announce;
use super::components::popup::menu_has_focus;
use super::components::press::ClickHandler;
use super::files::FileAsk;
use super::files::Files;
use super::main_window::Closing;
use super::motion;
use super::scrolling::{self, Scrolling};
use super::shortcuts::{
    CopySelection, DuplicateTask, FindOnPage, Lock, NewOnPage, NextThread, NextUnread, OpenPage, PasteFiles,
    PreviousThread, PreviousUnread, QuickNote, Quit, SaveOnPage, SearchChat, ShowPrivacy, TakeScreenshot,
    ToggleQuickSwitch, ToggleShortcutSheet, ToggleTaskCapture,
};
use super::theme::{self, palette};
use super::title_bar::TitleBar;
use super::toasts::{ToastAction, Toasts};
use super::views::account_menu::{AccountMenu, AccountMenuEvent};
use super::views::backup_welcome::RestoreWelcome;
use super::views::bank_dialog::BankDialog;
use super::views::calls::{Calls, CallsEvent};
use super::views::chat_tools::ToolAsk;
use super::views::composer::PastedBy;
use super::views::contact_dialog::ContactDialog;
use super::views::corner_popup::{Asked, CornerPopup};
use super::views::document_viewer::{self, DocumentViewer};
use super::views::folder_dialog::{FolderDialog, FolderDialogClosed};
use super::views::folder_manager::{FolderManager, FolderManagerClosed};
use super::views::group_admin::GroupQuestionWindow;
use super::views::hidden_pin::{HiddenPin, HiddenPinEvent, PinFor};
use super::views::incoming::{Alert, Seat};
use super::views::invite_dialog::InviteDialog;
use super::views::label_manager::{LabelWindow, LabelWindowClosed};
use super::views::lock::{LockEvent, LockView};
use super::views::login::{LoginEvent, LoginView};
use super::views::logout;
use super::views::message_ops::MessageAsk;
use super::views::message_windows::{HistoryWindow, ReactorWindow, WindowClosed};
use super::views::note_stickies::{store_stickies, store_typed};
use super::views::notes_files::files_too_late;
use super::views::notes_page::{store_drafts, FILES_FIRST, MESSAGE_FIRST, OTHERS_UNSAVED};
use super::views::own_code::OwnCodeWindow;
use super::views::own_profile::OwnProfileWindow;
use super::views::passcode_form::{PasscodeForm, PasscodeFormEvent};
use super::views::phone_lookup::{PhoneDialog, PhoneDialogClosed};
use super::views::photo_viewer::{PhotoViewer, ViewerClosed};
use super::views::poll_dialog::PollDialog;
use super::views::print_window::{PrintEvent, PrintView};
use super::views::profile_sheet::ProfileWindow;
use super::views::quick_switch::{Picked, QuickSwitch};
use super::views::reminder_windows::{ReminderWindow, RemindersWindow};
use super::views::saved_window::SavedWindow;
use super::views::schedule_window::ScheduleWindow;
use super::views::settings::{SettingsEvent, SettingsWindow};
use super::views::settings_update::{notes_window, placed_card, update_window, CardClicks, UpdateClicks};
use super::views::share_dialog::{ShareClosed, ShareDialog};
use super::views::shared_cards::{CodeWindow, ToolQuestionWindow};
use super::views::shared_reminder_dialog::SharedReminderDialog;
use super::views::sync_menu::{SyncMenu, SyncMenuEvent};
use super::views::tasks_capture::{CaptureClosed, TaskCapture};
use super::views::thread_removal::{RemovalAsk, RemovalWindow, ThreadAsk};
use super::views::workspace::{Workspace, WorkspaceEvent};
use super::{fonts, main_window, pictures, shortcut_sheet};
use crate::account_bind;
use crate::account_manager::{
    account_epoch, active_stamp, has_any_saved_credentials, save_current_account_snapshot, set_active_uin, AccountStamp,
};
use crate::account_reset::{BEING_WIPED, WIPE_NEEDS_LOGIN};
use crate::app_core::attachments::pick_single_file;
use crate::app_core::desktop::{
    move_storage, pick_native_folder_dialog_result, reveal_in_file_manager, FolderPick, PickPurpose, PICK_BUSY,
};
use crate::app_core::events::{accept_login_attempt_event, BackupImageError, GuiEvent, UpdateCheckResult};
use crate::app_core::model::arrivals::{publish_known_threads, watch_vanishing, Turn};
use crate::app_core::model::calls::{is_video_key, BUSY};
use crate::app_core::model::corner_popup::announce_other_account;
use crate::app_core::model::downloads::Told;
use crate::app_core::model::hidden_pin::PinTask;
use crate::app_core::model::imports;
use crate::app_core::model::lock::{LockModel, LockTask};
use crate::app_core::model::notes::Notes;
use crate::app_core::model::other_accounts::OtherAccounts;
use crate::app_core::model::print_work::{self, PrintAsk};
use crate::app_core::model::stickers::Stickers;
use crate::app_core::model::stored_list::{Account, StoredList};
use crate::app_core::model::updates::{Updates, CALL_FIRST, INSTALLER_OPENED, PAGE_NOT_OPENED, VERSION};
use crate::app_core::settings::AppSettings;
use crate::app_core::textures::set_backup_media_scope;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::background_accounts::BackgroundActivity;
use crate::chat::PhoneLookupResult;
use crate::chat_motion::Motion;
use crate::event_budget::EVENT_BUDGET;
use crate::login::unix_now;
use crate::login_attempt::ATTEMPTS;
use crate::native_notifications::AuthorizationState;
use crate::task_editor::TaskRecovery;
use crate::thread_draft::LoadedDrafts;
use crate::ui_core::corner_popup::{CardAction, REPLY_SENT};
use crate::ui_core::document_viewer::{Document, DocumentView};
use crate::ui_core::lucide;
use crate::ui_core::map_viewer::is_large;
use crate::ui_core::navigation::{bare_arrow_steps_allowed, Direction, Page, CHEAT_SHEET_TITLE};
use crate::ui_core::overlay::{Overlay, OverlayStack};
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::settings_search::SettingsTab;
use crate::ui_core::thread_row::window_title;
use crate::ui_core::title_bar::LOCK_NEEDS_LOGIN;
use crate::ui_core::toast::ToastKind;
use crate::update_flow::Stage;

/// Time a new toast takes to appear at normal animation speed, and the least it may take.
const TOAST_SLIDE: f32 = 0.18;
const TOAST_SLIDE_MIN: f32 = 0.05;

/// How often the lock looks at the clocks.
const LOCK_CLOCK: Duration = Duration::from_secs(5);
/// Turns of that clock between two times that an unused window gives memory back.
const IDLE_TURNS: u32 = 12;
/// Bytes of pictures kept while the window is hidden or locked, and while another one is used.
const HIDDEN_PICTURES: u64 = 4 * 1024 * 1024;
const UNUSED_PICTURES: u64 = 8 * 1024 * 1024;

/// Time to tell the server that a call ended because the app does.
const HANG_UP: Duration = Duration::from_millis(80);

/// Finish the work of the main screen and its call before the app ends. The shell may be gone by
/// then, with its window; it tells in `ended` whether it ended a call.
fn end_call_on_quit(shell: WeakEntity<Shell>, ended: Rc<Cell<bool>>, cx: &App) {
    cx.on_app_quit(move |cx| {
        let _ = shell.update(cx, |shell, cx| {
            shell.leave_workspace(cx);
            ended.set(ended.get() || shell.end_call(cx));
        });
        let told = ended.get().then(|| cx.background_executor().timer(HANG_UP));
        async move {
            if let Some(told) = told {
                told.await;
            }
        }
    })
    .detach();
}

/// What the app knows when its window opens.
pub struct Start {
    pub settings: AppSettings,
    /// The account the last session left signed in.
    pub account: Option<Account>,
    /// Id of the account whose login the server ended. Its stored messages can still be read.
    pub expired: Option<String>,
    pub lock: LockModel,
    /// Whether this device keeps an account the lock could protect.
    pub has_accounts: bool,
}

pub struct Shell {
    settings: Entity<AppSettings>,
    /// Shown while somebody is signed in.
    workspace: Option<Entity<Workspace>>,
    /// The stored conversations of an account that is still being opened.
    early_list: Option<Box<StoredList>>,
    expired: Option<String>,
    /// Sticker packs of the last screen, for the next one.
    stickers: Option<Stickers>,
    /// Unsaved tasks of the accounts shown before.
    task_drafts: TaskRecovery,
    /// The same with its notes, of which some may still be on their way to the store.
    notes: Option<Notes>,
    /// Shown while nobody is signed in.
    login: Option<Entity<LoginView>>,
    lock: Entity<LockView>,
    calls: Entity<Calls>,
    /// Whether this device keeps an account the lock could protect.
    has_accounts: bool,
    /// A saved account is being opened.
    switching: bool,
    /// Notices that came while the app was locked.
    held: Vec<(String, ToastKind, Option<ToastAction>)>,
    /// What Esc closes, and the order it is drawn in.
    overlays: OverlayStack,
    quick_switch: Option<Entity<QuickSwitch>>,
    task_capture: Option<Entity<TaskCapture>>,
    hidden_pin: Option<Entity<HiddenPin>>,
    lock_setup: Option<Entity<PasscodeForm>>,
    settings_window: Option<Entity<SettingsWindow>>,
    account_menu: Option<Entity<AccountMenu>>,
    sync_menu: Option<Entity<SyncMenu>>,
    /// What came for the accounts that are not on screen.
    others: Entity<OtherAccounts>,
    /// Finds accounts by phone number. Keeps its last answer while closed.
    phone: Option<Entity<PhoneDialog>>,
    folder: Option<Entity<FolderDialog>>,
    label_window: Option<Entity<LabelWindow>>,
    folder_window: Option<Entity<FolderManager>>,
    updates: Entity<Updates>,
    /// How much of the lower edge of the window the card about a release takes, in points.
    card_takes: Rc<Cell<f32>>,
    /// Whether macOS lets the app show notifications, once asked.
    notification_access: Entity<AuthorizationState>,
    /// What an update put in place, until the app starts again.
    installed: Option<PathBuf>,
    /// The account that signed in here for the first time and was not asked about a backup yet.
    offers: Option<String>,
    /// Asks it. Over everything else until answered.
    welcome: Option<Entity<RestoreWelcome>>,
    /// Shares a message, shows who reacted to one or what it said before, or asks about a conversation.
    about_message: Option<(Overlay, AnyView)>,
    reminders: Option<Entity<RemindersWindow>>,
    /// A dialog for a file or folder is open.
    picking: bool,
    events: Rc<EventSource>,
    /// History is being read from files.
    importing: bool,
    scrolling: Entity<Scrolling>,
    toasts: Entity<Toasts>,
    files: Entity<Files>,
    /// The window for new messages in the corner of the screen.
    corner: Entity<CornerPopup>,
    photo_viewer: Option<Entity<PhotoViewer>>,
    document_viewer: Option<Entity<DocumentViewer>>,
    /// The window that prints a photo.
    print: Option<Entity<PrintView>>,
    /// The font choice in use.
    font: String,
    /// Light or dark, as the system declares it.
    system: Option<WindowAppearance>,
    /// Whether light means that the system said so.
    system_answers: bool,
    /// Has the focus while no control does, so that shortcuts reach this view.
    focus: FocusHandle,
    /// Turns of the clock since the window was last used.
    idle_turns: u32,
    _tasks: [Task<()>; 2],
    _subscriptions: [Subscription; 11],
}

impl Shell {
    pub fn new(start: Start, source: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Start { settings, account, expired, lock, has_accounts } = start;
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            shell.follow_system(window, cx);
        });
        let system = declared(window.appearance());
        apply_theme(&settings, system, cx);
        motion::apply(motion_of(&settings), cx);
        let slide = toast_slide(&settings);
        let font = settings.font_family.clone();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| match &shell.settings_window {
            Some(settings) if shell.top_overlay() == Some(Overlay::Settings) => {
                settings.read(cx).focus_handle().focus(window, cx);
            }
            _ => shell.focus.focus(window, cx),
        });
        let settings = cx.new(|_| settings);
        let sped = cx.observe(&settings, |_, settings, cx| motion::apply(motion_of(settings.read(cx)), cx));
        let calls = cx.new(|_| Calls::new(settings.clone(), lock.locked));
        let called = cx.subscribe(&calls, |shell, _, event, cx| match event {
            CallsEvent::Told(text) => shell.toast(text.clone(), ToastKind::Info, cx),
            CallsEvent::Rings => main_window::ring(cx),
        });
        let lock = cx.new(|cx| LockView::new(lock, calls.clone(), window, cx));
        let unlocked = cx.subscribe_in(&lock, window, |shell, _, event, window, cx| match event {
            LockEvent::Opened => shell.unlocked(window, cx),
            LockEvent::Due => shell.close_lock(window, cx),
        });
        let lock_changed = cx.observe(&lock, |_, _, cx| cx.notify());
        let ended = Rc::new(Cell::new(false));
        end_call_on_quit(cx.weak_entity(), ended.clone(), cx);
        cx.on_release(move |shell, cx| {
            shell.leave_workspace(cx);
            ended.set(ended.get() || shell.end_call(cx));
        })
        .detach();
        let clock = cx.spawn_in(window, async move |shell, cx| loop {
            cx.background_executor().timer(LOCK_CLOCK).await;
            if shell.update_in(cx, Self::follow_clock).is_err() {
                break;
            }
        });
        let events = Rc::new(source);
        let toasts = cx.new(|cx| Toasts::new(slide, cx));
        let clicked = cx.subscribe(&toasts, |shell, _, action, cx| shell.toast_clicked(action, cx));
        let files = cx.new(|_| Files::new(settings.clone()).telling(events.sender().clone()));
        let updates = cx.new(|_| Updates::default());
        let released = cx.observe(&updates, |_, _, cx| cx.notify());
        let told = cx.subscribe(&files, |shell, _, told, cx| shell.told(told.clone(), cx));
        let main = Window::window_handle(window);
        let corner = cx.new(|_| CornerPopup::new(settings.clone(), lock.clone(), main));
        let news = cx.observe(&corner, |_, _, cx| cx.notify());
        let asked =
            cx.subscribe_in(&corner, window, |shell, _, action, window, cx| shell.on_corner(*action, window, cx));
        let mut shell = Self {
            scrolling: Scrolling::new(settings.clone(), cx),
            settings,
            workspace: None,
            early_list: None,
            expired,
            stickers: None,
            task_drafts: TaskRecovery::default(),
            notes: None,
            login: None,
            lock,
            calls,
            has_accounts,
            switching: false,
            held: Vec::new(),
            overlays: OverlayStack::default(),
            quick_switch: None,
            task_capture: None,
            hidden_pin: None,
            lock_setup: None,
            settings_window: None,
            account_menu: None,
            sync_menu: None,
            others: cx.new(|_| OtherAccounts::default()),
            phone: None,
            folder: None,
            label_window: None,
            folder_window: None,
            updates,
            card_takes: Rc::default(),
            notification_access: cx.new(|_| AuthorizationState::default()),
            installed: None,
            offers: None,
            welcome: None,
            about_message: None,
            reminders: None,
            picking: false,
            events: events.clone(),
            importing: false,
            toasts,
            files,
            corner,
            photo_viewer: None,
            document_viewer: None,
            print: None,
            font,
            system,
            system_answers: false,
            focus,
            idle_turns: 0,
            _tasks: [bridge::pump(events, Self::take_event, window, cx), clock],
            _subscriptions: [
                sped,
                appearance,
                focus_lost,
                unlocked,
                lock_changed,
                clicked,
                told,
                called,
                asked,
                released,
                news,
            ],
        };
        match account {
            Some(account) => shell.show_workspace(account, window, cx),
            None => {
                shell.show_login(window, cx);
            }
        }
        shell
    }

    pub fn login(&self) -> Option<&Entity<LoginView>> {
        self.login.as_ref()
    }

    pub fn lock(&self) -> &Entity<LockView> {
        &self.lock
    }

    pub fn calls(&self) -> &Entity<Calls> {
        &self.calls
    }

    pub fn toasts(&self) -> &Entity<Toasts> {
        &self.toasts
    }

    pub fn workspace(&self) -> Option<&Entity<Workspace>> {
        self.workspace.as_ref()
    }

    /// Id of the signed-in account.
    pub fn account<'a>(&self, cx: &'a App) -> Option<&'a str> {
        self.workspace.as_ref().map(|workspace| workspace.read(cx).account().uin.as_str())
    }

    fn is_locked(&self, cx: &App) -> bool {
        self.lock.read(cx).model().locked
    }

    fn show_login(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<LoginView> {
        let speed = animation_speed(self.settings.read(cx));
        let login = cx.new(|cx| LoginView::new(speed, window, cx));
        cx.subscribe_in(&login, window, |shell, _, event, window, cx| match event {
            LoginEvent::Toast(text, kind) => shell.toast(text.clone(), *kind, cx),
            LoginEvent::OpenAccount(uin) => {
                shell.open_account(uin.clone(), window, cx);
            }
            LoginEvent::AccountDeleted(uin) => {
                shell.has_accounts = has_any_saved_credentials();
                if shell.expired.as_ref() == Some(uin) {
                    shell.expired = None;
                    shell.early_list = None;
                }
                cx.notify();
            }
        })
        .detach();
        self.login = Some(login.clone());
        login
    }

    fn show_workspace(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        set_backup_media_scope(&account.uin);
        pictures::forget_requests(cx);
        self.close_print(cx);
        let early = self.early_list.take().filter(|list| list.account.uin == account.uin);
        let settings = self.settings.clone();
        let stored_only = self.expired.as_ref() == Some(&account.uin);
        let files = self.files.clone();
        let access = self.notification_access.clone();
        let news = (self.corner.clone(), self.updates.clone(), access, self.events.sender().clone());
        let workspace = cx.new(|cx| Workspace::new(account, settings, files, news, stored_only, window, cx));
        cx.subscribe_in(&workspace, window, |shell, _, event, window, cx| match event {
            WorkspaceEvent::Alert(alert) => main_window::alert(alert, window.is_window_active(), cx),
            WorkspaceEvent::Settings => shell.toggle_settings(window, cx),
            WorkspaceEvent::SyncMenu => shell.toggle_sync_menu(window, cx),
            WorkspaceEvent::SyncSettings => shell.open_settings_at(SettingsTab::Sync, window, cx),
            WorkspaceEvent::BackupSettings => shell.open_settings_at(SettingsTab::Backup, window, cx),
            WorkspaceEvent::PrivacySettings => shell.open_settings_at(SettingsTab::Privacy, window, cx),
            WorkspaceEvent::StartAgain => shell.start_again(None, window, cx),
            WorkspaceEvent::InstallUpdate => {
                shell.change_updates(cx, |updates| updates.show(false));
                shell.install_update(window, cx);
            }
            WorkspaceEvent::AccountMenu => shell.toggle_account_menu(window, cx),
            WorkspaceEvent::LookUp { ask } => shell.look_up_phone(*ask, window, cx),
            WorkspaceEvent::CaptureTask => shell.toggle_task_capture(&ToggleTaskCapture, window, cx),
            WorkspaceEvent::TaskMade { text, account, id, revision } => {
                let undo = ToastAction::DeleteTask { account: account.clone(), id: *id, revision: *revision };
                shell.toast_with(text.clone(), ToastKind::Info, Some(undo), cx);
            }
            WorkspaceEvent::Call(callee, label) => {
                shell.calls.update(cx, |calls, cx| calls.start(callee.clone(), label, cx));
            }
            WorkspaceEvent::Told(text) => shell.toast(text.clone(), ToastKind::Info, cx),
            WorkspaceEvent::Warned(text) => shell.toast(text.clone(), ToastKind::Warning, cx),
            WorkspaceEvent::Failed(text) => shell.toast(text.clone(), ToastKind::Error, cx),
            WorkspaceEvent::Offered { text, kind, action } => {
                shell.toast_with(text.clone(), *kind, Some(action.clone()), cx);
            }
            WorkspaceEvent::ManageLabels { create } => shell.manage_labels(*create, window, cx),
            WorkspaceEvent::ManageFolders => shell.manage_folders(window, cx),
            WorkspaceEvent::AskFolder => shell.ask_folder(window, cx),
            WorkspaceEvent::AskMessage(ask) => shell.ask_message(ask.clone(), window, cx),
            WorkspaceEvent::AskThread(ask) => shell.ask_thread(ask.clone(), window, cx),
            WorkspaceEvent::ShowPhoto(photos, at) => shell.show_photo(photos.clone(), *at, window, cx),
            WorkspaceEvent::Print(ask) => shell.print_photo(ask.clone(), cx),
            WorkspaceEvent::ShowDocument(document, view) => {
                shell.show_document(document.clone(), view.clone(), window, cx);
            }
            WorkspaceEvent::AskPin(id) => shell.ask_pin(id.clone(), PinFor::Opening, window, cx),
            WorkspaceEvent::AskPinToShow(id) => shell.ask_pin(id.clone(), PinFor::Showing, window, cx),
        })
        .detach();
        if let Some(drafts) = self.leave_workspace(cx).filter(|(uin, _)| *uin == workspace.read(cx).account().uin) {
            workspace.update(cx, |workspace, _| workspace.keep_drafts(drafts.1));
        }
        if let Some(stickers) = self.stickers.take() {
            workspace.update(cx, |workspace, _| workspace.keep_stickers(stickers));
        }
        let drafts = std::mem::take(&mut self.task_drafts);
        workspace.update(cx, |workspace, _| workspace.keep_task_recovery(drafts));
        if let Some(notes) = self.notes.take() {
            workspace.update(cx, |workspace, cx| workspace.keep_notes(notes, cx));
        }
        let locked = self.is_locked(cx);
        workspace.update(cx, |workspace, cx| workspace.set_notes_locked(locked, cx));
        if let Some(tx) = WORKER_TX.get().filter(|_| !stored_only) {
            // Sends that a closed app left behind.
            let origin = AccountStamp::new(workspace.read(cx).account().uin.clone(), account_epoch());
            let _ = tx.send(WorkerCmd::ReconcileOutbox { origin });
        }
        self.corner.update(cx, |corner, cx| corner.follow_account(Some(workspace.downgrade()), cx));
        self.calls.update(cx, |calls, _| calls.follow(&workspace));
        self.workspace = Some(workspace);
        self.offer_restore(cx);
        self.files.update(cx, |files, _| files.leave_account());
        self.phone = None;
        self.folder = None;
        self.about_message = None;
        self.reminders = None;
        self.photo_viewer = None;
        if let Some(list) = early {
            self.stored_list(list, window, cx);
        }
    }

    /// Store what was typed on the main screen before it closes. Returns the account and its drafts.
    fn leave_workspace(&mut self, cx: &mut App) -> Option<(String, LoadedDrafts)> {
        if let Some(settings) = &self.settings_window {
            settings.update(cx, |settings, cx| settings.finish(cx));
        }
        if let Some(viewer) = self.document_viewer.take() {
            viewer.update(cx, |viewer, cx| viewer.finish(cx));
            self.overlays.close(Overlay::DocViewer);
        }
        let workspace = self.workspace.as_ref()?;
        workspace.update(cx, |view, cx| {
            view.forget_documents(cx);
            view.free_previews(cx);
        });
        self.stickers = Some(workspace.update(cx, |view, _| view.take_stickers()));
        self.task_drafts = workspace.update(cx, |view, cx| view.take_task_recovery(cx));
        self.notes = Some(workspace.update(cx, |view, cx| view.take_notes(cx)));
        workspace.update(cx, |view, cx| Some((view.account().uin.clone(), view.put_drafts_aside(cx)?)))
    }

    fn stored_list(&mut self, list: Box<StoredList>, window: &mut Window, cx: &mut Context<Self>) {
        // Asking for a login code starts a new turn, which must not take the history away.
        let is_history = self.workspace.is_none() && self.expired.as_ref() == Some(&list.account.uin);
        let is_awaited = self.workspace.as_ref().is_some_and(|view| view.read(cx).awaits(&list.account.uin));
        if list.epoch != account_epoch() && !is_history {
            if is_awaited {
                self.early_list = Some(list);
            }
            return;
        }
        if self.account(cx) == Some(list.account.uin.as_str()) {
            self.load_list(list, window, cx);
        } else {
            self.early_list = Some(list);
        }
        cx.notify();
    }

    fn load_list(&mut self, list: Box<StoredList>, window: &mut Window, cx: &mut Context<Self>) {
        if list.labels.is_none() {
            self.toast("Không đọc được đầy đủ dữ liệu đã lưu trên máy.", ToastKind::Warning, cx);
        }
        self.early_list = None;
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |workspace, cx| workspace.load(*list, window, cx));
        }
    }

    /// Change the main screen, unless the lock or something open above it takes the keys.
    fn on_workspace(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        if let Some(workspace) = self.workspace.as_ref().filter(|_| !self.is_locked(cx)) {
            workspace.update(cx, change);
        }
    }

    fn toast(&mut self, text: impl Into<String>, kind: ToastKind, cx: &mut Context<Self>) {
        self.toast_with(text, kind, None, cx);
    }

    fn toast_with(
        &mut self,
        text: impl Into<String>,
        kind: ToastKind,
        action: Option<ToastAction>,
        cx: &mut Context<Self>,
    ) {
        if self.is_locked(cx) {
            self.held.push((text.into(), kind, action));
        } else {
            self.toasts.update(cx, |toasts, cx| toasts.push_with(text, kind, action, cx));
        }
    }

    /// Say how it went with a file.
    fn told(&mut self, told: Told, cx: &mut Context<Self>) {
        match told {
            Told::Info(text) => self.toast(text, ToastKind::Info, cx),
            Told::Failed(text) => self.toast(text, ToastKind::Error, cx),
            Told::NotSaved { text, url, file_name } => {
                self.toast_with(text, ToastKind::Error, Some(ToastAction::SaveAgain { url, file_name }), cx);
            }
            Told::Saved { text, path } => {
                self.toast_with(text, ToastKind::Info, Some(ToastAction::Reveal(path)), cx);
            }
        }
    }

    fn toast_clicked(&mut self, action: &ToastAction, cx: &mut Context<Self>) {
        match action.clone() {
            ToastAction::Reveal(path) => reveal_in_file_manager(&path),
            ToastAction::SaveAgain { url, file_name } => {
                let ask = FileAsk::Save { url, file_name };
                self.files.update(cx, |files, cx| files.ask(ask, active_stamp(), cx));
            }
            ToastAction::DeleteTask { account, id, revision } => {
                self.on_workspace(cx, |view, cx| view.undo_task_create(&account, id, revision, cx));
            }
            ToastAction::UndoNote { before, after_revision } => {
                self.on_workspace(cx, |view, cx| view.undo_note(*before, after_revision, cx));
            }
            ToastAction::SaveNote => self.on_workspace(cx, |view, cx| view.save_note_now(true, cx)),
        }
    }

    /// Show the photo at `at` large, with the others beside it.
    fn show_photo(&mut self, photos: Rc<[GalleryPhoto]>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        self.close_overlay(Overlay::ImageViewer, window, cx);
        let viewer = cx.new(|cx| PhotoViewer::new(photos, at, workspace, window, cx));
        let close = |shell: &mut Self,
                     _: &Entity<PhotoViewer>,
                     _: &ViewerClosed,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            shell.close_overlay(Overlay::ImageViewer, window, cx);
        };
        cx.subscribe_in(&viewer, window, close).detach();
        self.photo_viewer = Some(viewer);
        self.overlays.open(Overlay::ImageViewer);
        cx.notify();
    }

    /// Open the window that prints a photo, or show this one in it.
    fn print_photo(&mut self, ask: PrintAsk, cx: &mut Context<Self>) {
        if self.is_locked(cx) {
            return;
        }
        if let Some(print) = &self.print {
            return print.update(cx, |print, cx| print.show(ask, cx));
        }
        let print = PrintView::open(ask, self.settings.clone(), self.lock.clone(), cx);
        cx.subscribe(&print, |shell, print, event, cx| match event {
            PrintEvent::Closed => _ = shell.print.take_if(|open| *open == print),
            PrintEvent::Told(told) => shell.told(told.clone(), cx),
        })
        .detach();
        self.print = Some(print);
    }

    /// Hand on an answer about printing, which the user hears also when the window is closed.
    fn print_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        if let Some(print) = &self.print {
            print.update(cx, |print, cx| print.came(event, cx));
        } else if let Some(told) = print_work::came(None, event).told {
            self.told(told, cx);
        }
    }

    fn close_print(&mut self, cx: &mut Context<Self>) {
        if let Some(print) = self.print.take() {
            print.update(cx, |print, cx| print.close(cx));
        }
    }

    pub fn print_window(&self) -> Option<&Entity<PrintView>> {
        self.print.as_ref()
    }

    pub fn photo_viewer(&self) -> Option<&Entity<PhotoViewer>> {
        self.photo_viewer.as_ref()
    }

    /// Show a document whose preview came.
    fn show_document(
        &mut self,
        document: Arc<Document>,
        view: DocumentView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        self.close_overlay(Overlay::DocViewer, window, cx);
        let viewer = cx.new(|cx| DocumentViewer::new(document, view, workspace, window, cx));
        cx.subscribe_in(&viewer, window, |shell, _, _: &document_viewer::ViewerClosed, window, cx| {
            shell.close_overlay(Overlay::DocViewer, window, cx);
        })
        .detach();
        self.document_viewer = Some(viewer);
        self.overlays.open(Overlay::DocViewer);
        cx.notify();
    }

    pub fn document_viewer(&self) -> Option<&Entity<DocumentViewer>> {
        self.document_viewer.as_ref()
    }

    fn show_held_toasts(&mut self, cx: &mut Context<Self>) {
        for (text, kind, action) in std::mem::take(&mut self.held) {
            self.toast_with(text, kind, action, cx);
        }
    }

    /// Take every event that waits, before the turn of the account on screen ends: messages that
    /// came for it would be dropped after that, and the worker does not send them again.
    fn take_waiting_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let events = self.events.clone();
        while events.drain(EVENT_BUDGET, |event| self.take_event(event, window, cx)) {}
    }

    /// Whether the open note is stored. Otherwise does `then` once it is, unless that fails, which
    /// the user is told.
    fn note_is_stored(
        &self,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |view, cx| view.take_marked_text(cx));
        }
        let Some(workspace) = self.workspace.as_ref().filter(|view| view.read(cx).note_waits()) else { return true };
        let then = Self::later(then, window, cx);
        workspace.update(cx, |view, cx| view.after_saving_note(Box::new(move |_, cx| then(cx)), cx));
        false
    }

    /// `then` for when the main screen, which is being changed, is free again.
    fn later(
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl FnOnce(&mut App) + 'static {
        let (shell, window) = (cx.weak_entity(), window.window_handle());
        move |cx| {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = shell.update(cx, |shell, cx| then(shell, window, cx));
                });
            });
        }
    }

    /// Whether nothing of the notes and tasks would be lost if the app ended now. Otherwise does `then` once
    /// that is so.
    pub(super) fn may_quit(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tasks_let_quit(cx) {
            return false;
        }
        let Some(workspace) = &self.workspace else { return self.kept_notes_may_go(then, window, cx) };
        workspace.update(cx, |view, cx| view.take_marked_text(cx));
        if !workspace.read(cx).notes_hold_app() {
            return true;
        }
        let then = Self::later(then, window, cx);
        workspace.update(cx, |view, cx| view.before_quitting(Box::new(move |_, cx| then(cx)), cx));
        false
    }

    /// The same on the login screen, for what the accounts before left.
    fn kept_notes_may_go(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(notes) = &mut self.notes else { return true };
        notes.settle_saves();
        let first = [
            (notes.holds_unseen(), MESSAGE_FIRST),
            (notes.editor.picking.is_some(), FILES_FIRST),
            (notes.stickies.unsaved_account().is_some(), BEING_WIPED),
        ];
        if let Some((_, text)) = first.into_iter().find(|(holds, _)| *holds) {
            self.toast(text, ToastKind::Info, cx);
            return false;
        }
        let left = store_drafts(notes, None);
        if left.is_empty() {
            return true;
        }
        let then = Self::later(then, window, cx);
        let left = cx.background_spawn(async move { left.into_iter().for_each(|answer| _ = answer.recv()) });
        cx.spawn(async move |shell, cx| {
            left.await;
            let _ = shell.update(cx, |shell, cx| {
                let Some(notes) = &mut shell.notes else { return };
                notes.settle_saves();
                if notes.unsaved_accounts().is_empty() {
                    then(cx);
                } else {
                    shell.toast(OTHERS_UNSAVED, ToastKind::Error, cx);
                }
            });
        })
        .detach();
        false
    }

    /// "Thoát" of the tray. Returns whether the app may end now.
    pub(super) fn quits_now(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let quits = self.may_quit(|shell, window, cx| shell.on_quit(&Quit, window, cx), window, cx);
        if !quits {
            self.show_task_question(window, cx);
        }
        quits
    }

    /// Whether there is a call, which belongs to the account on screen. The user is told so.
    fn call_goes_on(&mut self, told: &'static str, cx: &mut Context<Self>) -> bool {
        let live = self.calls.read(cx).is_live();
        if live {
            self.toast(told, ToastKind::Info, cx);
        } else {
            self.calls.update(cx, |calls, cx| calls.drop_call(cx));
        }
        live
    }

    fn open_account(&mut self, uin: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.call_goes_on(BUSY, cx) {
            return;
        }
        let again = uin.clone();
        if !self.note_is_stored(move |shell, window, cx| shell.open_account(again, window, cx), window, cx) {
            return;
        }
        self.take_waiting_events(window, cx);
        if self.switching || !self.may_leave_task(false, cx) {
            return;
        }
        if let Some(settings) = &self.settings_window {
            settings.update(cx, |settings, cx| settings.finish(cx));
        }
        let seq = account_bind::raise_switch();
        let command = WorkerCmd::SwitchAccount { target_uin: uin, seq };
        self.switching = WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok());
        if self.switching {
            if let Some(workspace) = &self.workspace {
                workspace.update(cx, |workspace, cx| workspace.begin_switch(cx));
            }
        } else {
            account_bind::finish_switch(seq);
            self.toast("Không gửi được yêu cầu chuyển tài khoản. Vui lòng thử lại.", ToastKind::Error, cx);
        }
    }

    /// The account on screen stays, and what came for it meanwhile is taken now.
    fn switch_ended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switching = false;
        self.calls.update(cx, |calls, _| _ = calls.take_early());
        let seat = self.seat(window, cx);
        self.on_loaded(cx, |view, cx| view.end_switch(seat, window, cx));
    }

    fn seat(&self, window: &Window, cx: &App) -> Seat {
        let lock = self.lock.read(cx).model();
        Seat { focused: window.is_window_active() && !lock.locked, masked: lock.masks_notifications() }
    }

    fn signed_in(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(window, cx);
        self.switching = false;
        self.has_accounts = true;
        self.expired = None;
        self.login = None;
        self.others.update(cx, |others, _| others.opened(&account.uin));
        self.keep_preferences(&account.uin, cx);
        self.show_workspace(account, window, cx);
        let early = self.calls.update(cx, |calls, cx| {
            calls.drop_call(cx);
            calls.take_early()
        });
        if let Some(call) = early {
            self.call_event(call, cx);
        }
        if !self.is_locked(cx) {
            self.lock.update(cx, |lock, cx| lock.note_activity(cx));
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// End the call because the app does. Returns whether there was one.
    fn end_call(&self, cx: &mut App) -> bool {
        self.calls.update(cx, |calls, cx| {
            let ends = calls.active().is_some();
            calls.hang_up(cx);
            ends
        })
    }

    fn call_event(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        let switching = self.switching;
        if !matches!(&event, GuiEvent::CallStateChanged(state) if state == "free") {
            self.on_loaded(cx, |view, cx| view.silence_recordings(cx));
        }
        self.calls.update(cx, |calls, cx| calls.came(event, switching, cx));
    }

    /// Put away the settings of the account shown until now and take those of `uin`.
    fn keep_preferences(&self, uin: &str, cx: &mut Context<Self>) {
        let before = self.account(cx).map(str::to_owned);
        self.settings.update(cx, |settings, _| {
            settings.switch_account_preferences(before.as_deref(), uin, unix_now());
            settings.save();
        });
    }

    /// Show the login screen again and ask for a new code.
    fn signed_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(window, cx);
        self.switching = false;
        self.others.update(cx, |others, _| others.signed_out());
        self.put_workspace_away(window, cx);
        let login = self.show_login(window, cx);
        login.update(cx, |login, cx| login.restart(window, cx));
        cx.notify();
    }

    /// Store what the main screen holds and close it.
    fn put_workspace_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_print(cx);
        self.calls.update(cx, |calls, cx| calls.leave(cx));
        if self.workspace.is_some() {
            self.leave_workspace(cx);
            self.keep_preferences("", cx);
            self.workspace = None;
            self.corner.update(cx, |corner, cx| corner.follow_account(None, cx));
            main_window::show_unread(0, window, cx);
            self.files.update(cx, |files, _| files.leave_account());
            self.phone = None;
            self.folder = None;
            self.about_message = None;
            set_backup_media_scope("");
            window.set_window_title(&window_title(0));
        }
        self.early_list = None;
        self.expired = None;
    }

    /// Show the login screen for one more account. The current one stays signed in on this device.
    fn add_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.as_ref().is_some_and(|view| view.read(cx).is_wiping()) {
            return self.toast(BEING_WIPED, ToastKind::Info, cx);
        }
        if self.call_goes_on(BUSY, cx) {
            return;
        }
        if !self.note_is_stored(Self::add_account, window, cx) {
            return;
        }
        self.take_waiting_events(window, cx);
        let Some(uin) = self.account(cx).map(str::to_owned).filter(|_| !self.switching) else { return };
        if !self.may_leave_task(false, cx) {
            return self.close_overlays(window, cx);
        }
        if let Err(error) = save_current_account_snapshot(&uin) {
            return self.toast(format!("⚠️ Không lưu được phiên hiện tại: {error}"), ToastKind::Error, cx);
        }
        self.close_overlays(window, cx);
        self.put_workspace_away(window, cx);
        set_active_uin("");
        crate::socket::revoke_active_owner();
        let nobody = Turn::new("", 0, false);
        publish_known_threads(&nobody, &[]);
        watch_vanishing(&nobody, &[]);
        let login = self.show_login(window, cx);
        login.update(cx, |login, cx| {
            login.add_to(uin, cx);
            login.restart(window, cx);
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn ask_to_log_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(Overlay::Settings, window, cx);
        if !self.may_leave_task(false, cx) {
            return;
        }
        self.overlays.open(Overlay::LogoutConfirm);
        cx.notify();
    }

    /// The worker answers with [`GuiEvent::LoggedOut`], which shows the login screen.
    fn log_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.note_is_stored(Self::log_out, window, cx) {
            return self.close_overlay(Overlay::LogoutConfirm, window, cx);
        }
        self.take_waiting_events(window, cx);
        self.close_overlay(Overlay::LogoutConfirm, window, cx);
        if let Some(uin) = self.account(cx) {
            // Without it the account needs a new code, but the user is out all the same.
            if let Err(error) = save_current_account_snapshot(uin) {
                crate::logger::log_error("gpui::log_out", &format!("login not kept: {error}"));
            }
        }
        if !WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::Logout).is_ok()) {
            self.toast("Không gửi được yêu cầu đăng xuất. Vui lòng thử lại.", ToastKind::Error, cx);
        }
    }

    /// The server ended the login of the account: show the login screen, where the worker sends a new
    /// code, and keep the conversations for reading. The preferences of the account stay in use, or
    /// hidden conversations would open there without their PIN.
    fn session_expired(&mut self, reason: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.switching {
            self.switch_ended(window, cx);
        }
        self.calls.update(cx, |calls, cx| calls.leave(cx));
        if let Some(workspace) = self.workspace.clone() {
            self.close_overlays(window, cx);
            self.close_print(cx);
            self.task_drafts = workspace.update(cx, |workspace, cx| workspace.take_task_recovery(cx));
            let list = workspace.update(cx, |workspace, cx| workspace.take_list(cx));
            self.notes = Some(workspace.update(cx, |workspace, cx| workspace.take_notes(cx)));
            self.settings.update(cx, |settings, _| {
                settings.save_account_preferences(&list.account.uin);
                settings.save();
            });
            self.expired = Some(list.account.uin.clone());
            if self.early_list.as_ref().is_none_or(|early| early.account.uin != list.account.uin) {
                self.early_list = Some(Box::new(list));
            }
            self.workspace = None;
            self.files.update(cx, |files, _| files.leave_account());
            self.phone = None;
            self.folder = None;
            self.about_message = None;
            window.set_window_title(&window_title(0));
            self.show_login(window, cx);
        } else if self.login.as_ref().is_some_and(|login| login.read(cx).model().qr.has_code) {
            return;
        }
        let status = format!("{reason} — Quét mã QR bên dưới để khôi phục phiên trực tuyến.");
        self.on_login(cx, |login, cx| login.wait(status, window, cx));
        cx.notify();
    }

    /// The overlay Esc closes now.
    pub fn top_overlay(&self) -> Option<Overlay> {
        self.overlays.top()
    }

    /// Pass an event of the worker to the screens it concerns.
    /// Handle `event` in one go with the live messages that wait right behind it.
    fn take_event(&mut self, event: GuiEvent, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.workspace.as_ref().map(|view| view.read(cx));
        let event = self.events.with_followers(event, |id| view.is_some_and(|view| view.lists(id)));
        self.on_event(event, window, cx);
    }

    pub fn on_event(&mut self, event: GuiEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(event) = accept_login_attempt_event(&ATTEMPTS, event) else {
            return;
        };
        match event {
            GuiEvent::LoginSuccess { .. } if self.switching => {}
            GuiEvent::LoginSuccess { name, uin, avatar } => {
                self.signed_in(Account { uin, name, avatar, ..Account::default() }, window, cx);
            }
            GuiEvent::AccountSwitched { uin, epoch, name, avatar, send2me_id, seq } => {
                account_bind::finish_switch(seq);
                if epoch == account_epoch() {
                    self.signed_in(Account { uin, name, avatar, send2me_id }, window, cx);
                    if let Some(tx) = WORKER_TX.get() {
                        let _ = tx.send(WorkerCmd::RefreshThreads);
                    }
                } else {
                    self.switch_ended(window, cx);
                }
            }
            GuiEvent::AccountSwitchFailed { message, current } => {
                self.toast(message, ToastKind::Info, cx);
                if self.account(cx).is_some_and(|shown| shown == current.uin) {
                    self.switch_ended(window, cx);
                } else if current.uin.is_empty() && self.workspace.is_some() {
                    self.signed_out(window, cx);
                } else if current.uin.is_empty() {
                    self.switching = false;
                    self.on_login(cx, |login, cx| {
                        login.switch_failed(window, cx);
                        login.restart(window, cx);
                    });
                } else {
                    // A login finished while the account was being opened.
                    self.signed_in(Account { uin: current.uin, ..Account::default() }, window, cx);
                }
            }
            GuiEvent::ForgotLockSignedOut => {
                self.has_accounts = false;
                self.lock.update(cx, |lock, cx| lock.forget(window, cx));
                self.calls.update(cx, |calls, cx| calls.set_locked(false, cx));
                self.signed_out(window, cx);
                self.show_held_toasts(cx);
            }
            GuiEvent::LoggedOut => self.signed_out(window, cx),
            GuiEvent::SessionExpired { origin, reason } => {
                let ended = match &self.workspace {
                    Some(view) => !view.read(cx).is_stored_only() && view.read(cx).is_shown(&origin),
                    None => self.expired.as_ref().is_none_or(|uin| *uin == origin.uin),
                };
                if ended {
                    self.session_expired(&reason, window, cx);
                }
            }
            GuiEvent::SessionRefreshed { origin, name, uin, avatar } => {
                if let Some(view) = self.workspace.clone().filter(|view| view.read(cx).is_shown(&origin)) {
                    view.update(cx, |view, cx| {
                        if view.account().uin == uin {
                            view.renamed(name, avatar, cx);
                        }
                    });
                }
            }
            GuiEvent::HistoryLocalEnd { thread_id, account_uin } => {
                self.on_loaded(cx, |view, cx| view.history_at_local_end(&account_uin, thread_id, cx));
            }
            GuiEvent::PhoneLookupFinished { origin, phone, result } => {
                if self.workspace.as_ref().is_some_and(|view| view.read(cx).is_current(&origin)) {
                    self.phone_answered(&phone, result, cx);
                }
            }
            GuiEvent::BackgroundAccountActivity(activity) => self.other_account(&activity, window, cx),
            GuiEvent::LocalDataWiped => self.wiped(window, cx),
            GuiEvent::LocalDataWipeFailed(reason) => {
                crate::logger::log_error("gpui::wipe_local_data", &reason);
                self.on_loaded(cx, |view, _| view.set_wiping(false));
                if let Some(notes) = self.notes.as_mut().filter(|_| self.workspace.is_none()) {
                    store_stickies(std::mem::take(&mut notes.stickies), None, 0.0);
                }
                let told = "Chưa xoá được dữ liệu cục bộ vì tệp đang được dùng. Vui lòng thử lại.";
                self.toast(told, ToastKind::Error, cx);
            }
            GuiEvent::StoredListLoaded(list) => self.stored_list(list, window, cx),
            event @ (GuiEvent::StickerStoreLoaded(_)
            | GuiEvent::StickerPackItemsLoaded { .. }
            | GuiEvent::StickerSearchResults { .. }
            | GuiEvent::StickerSuggestKeywordsLoaded(_)
            | GuiEvent::ComposerStickerSuggestions { .. }) => {
                self.on_loaded(cx, |view, cx| view.stickers_came(event, cx));
            }
            event @ (GuiEvent::PersonalTask { .. }
            | GuiEvent::NotePreviewsLoaded { task: true, .. }
            | GuiEvent::NoteImageLoaded { task: true, .. }
            | GuiEvent::NoteFileResolved { task: true, .. }
            | GuiEvent::NoteAttachmentsPicked { task: true, .. }) => {
                self.on_loaded(cx, |view, cx| view.tasks_came(event, cx));
            }
            event @ (GuiEvent::SocialProfileLoaded(..)
            | GuiEvent::SocialAvatarsLoaded(..)
            | GuiEvent::SocialTimelineLoaded(..)) => self.on_loaded(cx, |view, cx| view.feed_came(event, cx)),
            GuiEvent::StickerImageReady { key, image } if is_video_key(&key) => {
                if self.calls.read(cx).is_live() {
                    pictures::replace(key, image, cx);
                }
            }
            event @ (GuiEvent::CallStateChanged(_) | GuiEvent::IncomingCall { .. } | GuiEvent::CallRejected { .. }) => {
                self.call_event(event, cx);
            }
            GuiEvent::UpdateCheckFinished { result, silent } => self.update_checked(result, silent, cx),
            GuiEvent::UpdateDownloadStatus { downloading, message } => {
                self.change_updates(cx, |updates| updates.download_status(downloading, &message));
                self.toast(message, ToastKind::Info, cx);
            }
            GuiEvent::UpdateDownloadProgress { downloaded, total } => {
                self.change_updates(cx, |updates| updates.download_progress(downloaded, total));
            }
            GuiEvent::UpdateStageProgress { version, done, total } => {
                self.change_updates(cx, |updates| updates.flow.on_progress(&version, done, total));
            }
            GuiEvent::UpdateStaged { version, result } => {
                self.change_updates(cx, |updates| updates.flow.on_staged(&version, result));
            }
            GuiEvent::UpdateInstallEnded { result } => {
                if result.is_ok() {
                    self.toast(INSTALLER_OPENED, ToastKind::Info, cx);
                }
                self.change_updates(cx, |updates| updates.flow.on_install_ended(result));
            }
            GuiEvent::UpdateAppliedAndRestarting { version, program } => {
                let in_call = self.calls.read(cx).is_live();
                let told = self.change_updates(cx, |updates| updates.installed(&version, in_call));
                self.toast(told, ToastKind::Info, cx);
                self.installed = Some(program.clone());
                if !in_call {
                    self.start_again(Some(program), window, cx);
                }
            }
            GuiEvent::OfferRestore { uin } => {
                self.offers = Some(uin);
                self.offer_restore(cx);
            }
            GuiEvent::DriveFiles { uin, event } => self.on_loaded(cx, |view, cx| view.drive_event(&uin, event, cx)),
            event @ (GuiEvent::AutoBackupDue(_)
            | GuiEvent::LocalBackupProgress { .. }
            | GuiEvent::LocalBackupFinished { .. }) => {
                self.on_loaded(cx, |view, cx| view.backup_event(event, cx));
            }
            GuiEvent::StickerImageReady { key, image } => pictures::loaded(key, image, cx),
            GuiEvent::StickerImageFailed { key, permanent } => pictures::failed(&key, permanent, cx),
            GuiEvent::BackupImageFetched { scope, key, result } if scope.is_current() => match result {
                Ok((image, _)) => pictures::loaded(key, image, cx),
                Err(BackupImageError::Stale) => {}
                Err(error) => pictures::failed(&key, matches!(error, BackupImageError::Permanent), cx),
            },
            GuiEvent::MapImageReady { key, image } => {
                let uses = |view: &Entity<Workspace>| view.read(cx).map_uses(&key);
                if is_large(&key) && !self.workspace.as_ref().is_some_and(uses) {
                    pictures::drop_picture(&key, cx);
                } else {
                    pictures::loaded(key, image, cx);
                }
            }
            GuiEvent::MapImageSkipped { key } => {
                pictures::drop_picture(&key, cx);
                cx.refresh_windows();
            }
            GuiEvent::MapImageFailed { key, error } => {
                pictures::failed(&key, true, cx);
                self.on_loaded(cx, |view, cx| view.map_failed(key, error, cx));
            }
            GuiEvent::PollDetailLoaded { origin, poll_id, result } => {
                self.on_loaded(cx, |view, cx| view.poll_loaded(&origin, poll_id, result, cx));
            }
            GuiEvent::PollVoted { origin, poll_id, result } => {
                self.on_loaded(cx, |view, cx| view.poll_voted(&origin, poll_id, result, cx));
            }
            GuiEvent::ToolDone { origin, ticket, result } => {
                self.on_loaded(cx, |view, cx| view.tool_done(&origin, ticket, result, cx));
            }
            GuiEvent::ZInstantCardLoaded { msg_id, card } => {
                self.on_loaded(cx, |view, cx| view.oa_card_loaded(&msg_id, &card, cx));
            }
            GuiEvent::DocPreviewReady { msg_id, text, thumb, pages_png } => {
                self.on_loaded(cx, |view, cx| view.document_came(msg_id, &text, pages_png, thumb, cx));
            }
            GuiEvent::DocPreviewFailed { msg_id, err } => {
                self.on_loaded(cx, |view, cx| view.document_refused(msg_id, err, cx));
            }
            GuiEvent::MessageTranslated { thread_id, msg_id, result, generation } => self.on_loaded(cx, |view, cx| {
                view.translated((&thread_id, &msg_id), generation, result, cx);
            }),
            GuiEvent::ImageCopied(Ok(())) => self.toast("Đã sao chép ảnh vào bộ nhớ tạm", ToastKind::Info, cx),
            GuiEvent::ImageCopied(Err(why)) => {
                self.toast(format!("Không sao chép được ảnh: {why}"), ToastKind::Error, cx);
            }
            event @ (GuiEvent::DownloadStarted { .. }
            | GuiEvent::DownloadProgress { .. }
            | GuiEvent::DownloadFinished { .. }
            | GuiEvent::FileDownloaded { .. }
            | GuiEvent::MediaSaved { .. }) => {
                let shown = self.workspace.clone();
                let is_ours = |origin: &AccountStamp, cx: &App| {
                    shown.as_ref().is_some_and(|view| view.read(cx).is_current(origin))
                };
                self.files.update(cx, |files, cx| files.came(event, is_ours, cx));
            }
            event @ (GuiEvent::PrintImageReady { .. }
            | GuiEvent::PrintImageFailed { .. }
            | GuiEvent::ImagePrintFinished { .. }
            | GuiEvent::PrintPageExported { .. }) => self.print_came(event, cx),
            GuiEvent::AroundMessageLoaded { request, outcome } => {
                self.on_loaded(cx, |view, cx| view.around_loaded(&request, outcome, cx));
            }
            GuiEvent::QrReady { qr_login, qr_image } => {
                self.on_login(cx, |login, cx| login.qr_ready(qr_login.qr_timeout, qr_image, window, cx));
            }
            GuiEvent::QrScanned { name } => self.on_login(cx, |login, cx| login.qr_scanned(name, cx)),
            GuiEvent::QrFailed(error) => self.on_login(cx, |login, cx| login.qr_failed(error, cx)),
            GuiEvent::LoginFailed(failure) => self.on_login(cx, |login, cx| login.failed(failure, cx)),
            GuiEvent::ProxyUpdated(Ok(url)) => {
                let told = match &url {
                    Some(url) => format!("🌐 Đã áp dụng Proxy: {}", crate::session::redact_proxy_url(url)),
                    None => "🌐 Đã tắt Proxy (kết nối trực tiếp)".to_owned(),
                };
                self.settings.update(cx, |settings, cx| {
                    settings.proxy_url = url.unwrap_or_default();
                    settings.save();
                    cx.notify();
                });
                if let Some(view) = &self.settings_window {
                    view.update(cx, |view, cx| view.show_proxy(window, cx));
                }
                self.toast(told, ToastKind::Info, cx);
            }
            GuiEvent::ProxyUpdated(Err(e)) => {
                self.toast(format!("⚠️ Lỗi cấu hình Proxy: {e}"), ToastKind::Warning, cx);
            }
            GuiEvent::LocalHistoryLoaded { request, thread, complete } => {
                let read = self
                    .workspace
                    .clone()
                    .is_none_or(|view| view.update(cx, |view, cx| view.local_history(&request, thread, complete, cx)));
                if !read {
                    let text = "Không tải được tin nhắn đã lưu. Chọn lại hội thoại để thử lại.";
                    self.toast(text, ToastKind::Warning, cx);
                }
            }
            GuiEvent::HistoryReachedStart { thread_id, account_uin } => {
                let ours = self
                    .workspace
                    .clone()
                    .is_some_and(|view| view.update(cx, |view, cx| view.history_at_start(&account_uin, thread_id, cx)));
                if ours {
                    let text = "Đã hiển thị toàn bộ lịch sử tin nhắn của cuộc trò chuyện này";
                    self.toast(text, ToastKind::Info, cx);
                }
            }
            GuiEvent::HistoryLoadFinished { thread_id, account_uin, completed } => {
                if let Some(view) = &self.workspace {
                    view.update(cx, |view, cx| view.history_finished(&account_uin, thread_id, completed, cx));
                }
            }
            GuiEvent::NotificationAuthorization { request_id, result } => {
                self.notification_access.update(cx, |access, cx| {
                    access.finish(request_id, result);
                    cx.notify();
                });
            }
            #[cfg(windows)]
            GuiEvent::SettingsSaveFailed => self.show_error("Không thể lưu cài đặt.", cx),
            event => {
                let event = match self.notes.as_mut().filter(|_| self.workspace.is_none()) {
                    Some(notes) => files_too_late(notes, event),
                    None => Some(event),
                };
                let Some(event) = event else { return };
                if let (GuiEvent::FriendStatusChecked { origin, user_id, status, is_oa: false, .. }, Some(phone)) =
                    (&event, &self.phone)
                {
                    if self.workspace.as_ref().is_some_and(|view| view.read(cx).is_current(origin)) {
                        phone.update(cx, |phone, cx| phone.set_friendship(user_id, *status, cx));
                    }
                }
                let seat = self.seat(window, cx);
                if let Some(view) = &self.workspace {
                    view.update(cx, |view, cx| view.receive(event, seat, window, cx));
                }
            }
        }
    }

    /// The window opened with the worker running: say what happened to a restored backup and look for
    /// a new release.
    pub(super) fn opened(&mut self, cx: &mut Context<Self>) {
        if let Some(notice) = crate::local_backup::take_startup_notice() {
            self.toast(notice, ToastKind::Info, cx);
        }
        self.change_updates(cx, |updates| updates.check(true));
    }

    pub fn updates(&self) -> &Entity<Updates> {
        &self.updates
    }

    fn change_updates<R>(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Updates) -> R) -> R {
        self.updates.update(cx, |updates, cx| {
            cx.notify();
            change(updates)
        })
    }

    fn update_checked(&mut self, result: Result<UpdateCheckResult, String>, silent: bool, cx: &mut Context<Self>) {
        let updates = self.updates.clone();
        let told = self.settings.update(cx, |settings, cx| {
            let told = updates.update(cx, |updates, cx| {
                cx.notify();
                updates.checked(result, silent, settings)
            });
            if told.store_settings {
                settings.save_global();
            }
            told
        });
        if let Some(info) = self.updates.read(cx).newer().filter(|_| told.announce && main_window::has_desktop(cx)) {
            crate::updater::notify_os_new_update(&info.latest_version, &info.current_version, &info.release_notes);
        }
        if let Some(text) = told.text {
            self.toast(text, ToastKind::Info, cx);
        }
    }

    /// Put the new release in place, after its download unless it is here already, once nothing typed would be lost by the start
    /// that follows. One that is in place already only starts.
    fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.call_goes_on(CALL_FIRST, cx) {
            return;
        }
        if !self.may_quit(Self::install_update, window, cx) {
            return self.ask_before_update(window, cx);
        }
        if let Some(program) = self.installed.clone() {
            return self.start_again(Some(program), window, cx);
        }
        let updates = self.updates.clone();
        self.settings.update(cx, |settings, cx| {
            let changed = updates.update(cx, |updates, cx| {
                cx.notify();
                updates.install(settings)
            });
            if changed {
                settings.save_global();
            }
        });
    }

    /// End the app and start it again, once nothing typed would be lost. `program`: what an update
    /// put in place.
    fn start_again(&mut self, program: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.call_goes_on(CALL_FIRST, cx) {
            return;
        }
        let again = program.clone();
        if self.may_quit(move |shell, window, cx| shell.start_again(again, window, cx), window, cx) {
            main_window::start_again(program, cx);
        } else {
            self.ask_before_update(window, cx);
        }
    }

    /// Something unsaved waits for the user, whose question the window about a release would cover.
    fn ask_before_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_updates(cx, |updates| updates.open = false);
        self.show_task_question(window, cx);
    }

    /// Ask the account on screen about a backup, if it is the one that just signed in.
    fn offer_restore(&mut self, cx: &mut Context<Self>) {
        if self.offers.is_some() && self.offers.as_deref() == self.account(cx) {
            self.offers = None;
            self.on_loaded(cx, |view, cx| view.offer_restore(cx));
        }
    }

    /// Open or close what asks for a backup to restore. The lock hides it, and what was typed is
    /// gone then.
    fn follow_welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = |view: &&Entity<Workspace>| view.read(cx).backup().welcome.is_some();
        let asking = self.workspace.as_ref().filter(asks).filter(|_| !self.is_locked(cx)).cloned();
        match asking {
            Some(workspace) if self.welcome.is_none() => {
                self.welcome = Some(cx.new(|cx| RestoreWelcome::new(workspace, window, cx)));
            }
            None if self.welcome.take().is_some() && !self.is_locked(cx) => self.focus.focus(window, cx),
            _ => {}
        }
    }

    pub fn welcome(&self) -> Option<&Entity<RestoreWelcome>> {
        self.welcome.as_ref()
    }

    /// Whether a window about a release may open by itself now: nobody types.
    fn may_interrupt(window: &mut Window, cx: &mut Context<Self>) -> bool {
        !window.has_focused_input(cx)
    }

    /// The window about a new release or the notes of the running one, while it is open.
    fn release_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_locked(cx) || self.switching {
            return None;
        }
        let may_interrupt = Self::may_interrupt(window, cx);
        let settings = self.settings.read(cx);
        let (release, is_new) = match Updates::current_notes(settings) {
            Some((release, new)) => (Some(release.clone()), new),
            None => (None, false),
        };
        let updates = self.updates.read(cx);
        let page_failed = || {
            let shell = cx.weak_entity();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| shell.toast(PAGE_NOT_OPENED, ToastKind::Info, cx));
            })
        };
        if updates.notes_open || (is_new && may_interrupt && !updates.downloading) {
            let window_of = {
                let close: ClickHandler = Rc::new(cx.listener(|shell, _, _, cx| {
                    shell.change_updates(cx, |updates| updates.notes_open = false);
                }));
                notes_window(release.as_ref(), close, page_failed(), window, cx)
            };
            if !updates.notes_open || is_new {
                self.updates.update(cx, |updates, _| updates.notes_open = true);
                self.focus.focus(window, cx);
            }
            if is_new {
                self.settings.update(cx, |settings, _| {
                    settings.viewed_release_versions.insert(VERSION.to_owned());
                    settings.save_global();
                });
            }
            return Some(window_of);
        }
        if !updates.open || (updates.waits && !may_interrupt) {
            return None;
        }
        let clicks = UpdateClicks {
            install: Rc::new(cx.listener(|shell, _, window, cx| shell.install_update(window, cx))),
            later: Rc::new(cx.listener(|shell, _, _, cx| shell.close_update(cx))),
            skip: Rc::new(cx.listener(|shell, _, _, cx| {
                let updates = shell.updates.clone();
                shell.settings.update(cx, |settings, cx| {
                    updates.update(cx, |updates, _| updates.skip(settings));
                    settings.save_global();
                });
                shell.close_update(cx);
            })),
            page_failed: page_failed(),
        };
        let shown = update_window(&self.updates, clicks, window, cx);
        self.updates.update(cx, |updates, _| updates.waits = false);
        shown
    }

    /// The button about a new release in the title bar.
    fn update_button(&self, cx: &Context<Self>) -> Option<(String, String, bool, ClickHandler)> {
        let updates = self.updates.read(cx);
        let (text, busy) = updates.pill()?;
        let show = cx.listener(|shell, _, window, cx| shell.show_update(window, cx));
        Some((text, updates.pill_hint(), busy, Rc::new(show)))
    }

    /// Show what can be done about the new release: its card once it is ready, else its window. One
    /// that is in place only starts.
    fn show_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.updates.read(cx).flow.stage() {
            Stage::Ready(_) => self.change_updates(cx, |updates| updates.flow.open_card()),
            Stage::Installing(_) => {}
            Stage::Installed { .. } => self.install_update(window, cx),
            Stage::Idle | Stage::Downloading { .. } => self.change_updates(cx, |updates| updates.show(false)),
        }
    }

    /// The card about a release that is ready, at the bottom right.
    fn update_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hidden = self.is_locked(cx) || self.switching;
        let Some(card) = self.updates.read(cx).card().filter(|_| !hidden) else {
            self.card_takes.set(0.0);
            return None;
        };
        let clicks = CardClicks {
            install: Rc::new(cx.listener(|shell, _, window, cx| shell.install_update(window, cx))),
            later: Rc::new(cx.listener(|shell, _, _, cx| {
                shell.change_updates(cx, |updates| updates.flow.close_card());
            })),
            notes: Rc::new(cx.listener(|shell, _, _, cx| shell.change_updates(cx, |updates| updates.show(false)))),
        };
        let floor = self.workspace.as_ref().filter(|_| self.login.is_none()).map(|view| view.read(cx).floor().clone());
        Some(placed_card(card, clicks, floor, self.card_takes.clone(), window, cx).into_any_element())
    }

    fn close_update(&self, cx: &mut Context<Self>) {
        self.change_updates(cx, |updates| updates.open &= updates.downloading);
    }

    /// Esc closes the window about a release. Whether one was open.
    fn escape_release(&self, cx: &mut Context<Self>) -> bool {
        let updates = self.updates.read(cx);
        if updates.notes_open {
            self.change_updates(cx, |updates| updates.notes_open = false);
        } else if updates.open && !updates.waits {
            self.close_update(cx);
        } else {
            return false;
        }
        true
    }

    /// Hand something the worker loaded to the main screen.
    fn on_loaded(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, change);
        }
    }

    fn on_login(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut LoginView, &mut Context<LoginView>)) {
        if let Some(login) = &self.login {
            login.update(cx, change);
        }
    }

    /// Lock after sleep, or when nobody used the app for the time set.
    /// News of a release that waited for someone to stop typing is looked at again.
    fn follow_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_call = self.calls.read(cx).is_live();
        if self.lock.update(cx, |lock, cx| lock.tick(in_call, cx)) {
            self.close_lock(window, cx);
        }
        self.save_memory(window, cx);
        if self.updates.read(cx).waits {
            cx.notify();
        }
    }

    /// Give memory back while nobody uses the window, now and then.
    fn save_memory(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hidden = main_window::is_out_of_sight(window, cx);
        if !hidden && window.is_window_active() {
            self.idle_turns = 0;
            return;
        }
        if self.idle_turns.is_multiple_of(IDLE_TURNS) {
            self.on_loaded(cx, |view, _| view.save_memory());
            if hidden {
                give_back_memory(cx);
            } else {
                pictures::shrink_to(UNUSED_PICTURES, cx);
            }
        }
        self.idle_turns = self.idle_turns.wrapping_add(1);
    }

    /// Lock when closing the window only hides it. On Windows the photo to print hides too.
    pub(super) fn lock_before_hiding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Closing {
        let in_call = self.calls.read(cx).active().is_some();
        let close_to_tray = self.settings.read(cx).close_to_tray;
        if !main_window::is_quitting(cx) && main_window::hides_to_tray(close_to_tray, cx) {
            self.close_lock(window, cx);
            if !in_call {
                self.corner.update(cx, |corner, cx| corner.put_away(cx));
                if let Some(print) = self.print.as_ref().filter(|_| cfg!(windows)) {
                    print.update(cx, |print, cx| print.show_window(false, cx));
                }
            }
        }
        Closing {
            to_tray: close_to_tray,
            #[cfg(windows)]
            in_call,
        }
    }

    /// The close button of the window.
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closes_now(window, cx) {
            let how = self.lock_before_hiding(window, cx);
            main_window::close(how, window, cx);
        }
    }

    /// Whether the window can close or hide now. Closing it for good waits for the notes.
    pub(super) fn closes_now(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        main_window::hides_to_tray(self.settings.read(cx).close_to_tray, cx)
            || self.may_quit(Self::close_window, window, cx)
            || {
                self.show_task_question(window, cx);
                false
            }
    }

    /// What is open above the page would hide its question.
    fn show_task_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).asks_about_tasks()) {
            self.close_overlays(window, cx);
        }
    }

    fn on_lock(&mut self, _: &Lock, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lock(window, cx);
    }

    fn close_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lock = self.lock.read(cx).model();
        if lock.locked || !lock.config.enabled {
            return;
        }
        self.has_accounts = has_any_saved_credentials();
        if !self.lock.read(cx).model().may_close(self.has_accounts) {
            return;
        }
        self.on_loaded(cx, |view, cx| view.put_capture_aside(cx));
        self.close_overlays(window, cx);
        self.close_print(cx);
        self.change_updates(cx, |updates| updates.open = false);
        self.toasts.update(cx, |toasts, cx| toasts.clear(cx));
        self.corner.update(cx, |corner, cx| corner.put_away(cx));
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |workspace, cx| workspace.lock(cx));
        }
        self.lock.update(cx, |lock, cx| lock.close(window, cx));
        self.calls.update(cx, |calls, cx| calls.set_locked(true, cx));
        give_back_memory(cx);
        cx.notify();
    }

    /// The window is shown again or the app was unlocked.
    pub(super) fn came_back(&mut self, cx: &mut Context<Self>) {
        self.corner.update(cx, |corner, cx| corner.bring_back(cx));
        if let Some(print) = self.print.as_ref().filter(|_| cfg!(windows)) {
            print.update(cx, |print, cx| print.show_window(true, cx));
        }
    }

    /// The passcode field had the focus.
    fn unlocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.show_held_toasts(cx);
        self.came_back(cx);
        self.calls.update(cx, |calls, cx| calls.set_locked(false, cx));
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |workspace, cx| workspace.set_notes_locked(false, cx));
        }
        cx.notify();
    }

    fn lock_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.read(cx).model().config.enabled {
            self.close_lock(window, cx);
        } else if self.workspace.is_some() {
            self.set_up_lock(window, cx);
        } else {
            self.toast(LOCK_NEEDS_LOGIN, ToastKind::Info, cx);
        }
    }

    /// The setting that keeps the app in the tray when its window closes.
    #[cfg(windows)]
    pub(super) fn show_error(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.toast(text, ToastKind::Error, cx);
    }

    fn toggle_shortcut_sheet(&mut self, _: &ToggleShortcutSheet, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace.is_none() || self.is_locked(cx) {
            return;
        }
        if self.overlays.contains(Overlay::ShortcutSheet) {
            self.overlays.close(Overlay::ShortcutSheet);
        } else {
            self.overlays.open(Overlay::ShortcutSheet);
        }
        self.close_overlay(Overlay::QuickSwitch, window, cx);
        cx.notify();
    }

    /// A dialog waits for a PIN, a passcode or an answer.
    fn is_asking(&self, cx: &App) -> bool {
        let questions = [
            Overlay::LogoutConfirm,
            Overlay::WipeConfirm,
            Overlay::DeleteThreadConfirm,
            Overlay::ClearHistoryConfirm,
            Overlay::LeaveGroupConfirm,
            Overlay::GroupConfirm,
            Overlay::GroupInvite,
            Overlay::ChatTool,
            Overlay::OwnProfile,
            Overlay::OwnCode,
        ];
        self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).asks_about_tasks())
            || self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).asks_about_files())
            || self.welcome.is_some()
            || self.hidden_pin.is_some()
            || self.lock_setup.is_some()
            || self.folder.is_some()
            || self.label_window.is_some()
            || self.overlays.contains(Overlay::Forward)
            || self.overlays.contains(Overlay::Schedule)
            || questions.into_iter().any(|question| self.overlays.contains(question))
    }

    fn toggle_account_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.account_menu.is_some() {
            return self.close_overlay(Overlay::ProfileMenu, window, cx);
        }
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        let menu = cx.new(|cx| AccountMenu::new(workspace, self.others.clone(), window, cx));
        cx.subscribe_in(&menu, window, |shell, _, event, window, cx| {
            shell.close_overlay(Overlay::ProfileMenu, window, cx);
            shell.on_account_menu(event, window, cx);
        })
        .detach();
        self.account_menu = Some(menu);
        self.overlays.open(Overlay::ProfileMenu);
        cx.notify();
    }

    fn toggle_sync_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sync_menu.is_some() {
            return self.close_overlay(Overlay::SyncPopover, window, cx);
        }
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        workspace.update(cx, |view, cx| view.show_sync_open(true, cx));
        let menu = cx.new(|cx| SyncMenu::new(workspace, window, cx));
        cx.subscribe_in(&menu, window, |shell, _, event, window, cx| {
            shell.close_overlay(Overlay::SyncPopover, window, cx);
            if *event == SyncMenuEvent::Settings {
                shell.open_settings_at(SettingsTab::Sync, window, cx);
            }
        })
        .detach();
        self.sync_menu = Some(menu);
        self.overlays.open(Overlay::SyncPopover);
        cx.notify();
    }

    fn on_account_menu(&mut self, event: &AccountMenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            AccountMenuEvent::Closed => {}
            AccountMenuEvent::Open(uin) => self.open_account(uin.clone(), window, cx),
            AccountMenuEvent::Add => self.add_account(window, cx),
            AccountMenuEvent::Profile => self.on_workspace(cx, |view, cx| view.ask_with_tool(ToolAsk::Profile, cx)),
            AccountMenuEvent::OwnCode => self.on_workspace(cx, |view, cx| view.ask_with_tool(ToolAsk::OwnCode, cx)),
            AccountMenuEvent::Manage => self.open_settings_at(SettingsTab::Account, window, cx),
            AccountMenuEvent::Update => {
                self.open_settings_at(SettingsTab::Update, window, cx);
                self.change_updates(cx, |updates| updates.check(false));
            }
            AccountMenuEvent::Feed => self.on_workspace(cx, |view, cx| view.open_page(Page::Feed, cx)),
            AccountMenuEvent::Refresh => {
                if WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::RefreshThreadsManual).is_ok()) {
                    self.toast("Đang làm mới danh sách hội thoại…", ToastKind::Info, cx);
                }
            }
            AccountMenuEvent::Theme => self.toggle_theme(cx),
            AccountMenuEvent::Wipe => {
                self.overlays.open(Overlay::WipeConfirm);
                cx.notify();
            }
            AccountMenuEvent::LogOut => self.ask_to_log_out(window, cx),
            AccountMenuEvent::Quit => self.on_quit(&Quit, window, cx),
        }
    }

    /// Whether the open task can be left, or the user is asked about it.
    fn may_leave_task(&self, exiting: bool, cx: &mut Context<Self>) -> bool {
        let workspace = self.workspace.clone();
        workspace.is_none_or(|view| view.update(cx, |view, cx| view.may_leave_task(exiting, cx)))
    }

    /// Whether no unsaved task keeps the app open. Otherwise the user is told or asked.
    fn tasks_let_quit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.may_leave_task(true, cx) {
            return false;
        }
        let pending = self.task_drafts.has_pending();
        if pending {
            let told = "Còn bản nháp công việc. Đăng nhập đúng tài khoản để lưu hoặc bỏ thay đổi trước khi thoát.";
            self.toast(told, ToastKind::Info, cx);
        }
        !pending
    }

    pub fn other_accounts(&self) -> &Entity<OtherAccounts> {
        &self.others
    }

    /// Tell about new messages of an account that is not on screen.
    fn other_account(&mut self, activity: &BackgroundActivity, window: &Window, cx: &mut Context<Self>) {
        let on_screen = self.account(cx).or(self.expired.as_deref()).unwrap_or_default().to_owned();
        let masked = self.seat(window, cx).masked;
        let settings = self.settings.clone();
        let news = self.others.update(cx, |others, cx| {
            cx.notify();
            Some((others.receive(activity, &on_screen, masked, settings.read(cx))?, others.total()))
        });
        let Some((banners, total)) = news else { return };
        let own = self.workspace.as_ref().map_or(0, |view| view.read(cx).unread());
        let came = activity.incoming;
        let tell = |popup: &mut _, settings: &_| {
            announce_other_account(popup, &banners, settings, came, own + total, masked);
        };
        self.corner.update(cx, |corner, cx| corner.tell(tell, cx));
        if let Some(alert) = Alert::of_other_account(self.settings.read(cx), banners, own + total, masked) {
            main_window::alert(&alert, window.is_window_active(), cx);
        }
    }

    pub fn corner_popup(&self) -> &Entity<CornerPopup> {
        &self.corner
    }

    /// Something was clicked in the window for new messages.
    fn on_corner(&mut self, action: CardAction, window: &mut Window, cx: &mut Context<Self>) {
        if action == CardAction::Send && self.switching {
            return self.toast("Đang chuyển tài khoản…", ToastKind::Info, cx);
        }
        match self.corner.update(cx, |corner, cx| corner.act(action, cx)) {
            Some(Asked::Reply(reply)) => {
                self.on_loaded(cx, |view, cx| view.quick_reply(reply, window, cx));
                self.toast(format!("{} {REPLY_SENT}", lucide::CHECK), ToastKind::Info, cx);
            }
            Some(Asked::Open(id)) => {
                if let Some(id) = id {
                    self.on_loaded(cx, |view, cx| {
                        view.open_by_id(&id, cx);
                    });
                }
                main_window::come_forward(cx);
            }
            None => {}
        }
    }

    pub fn sync_menu(&self) -> Option<&Entity<SyncMenu>> {
        self.sync_menu.as_ref()
    }

    pub fn account_menu(&self) -> Option<&Entity<AccountMenu>> {
        self.account_menu.as_ref()
    }

    /// Have the worker delete the messages stored on this device.
    fn wipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(Overlay::WipeConfirm, window, cx);
        let Some(workspace) = self.workspace.clone() else { return };
        if self.importing {
            let told = "Đang nhập lịch sử; hãy chờ nhập xong rồi xoá dữ liệu cục bộ.";
            return self.toast(told, ToastKind::Info, cx);
        }
        if workspace.read(cx).is_wiping() {
            return self.toast(BEING_WIPED, ToastKind::Info, cx);
        }
        // The worker deletes the data of whoever is signed in when it gets there.
        if self.switching {
            return self.toast("Đang chuyển tài khoản…", ToastKind::Info, cx);
        }
        if workspace.read(cx).is_stored_only() {
            return self.toast(WIPE_NEEDS_LOGIN, ToastKind::Info, cx);
        }
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::WipeLocalData).is_ok());
        workspace.update(cx, |view, _| view.set_wiping(sent));
    }

    /// The messages stored on this device are gone: show the account without them.
    fn wiped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.workspace.take() else {
            // The login ended meanwhile, and the list kept for reading is what was deleted.
            self.early_list = None;
            let uin = self.expired.clone();
            let typed_for = |notes: &Notes| notes.stickies.unsaved_account().map(str::to_owned);
            if let Some(uin) = uin.or_else(|| self.notes.as_ref().and_then(typed_for)) {
                if let Some(notes) = &mut self.notes {
                    store_typed(notes.were_wiped(&uin), &uin);
                }
            }
            return cx.notify();
        };
        old.update(cx, |view, _| view.set_wiping(true));
        self.close_overlays(window, cx);
        self.stickers = Some(old.update(cx, |view, _| view.take_stickers()));
        self.task_drafts = old.update(cx, |view, cx| view.take_task_recovery(cx));
        let mut notes = old.update(cx, |view, cx| view.take_notes(cx));
        let typed = notes.were_wiped(&old.read(cx).account().uin);
        self.notes = Some(notes);
        let (list, split) = old.update(cx, |view, _| view.emptied());
        self.show_workspace(list.account.clone(), window, cx);
        self.load_list(Box::new(list), window, cx);
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |workspace, cx| {
                workspace.keep_split(split);
                workspace.store_typed_anew(typed, cx);
                if self.switching {
                    workspace.begin_switch(cx);
                }
            });
        }
        if !self.is_locked(cx) {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Show the dialog that finds an account by its phone number: the one in the search box, looked
    /// up at once if `ask`.
    fn look_up_phone(&mut self, ask: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        let search = workspace.read(cx).search_text(cx);
        let dialog = self.phone.get_or_insert_with(|| {
            let dialog = cx.new(|cx| PhoneDialog::new(workspace, window, cx));
            let close = |shell: &mut Self,
                         _: &Entity<PhoneDialog>,
                         _: &PhoneDialogClosed,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
                shell.close_overlay(Overlay::PhoneLookup, window, cx);
            };
            cx.subscribe_in(&dialog, window, close).detach();
            dialog
        });
        dialog.update(cx, |dialog, cx| dialog.open(&search, ask, window, cx));
        self.overlays.open(Overlay::PhoneLookup);
        self.show_looking_up(true, cx);
        cx.notify();
    }

    /// Ask for the name of a folder of "Kho", or whether one is deleted.
    fn ask_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        let dialog = cx.new(|cx| FolderDialog::new(workspace, window, cx));
        let close = |shell: &mut Self,
                     _: &Entity<FolderDialog>,
                     _: &FolderDialogClosed,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            shell.close_overlay(Overlay::CloudFolder, window, cx);
        };
        cx.subscribe_in(&dialog, window, close).detach();
        self.folder = Some(dialog);
        self.overlays.open(Overlay::CloudFolder);
        cx.notify();
    }

    fn manage_labels(&mut self, create: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        workspace.update(cx, |view, cx| view.start_managing_labels(create, cx));
        let view = cx.new(|cx| LabelWindow::new(workspace, window, cx));
        cx.subscribe_in(&view, window, |shell, _, _: &LabelWindowClosed, window, cx| {
            shell.close_overlay(Overlay::LabelManager, window, cx);
        })
        .detach();
        self.label_window = Some(view);
        self.overlays.open(Overlay::LabelManager);
        cx.notify();
    }

    fn manage_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        if self.folder_window.is_some() {
            return;
        }
        let view = cx.new(|cx| FolderManager::new(workspace, window, cx));
        cx.subscribe_in(&view, window, |shell, _, _: &FolderManagerClosed, window, cx| {
            shell.close_overlay(Overlay::FolderManager, window, cx);
        })
        .detach();
        self.folder_window = Some(view);
        self.overlays.open(Overlay::FolderManager);
        cx.notify();
    }

    /// Open what the user wants to know about a message, or do with it.
    fn ask_message(&mut self, ask: MessageAsk, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        let open = self.about_message.as_ref().map(|(open, _)| *open);
        match (&ask, open) {
            // The window follows what is written in the box.
            (MessageAsk::Schedule, Some(Overlay::Schedule)) => return,
            // Closing the one before would end what is asked now.
            (MessageAsk::Reminders, _) | (MessageAsk::Remind { .. }, Some(Overlay::ReminderPicker)) | (_, None) => {}
            (_, Some(open)) => self.close_overlay(open, window, cx),
        }
        let (overlay, view) = match ask {
            MessageAsk::Share(message) => {
                let dialog = cx.new(|cx| ShareDialog::new(*message, workspace, window, cx));
                let close = |shell: &mut Self,
                             _: &Entity<ShareDialog>,
                             _: &ShareClosed,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                    shell.close_overlay(Overlay::Forward, window, cx);
                };
                cx.subscribe_in(&dialog, window, close).detach();
                (Overlay::Forward, AnyView::from(dialog))
            }
            MessageAsk::Reactors { thread_id, msg_id } => {
                let list = cx.new(|cx| ReactorWindow::new((thread_id, msg_id), workspace, window, cx));
                let close = |shell: &mut Self,
                             _: &Entity<ReactorWindow>,
                             _: &WindowClosed,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                    shell.close_overlay(Overlay::Reactions, window, cx);
                };
                cx.subscribe_in(&list, window, close).detach();
                (Overlay::Reactions, AnyView::from(list))
            }
            MessageAsk::History { msg_id, text } => {
                let list = cx.new(|cx| HistoryWindow::new(msg_id, text, &workspace, window, cx));
                let close = |shell: &mut Self,
                             _: &Entity<HistoryWindow>,
                             _: &WindowClosed,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                    shell.close_overlay(Overlay::EditHistory, window, cx);
                };
                cx.subscribe_in(&list, window, close).detach();
                (Overlay::EditHistory, AnyView::from(list))
            }
            MessageAsk::Schedule => {
                let view = cx.new(|cx| ScheduleWindow::new(workspace, window, cx));
                let close = |shell: &mut Self,
                             _: &Entity<ScheduleWindow>,
                             _: &WindowClosed,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                    shell.close_overlay(Overlay::Schedule, window, cx);
                };
                cx.subscribe_in(&view, window, close).detach();
                (Overlay::Schedule, AnyView::from(view))
            }
            MessageAsk::Remind { preview } => {
                let view = cx.new(|cx| ReminderWindow::new(preview, workspace, window, cx));
                let close = |shell: &mut Self,
                             _: &Entity<ReminderWindow>,
                             _: &WindowClosed,
                             window: &mut Window,
                             cx: &mut Context<Self>| {
                    shell.close_overlay(Overlay::ReminderPicker, window, cx);
                };
                cx.subscribe_in(&view, window, close).detach();
                (Overlay::ReminderPicker, AnyView::from(view))
            }
            MessageAsk::Reminders => return self.show_reminders(workspace, window, cx),
            MessageAsk::Saved => {
                let view = cx.new(|cx| SavedWindow::new(workspace, window, cx));
                return self.show_window(Overlay::SavedMessages, view, window, cx);
            }
            MessageAsk::Person(sheet) => {
                let view = cx.new(|cx| ProfileWindow::new(*sheet, workspace, window, cx));
                return self.show_window(Overlay::MentionProfile, view, window, cx);
            }
        };
        self.about_message = Some((overlay, view));
        self.overlays.open(overlay);
        cx.notify();
    }

    /// The list of reminders, which may be over the window that asks for one.
    fn show_reminders(&mut self, workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) {
        let list = cx.new(|cx| RemindersWindow::new(workspace, window, cx));
        cx.subscribe_in(&list, window, |shell, _, _: &WindowClosed, window, cx| {
            shell.close_overlay(Overlay::ReminderList, window, cx);
        })
        .detach();
        self.reminders = Some(list);
        self.overlays.open(Overlay::ReminderList);
        cx.notify();
    }

    /// The list of reminders while it is open.
    pub fn reminders(&self) -> Option<&Entity<RemindersWindow>> {
        self.reminders.as_ref()
    }

    /// Open what is asked about a conversation. Takes the place of a window about a message.
    fn ask_thread(&mut self, ask: ThreadAsk, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        let again = |open: Overlay| open == Overlay::GroupInvite && matches!(ask, ThreadAsk::Invite);
        if let Some((open, _)) = self.about_message.as_ref().filter(|(open, _)| !again(*open)) {
            self.close_overlay(*open, window, cx);
        }
        let mut asks = |overlay, ask, cx: &mut Context<Self>| {
            let question = cx.new(|cx| RemovalWindow::new(ask, workspace.clone(), window, cx));
            self.show_window(overlay, question, window, cx);
        };
        match ask {
            ThreadAsk::Delete(ask) => asks(Overlay::DeleteThreadConfirm, RemovalAsk::Delete(ask), cx),
            ThreadAsk::Clear(ask) => asks(Overlay::ClearHistoryConfirm, RemovalAsk::Clear(ask), cx),
            ThreadAsk::Leave(ask) => asks(Overlay::LeaveGroupConfirm, RemovalAsk::Leave(ask), cx),
            ThreadAsk::Group(question) => {
                let asks = cx.new(|cx| GroupQuestionWindow::new(question, workspace, window, cx));
                self.show_window(Overlay::GroupConfirm, asks, window, cx);
            }
            ThreadAsk::Tool(ask) => self.ask_tool(ask, workspace, window, cx),
            ThreadAsk::Invite => {
                let dialog = cx.new(|cx| InviteDialog::new(workspace, window, cx));
                self.show_window(Overlay::GroupInvite, dialog, window, cx);
            }
        }
    }

    /// Open a window that sends something to the open conversation, or one about the account.
    fn ask_tool(
        &mut self,
        ask: ToolAsk,
        workspace: Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chat = Overlay::ChatTool;
        let place = workspace.read(cx).open_place();
        match (ask, place) {
            (ToolAsk::Question(question), _) => {
                let asks = cx.new(|cx| ToolQuestionWindow::new(*question, workspace, window, cx));
                self.show_window(chat, asks, window, cx);
            }
            (ToolAsk::Code(card), _) => {
                let code = cx.new(|cx| CodeWindow::new(card, window, cx));
                self.show_window(chat, code, window, cx);
            }
            (ToolAsk::Profile, _) => {
                let own = cx.new(|cx| OwnProfileWindow::new(workspace, window, cx));
                self.show_window(Overlay::OwnProfile, own, window, cx);
            }
            (ToolAsk::OwnCode, _) => {
                let code = cx.new(|cx| OwnCodeWindow::new(workspace, window, cx));
                self.show_window(Overlay::OwnCode, code, window, cx);
            }
            (ToolAsk::Poll, Some(place)) => {
                let poll = cx.new(|cx| PollDialog::new(place, workspace, window, cx));
                self.show_window(chat, poll, window, cx);
            }
            (ToolAsk::Cards, Some(place)) => {
                let cards = cx.new(|cx| ContactDialog::new(place, workspace, window, cx));
                self.show_window(chat, cards, window, cx);
            }
            (ToolAsk::Reminder(form), Some(place)) => {
                let reminder = cx.new(|cx| SharedReminderDialog::new(form, place, workspace, window, cx));
                self.show_window(chat, reminder, window, cx);
            }
            (ToolAsk::Account, Some(place)) => {
                let account = cx.new(|cx| BankDialog::new(place, workspace, window, cx));
                self.show_window(chat, account, window, cx);
            }
            (ToolAsk::Poll | ToolAsk::Cards | ToolAsk::Reminder(_) | ToolAsk::Account, None) => {}
        }
    }

    fn show_window<T: gpui::Render + EventEmitter<WindowClosed>>(
        &mut self,
        overlay: Overlay,
        view: Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(&view, window, move |shell, _, _: &WindowClosed, window, cx| {
            shell.close_overlay(overlay, window, cx);
        })
        .detach();
        self.about_message = Some((overlay, AnyView::from(view)));
        self.overlays.open(overlay);
        cx.notify();
    }

    /// The window about a message or a conversation that is open.
    pub fn about_message<T: 'static>(&self) -> Option<Entity<T>> {
        self.about_message.as_ref()?.1.clone().downcast().ok()
    }

    pub fn folder_dialog(&self) -> Option<&Entity<FolderDialog>> {
        self.folder.as_ref()
    }

    fn show_looking_up(&self, open: bool, cx: &mut Context<Self>) {
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |view, cx| view.set_looking_up(open, cx));
        }
    }

    fn phone_answered(&mut self, phone: &str, result: Result<PhoneLookupResult, String>, cx: &mut Context<Self>) {
        self.on_loaded(cx, |view, cx| view.card_answered(phone, &result, cx));
        // The answer may be for a contact card alone.
        let dialog = self.phone.clone().filter(|dialog| dialog.read(cx).model().awaits(phone));
        let Some(dialog) = dialog else { return };
        if let Some(told) = dialog.update(cx, |dialog, cx| dialog.answered(phone, result, cx)) {
            self.toast(told, ToastKind::Info, cx);
        }
        if let Some(found) = dialog.read(cx).model().found.clone() {
            self.on_loaded(cx, |view, cx| view.phone_found(&found, cx));
        }
        if !self.is_locked(cx) && !self.is_asking(cx) {
            self.overlays.open(Overlay::PhoneLookup);
            self.show_looking_up(true, cx);
        }
        cx.notify();
    }

    pub fn phone_dialog(&self) -> Option<&Entity<PhoneDialog>> {
        self.phone.as_ref().filter(|_| self.overlays.contains(Overlay::PhoneLookup))
    }

    fn toggle_quick_switch(&mut self, _: &ToggleQuickSwitch, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        if self.quick_switch.is_some() {
            return self.close_overlay(Overlay::QuickSwitch, window, cx);
        }
        if self.is_asking(cx) {
            return;
        }
        self.overlays.close(Overlay::ShortcutSheet);
        let switch = cx.new(|cx| QuickSwitch::new(workspace, window, cx));
        cx.subscribe_in(&switch, window, |shell, _, Picked(id), window, cx| {
            shell.close_overlay(Overlay::QuickSwitch, window, cx);
            shell.on_workspace(cx, |workspace, cx| {
                workspace.open_by_id(id, cx);
            });
        })
        .detach();
        self.quick_switch = Some(switch);
        self.overlays.open(Overlay::QuickSwitch);
        cx.notify();
    }

    /// Open or close the box that adds a task from anywhere.
    fn toggle_task_capture(&mut self, _: &ToggleTaskCapture, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        if self.task_capture.is_some() {
            return self.close_overlay(Overlay::TaskCapture, window, cx);
        }
        if self.is_asking(cx) || !workspace.update(cx, |view, cx| view.start_capture(cx)) {
            return;
        }
        let capture = cx.new(|cx| TaskCapture::new(workspace, window, cx));
        cx.subscribe_in(&capture, window, |shell, _, _: &CaptureClosed, window, cx| {
            shell.close_overlay(Overlay::TaskCapture, window, cx);
        })
        .detach();
        self.task_capture = Some(capture);
        self.overlays.open(Overlay::TaskCapture);
        cx.notify();
    }

    /// The box of Ctrl+J while it is open.
    pub fn task_capture(&self) -> Option<&Entity<TaskCapture>> {
        self.task_capture.as_ref()
    }

    fn ask_pin(&mut self, id: String, reason: PinFor, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        let ask = cx.new(|cx| HiddenPin::new(id, reason, settings, window, cx));
        cx.subscribe_in(&ask, window, move |shell, _, event, window, cx| {
            shell.close_overlay(Overlay::HiddenPin, window, cx);
            match event {
                HiddenPinEvent::Unlocked(id) if reason == PinFor::Showing => {
                    shell.on_workspace(cx, |workspace, cx| workspace.hide(id, false, cx));
                }
                HiddenPinEvent::Unlocked(id) => {
                    shell.on_workspace(cx, |workspace, cx| workspace.unlock_thread(id.clone(), cx));
                }
                HiddenPinEvent::Managed(task) => shell.pin_changed(*task, window, cx),
                HiddenPinEvent::Closed => {}
            }
        })
        .detach();
        self.hidden_pin = Some(ask);
        self.overlays.open(Overlay::HiddenPin);
        cx.notify();
    }

    /// Close what may show messages of a hidden conversation.
    fn close_messages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((open, _)) = &self.about_message {
            self.close_overlay(*open, window, cx);
        }
        self.close_overlay(Overlay::ImageViewer, window, cx);
        self.close_overlay(Overlay::DocViewer, window, cx);
        self.close_print(cx);
    }

    fn pin_changed(&mut self, task: PinTask, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, _| settings.save());
        self.on_workspace(cx, |workspace, cx| workspace.pin_changed(task, cx));
        self.close_messages(window, cx);
        if let Some(view) = &self.settings_window {
            view.update(cx, |view, cx| view.pin_changed(cx));
        }
        self.toast(task.told(), ToastKind::Info, cx);
    }

    /// Ask for a passcode that protects the app from now on.
    fn set_up_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lock = self.lock.clone();
        let form = cx.new(|cx| PasscodeForm::new(LockTask::Enable, lock, window, cx));
        cx.subscribe_in(&form, window, |shell, _, event, window, cx| {
            shell.close_overlay(Overlay::LockSetup, window, cx);
            if let PasscodeFormEvent::Done(told) = event {
                shell.toast(*told, ToastKind::Info, cx);
            }
        })
        .detach();
        self.lock_setup = Some(form);
        self.overlays.open(Overlay::LockSetup);
        cx.notify();
    }

    pub fn lock_setup(&self) -> Option<&Entity<PasscodeForm>> {
        self.lock_setup.as_ref()
    }

    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_window.is_some() {
            return self.close_overlay(Overlay::Settings, window, cx);
        }
        if self.updates.read(cx).newer().is_some() {
            return self.open_settings_at(SettingsTab::Update, window, cx);
        }
        self.open_settings(window, cx);
    }

    fn show_privacy(&mut self, _: &ShowPrivacy, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_asking(cx) {
            return;
        }
        self.overlays.close(Overlay::ShortcutSheet);
        self.close_overlay(Overlay::QuickSwitch, window, cx);
        self.open_settings_at(SettingsTab::Privacy, window, cx);
    }

    fn open_settings_at(&mut self, tab: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.open_settings(window, cx) {
            view.update(cx, |view, cx| view.show(tab, cx));
        }
    }

    /// The settings window, opened unless it is; `None` while nobody is signed in or the app is locked.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<SettingsWindow>> {
        if self.is_locked(cx) {
            return None;
        }
        if self.settings_window.is_some() {
            return self.settings_window.clone();
        }
        self.close_overlay(Overlay::SyncPopover, window, cx);
        let uin = self.account(cx)?.to_owned();
        let workspace = self.workspace.clone()?;
        let unlocked = workspace.update(cx, |view, cx| {
            view.show_settings_open(true, cx);
            view.has_unlocked()
        });
        let (settings, lock) = (self.settings.clone(), self.lock.clone());
        let view = cx.new(|cx| SettingsWindow::new(settings, uin, unlocked, lock, workspace, window, cx));
        cx.subscribe_in(&view, window, Self::on_settings).detach();
        self.settings_window = Some(view.clone());
        self.overlays.open(Overlay::Settings);
        cx.notify();
        Some(view)
    }

    fn on_settings(
        &mut self,
        _: &Entity<SettingsWindow>,
        event: &SettingsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SettingsEvent::Closed => self.close_overlay(Overlay::Settings, window, cx),
            SettingsEvent::Look => self.follow_look(cx),
            SettingsEvent::Mode => {
                self.follow_look(cx);
                let dark = is_dark(self.settings.read(cx), self.system);
                let told =
                    if dark { "Đã chuyển sang giao diện Tối" } else { "Đã chuyển sang giao diện Sáng" };
                self.toast(told, ToastKind::Info, cx);
            }
            SettingsEvent::SplitInbox(on) => self.on_workspace(cx, |view, cx| view.ask_to_split(*on, cx)),
            SettingsEvent::PreviewsOn => self.on_workspace(cx, |view, cx| view.ask_links_again(cx)),
            SettingsEvent::PickDownloads => self.pick(PickPurpose::DownloadDir, cx),
            SettingsEvent::MoveStorage => self.pick(PickPurpose::StorageRoot, cx),
            SettingsEvent::ImportFile => self.pick(PickPurpose::MigrateFile, cx),
            SettingsEvent::ImportFolder => self.pick(PickPurpose::MigrateDir, cx),
            SettingsEvent::FeedOff => self.on_workspace(cx, |view, cx| view.leave_feed(cx)),
            SettingsEvent::ReloadStickers => {
                let mut packs = 0;
                self.on_workspace(cx, |view, cx| packs = view.reload_packs(cx));
                let told = format!("Đã nạp {packs} bộ Sticker Pack tùy chỉnh từ custom_stickers.json");
                self.toast(told, ToastKind::Info, cx);
            }
            SettingsEvent::LockHiddenChats => {
                self.on_workspace(cx, |view, cx| view.lock_hidden(cx));
                self.close_messages(window, cx);
                self.toast("Đã khoá lại các cuộc trò chuyện ẩn", ToastKind::Info, cx);
            }
            SettingsEvent::ManagePin(task) => self.ask_pin(String::new(), PinFor::Managing(*task), window, cx),
            SettingsEvent::SetUpLock => self.set_up_lock(window, cx),
            SettingsEvent::LockNow => self.close_lock(window, cx),
            SettingsEvent::LogOut => self.ask_to_log_out(window, cx),
            SettingsEvent::OpenAccount(uin) => {
                self.close_overlay(Overlay::Settings, window, cx);
                self.open_account(uin.clone(), window, cx);
            }
            SettingsEvent::InstallUpdate => self.install_update(window, cx),
            SettingsEvent::AddAccount => self.add_account(window, cx),
            SettingsEvent::Warned(text) => self.toast(text.clone(), ToastKind::Warning, cx),
            SettingsEvent::Told(text) => self.toast(text.clone(), ToastKind::Info, cx),
            SettingsEvent::Failed(text) => self.toast(text.clone(), ToastKind::Error, cx),
        }
    }

    /// Ask for a file or folder. Files that were moved stay so, whoever is signed in by then; any
    /// other answer counts only for the account that asked, even when the settings closed meanwhile.
    fn pick(&mut self, purpose: PickPurpose, cx: &mut Context<Self>) {
        let is_import = matches!(purpose, PickPurpose::MigrateFile | PickPurpose::MigrateDir);
        if self.picking || (is_import && self.importing) {
            let told = if self.picking { PICK_BUSY } else { imports::BUSY };
            return self.toast(told, ToastKind::Info, cx);
        }
        self.picking = true;
        let (account, epoch) = (self.account(cx).map(str::to_owned), account_epoch());
        let picked = cx.background_spawn(async move {
            match purpose {
                PickPurpose::DownloadDir => pick_native_folder_dialog_result("Chọn thư mục lưu file tải về"),
                PickPurpose::StorageRoot => move_storage(),
                PickPurpose::MigrateFile => pick_single_file().map_or(FolderPick::Cancelled, FolderPick::Picked),
                PickPurpose::MigrateDir => pick_native_folder_dialog_result("Chọn thư mục dữ liệu Zalo để nhập"),
            }
        });
        cx.spawn(async move |shell, cx| {
            let picked = picked.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.picking = false;
                let ours = shell.account(cx) == account.as_deref() && account_epoch() == epoch;
                if ours || purpose == PickPurpose::StorageRoot {
                    shell.picked(purpose, picked, cx);
                }
            });
        })
        .detach();
    }

    fn picked(&mut self, purpose: PickPurpose, picked: FolderPick, cx: &mut Context<Self>) {
        let path = match picked {
            FolderPick::Picked(path) => path,
            FolderPick::LaunchFailed(error) => return self.toast(format!("⚠️ {error}"), ToastKind::Warning, cx),
            FolderPick::Cancelled => return,
        };
        let dir = path.display().to_string();
        let told = match purpose {
            PickPurpose::DownloadDir => format!("Đã đổi thư mục lưu file: {dir}"),
            PickPurpose::StorageRoot => format!("✅ Đã chuyển vị trí lưu trữ sang: {dir}"),
            PickPurpose::MigrateFile | PickPurpose::MigrateDir => return self.import_history(path, cx),
        };
        self.toast(told, ToastKind::Info, cx);
        self.settings.update(cx, |settings, cx| {
            match purpose {
                PickPurpose::StorageRoot => settings.storage_root = dir,
                _ => settings.download_dir = dir,
            }
            settings.save();
            cx.notify();
        });
        if purpose == PickPurpose::StorageRoot {
            crate::storage_manager::clear_old_storage();
        }
    }

    /// Read the messages in `from` into the conversations of the account.
    pub fn import_history(&mut self, from: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.importing {
            return self.toast(imports::BUSY, ToastKind::Info, cx);
        }
        if self.workspace.as_ref().is_some_and(|view| view.read(cx).is_wiping()) {
            return self.toast(imports::WIPING, ToastKind::Info, cx);
        }
        let Some(uin) = self.account(cx).map(str::to_owned).filter(|uin| crate::account_manager::is_safe_uin(uin))
        else {
            return self.toast(imports::NO_ACCOUNT, ToastKind::Error, cx);
        };
        self.importing = true;
        let epoch = account_epoch();
        self.toast(imports::started(&from), ToastKind::Info, cx);
        let (done, result) = tokio::sync::oneshot::channel();
        crate::history_import::spawn(from, crate::store::db_path_for_account(&uin), move |result| {
            let _ = done.send(result);
        });
        cx.spawn(async move |shell, cx| {
            let result = result.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.importing = false;
                let outcome = match result {
                    Ok(Ok(outcome)) => outcome,
                    Ok(Err(error)) => {
                        return shell.toast(format!("⚠️ Lỗi nhập lịch sử: {error}"), ToastKind::Error, cx);
                    }
                    Err(_) => return,
                };
                let current = shell.account(cx) == Some(uin.as_str()) && account_epoch() == epoch;
                shell.toast(imports::finished(&outcome, current), ToastKind::Info, cx);
                if let Some(workspace) = shell.workspace.as_ref().filter(|_| current) {
                    workspace.update(cx, |workspace, cx| workspace.imported(outcome, cx));
                }
            });
        })
        .detach();
    }

    /// Draw everything in the colors, typeface, size and speed now set.
    fn follow_look(&mut self, cx: &mut Context<Self>) {
        self.apply_theme(cx);
        let settings = self.settings.read(cx);
        let (zoom, font, slide) =
            (settings.normalized_font_scale(), settings.font_family.clone(), toast_slide(settings));
        theme::set_zoom(zoom, cx);
        if self.font != font {
            fonts::choose(&font, cx);
            self.font = font;
        }
        self.toasts.update(cx, |toasts, _| toasts.slide = slide);
    }

    pub fn settings_window(&self) -> Option<&Entity<SettingsWindow>> {
        self.settings_window.as_ref()
    }

    /// Close the window about a message or a conversation, unless another took its place.
    fn end_about(&mut self, overlay: Overlay) -> bool {
        self.about_message.take_if(|(open, _)| *open == overlay).is_some()
    }

    fn close_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        let mut before = None;
        let held_focus = match overlay {
            Overlay::QuickSwitch => self.quick_switch.take().is_some(),
            Overlay::TaskCapture => {
                self.on_loaded(cx, |view, cx| view.end_capture(cx));
                self.task_capture.take().is_some()
            }
            Overlay::HiddenPin => self.hidden_pin.take().is_some(),
            Overlay::LockSetup => self.lock_setup.take().is_some(),
            Overlay::ProfileMenu => self.account_menu.take().is_some(),
            Overlay::SyncPopover => {
                if let Some(workspace) = &self.workspace {
                    workspace.update(cx, |view, cx| view.show_sync_open(false, cx));
                }
                self.sync_menu.take().is_some()
            }
            Overlay::PhoneLookup => {
                self.show_looking_up(false, cx);
                true
            }
            Overlay::CloudFolder => {
                if let Some(workspace) = &self.workspace {
                    workspace.update(cx, |view, cx| view.close_folder_dialog(cx));
                }
                self.folder.take().is_some()
            }
            Overlay::LabelManager => self.label_window.take().is_some_and(|view| {
                before = view.update(cx, |view, cx| view.finish(cx));
                true
            }),
            Overlay::FolderManager => self.folder_window.take().is_some_and(|view| {
                before = view.read(cx).focused_before();
                true
            }),
            Overlay::ReminderList => self.reminders.take().is_some(),
            Overlay::Schedule => {
                self.on_loaded(cx, |page, cx| page.close_schedule(cx));
                self.end_about(overlay)
            }
            Overlay::ReminderPicker => {
                self.on_loaded(cx, |page, _| page.end_reminder());
                self.end_about(overlay)
            }
            Overlay::Forward
            | Overlay::Reactions
            | Overlay::EditHistory
            | Overlay::SavedMessages
            | Overlay::MentionProfile
            | Overlay::DeleteThreadConfirm
            | Overlay::ClearHistoryConfirm
            | Overlay::LeaveGroupConfirm
            | Overlay::GroupConfirm
            | Overlay::ChatTool
            | Overlay::OwnProfile
            | Overlay::OwnCode => self.end_about(overlay),
            Overlay::GroupInvite => {
                if let Some(workspace) = &self.workspace {
                    workspace.update(cx, |view, _| view.end_invite());
                }
                self.end_about(overlay)
            }
            Overlay::ImageViewer => self.photo_viewer.take().is_some_and(|viewer| {
                viewer.update(cx, |viewer, cx| viewer.finish(cx));
                true
            }),
            Overlay::DocViewer => self.document_viewer.take().is_some_and(|viewer| {
                viewer.update(cx, |viewer, cx| viewer.finish(cx));
                true
            }),
            Overlay::Settings => {
                let view = self.settings_window.take();
                if let Some(workspace) = &self.workspace {
                    workspace.update(cx, |view, cx| view.show_settings_open(false, cx));
                }
                view.is_some_and(|view| {
                    view.update(cx, |view, cx| view.finish(cx));
                    true
                })
            }
            _ => false,
        };
        if held_focus {
            let settings = self.settings_window.as_ref().map(|view| view.read(cx).focus_handle());
            let photo = self.photo_viewer.as_ref().map(|view| view.read(cx).focus_handle());
            let document = self.document_viewer.as_ref().map(|view| view.read(cx).focus_handle());
            before.or(settings).or(photo).or(document).unwrap_or_else(|| self.focus.clone()).focus(window, cx);
        }
        self.overlays.close(overlay);
        cx.notify();
    }

    fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(overlay) = self.overlays.top() {
            self.close_overlay(overlay, window, cx);
        }
    }

    pub fn quick_switch(&self) -> Option<&Entity<QuickSwitch>> {
        self.quick_switch.as_ref()
    }

    pub fn hidden_pin(&self) -> Option<&Entity<HiddenPin>> {
        self.hidden_pin.as_ref()
    }

    /// Copy what is selected in the messages.
    fn copy_selection(&mut self, _: &CopySelection, window: &mut Window, cx: &mut Context<Self>) {
        let viewer = self.document_viewer.clone();
        let mut copied = viewer.is_some_and(|view| view.update(cx, |view, cx| view.copy_selected_text(window, cx)));
        if !copied {
            self.on_workspace(cx, |workspace, cx| copied = workspace.copy_selected_text(window, cx));
        }
        if !copied {
            cx.propagate();
        }
    }

    /// A key of the Tasks page; any other page lets it through.
    fn task_action(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Workspace, &mut Context<Workspace>) -> bool) {
        let mut taken = false;
        if self.overlays.is_empty() {
            self.on_workspace(cx, |workspace, cx| taken = act(workspace, cx));
        }
        if !taken {
            cx.propagate();
        }
    }

    fn search_chat(&mut self, _: &SearchChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_switch.is_none() && !self.is_asking(cx) && self.settings_window.is_none() {
            self.on_workspace(cx, |workspace, cx| workspace.toggle_chat_search(window, cx));
        }
    }

    /// Whether nothing lies over the main screen.
    fn allows_pages(&self, cx: &App) -> bool {
        let covered = self.workspace.as_ref().is_some_and(|workspace| {
            let workspace = workspace.read(cx);
            workspace.info_covers_chat(cx) || workspace.asks_about_tasks() || workspace.asks_about_files()
        });
        self.overlays.allow_pages() && !covered && self.welcome.is_none()
    }

    /// Change the main screen when no dialog is open above it.
    fn on_page(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        if self.allows_pages(cx) {
            self.on_workspace(cx, change);
        }
    }

    /// Esc closes the overlay opened last, then clears the message box, then empties the search of the list, then closes the search
    /// of the conversation. An open menu or dialog takes the
    /// key before this.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        let escape = event.keystroke.key == "escape" && !held.control && !held.platform;
        if !escape {
            if let Some(direction) = self.arrow_step(event, window, cx) {
                self.step(direction, false, window, cx);
                return cx.stop_propagation();
            }
            if self.overlays.is_empty() && self.focus.is_focused(window) {
                let mut taken = false;
                let (key, control) = (event.keystroke.key.as_str(), held.secondary(cx));
                let plain = !held.alt && !held.shift;
                self.on_workspace(cx, |workspace, cx| taken = plain && workspace.task_key(key, control, cx));
                if taken {
                    cx.stop_propagation();
                }
            }
            return;
        }
        self.on_workspace(cx, |workspace, cx| workspace.deselect_text(cx));
        if !self.is_locked(cx) && (self.escape_release(cx) || self.welcome.is_some()) {
            cx.stop_propagation();
        } else if let Some(top) = self.overlays.top() {
            cx.stop_propagation();
            self.close_overlay(top, window, cx);
        } else {
            self.on_workspace(cx, |workspace, cx| {
                if workspace.escape_notes(window, cx)
                    || workspace.escape_tasks(window, cx)
                    || workspace.escape_info(cx)
                    || workspace.close_map(window, cx)
                    || workspace.escape_floats(cx)
                    || workspace.escape_picking(cx)
                    || workspace.escape_composer(cx)
                    || workspace.clear_search(window, cx)
                    || workspace.close_chat_search(cx)
                {
                    cx.stop_propagation();
                }
            });
        }
    }

    /// What an open overlay looks like.
    fn overlay(&self, overlay: Overlay, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let shell = cx.entity();
        let close = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            shell.update(cx, |shell, cx| shell.close_overlay(overlay, window, cx));
        };
        match overlay {
            Overlay::ShortcutSheet => {
                let sheet =
                    FloatingWindow::new("shortcut-sheet", CHEAT_SHEET_TITLE, shortcut_sheet::content(cx), close);
                Some(sheet.into_any_element())
            }
            Overlay::LogoutConfirm => {
                let name = self.workspace.as_ref().map(|view| view.read(cx).account().name.as_str());
                let leave = cx.listener(|shell, _, window, cx| shell.log_out(window, cx));
                Some(logout::question(name.unwrap_or_default(), leave, close, window, cx).into_any_element())
            }
            Overlay::WipeConfirm => {
                let wipe = cx.listener(|shell, _, window, cx| shell.wipe(window, cx));
                Some(logout::wipe_question(wipe, close, window, cx).into_any_element())
            }
            Overlay::ProfileMenu => self.account_menu.clone().map(IntoElement::into_any_element),
            Overlay::SyncPopover => self.sync_menu.clone().map(IntoElement::into_any_element),
            Overlay::PhoneLookup => self.phone.clone().map(IntoElement::into_any_element),
            Overlay::CloudFolder => self.folder.clone().map(IntoElement::into_any_element),
            Overlay::Forward
            | Overlay::Reactions
            | Overlay::EditHistory
            | Overlay::SavedMessages
            | Overlay::MentionProfile
            | Overlay::Schedule
            | Overlay::ReminderPicker
            | Overlay::DeleteThreadConfirm
            | Overlay::ClearHistoryConfirm
            | Overlay::LeaveGroupConfirm
            | Overlay::GroupConfirm
            | Overlay::GroupInvite
            | Overlay::ChatTool
            | Overlay::OwnProfile
            | Overlay::OwnCode => self.about_message.as_ref().map(|(_, view)| view.clone().into_any_element()),
            Overlay::ReminderList => self.reminders.clone().map(IntoElement::into_any_element),
            Overlay::LabelManager => self.label_window.clone().map(IntoElement::into_any_element),
            Overlay::FolderManager => self.folder_window.clone().map(IntoElement::into_any_element),
            Overlay::ImageViewer => self.photo_viewer.clone().map(IntoElement::into_any_element),
            Overlay::DocViewer => self.document_viewer.clone().map(IntoElement::into_any_element),
            Overlay::QuickSwitch => self.quick_switch.clone().map(IntoElement::into_any_element),
            Overlay::TaskCapture => self.task_capture.clone().map(IntoElement::into_any_element),
            Overlay::Settings => self.settings_window.clone().map(IntoElement::into_any_element),
            Overlay::HiddenPin => self.hidden_pin.clone().map(IntoElement::into_any_element),
            Overlay::LockSetup => self.lock_setup.clone().map(IntoElement::into_any_element),
            _ => None,
        }
    }

    /// Whether messages of an account whose login ended can be shown.
    fn has_history(&self) -> bool {
        let list = self.early_list.as_ref().filter(|_| self.workspace.is_none());
        list.is_some_and(|list| !list.threads.is_empty() && self.expired.as_ref() == Some(&list.account.uin))
    }

    /// Read the stored conversations of the account whose login ended.
    pub fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(list) = self.early_list.take() {
            self.login = None;
            self.show_workspace(list.account.clone(), window, cx);
            self.load_list(list, window, cx);
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn follow_system(&mut self, window: &Window, cx: &mut Context<Self>) {
        let look = window.appearance();
        self.system = if self.system_answers { Some(look) } else { declared(look) };
        self.apply_theme(cx);
    }

    /// The desktop declares whether it is light or dark.
    pub fn system_answers(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.system_answers = true;
        self.follow_system(window, cx);
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let system = self.system;
        self.settings.update(cx, |settings, _| {
            let dark = is_dark(settings, system);
            settings.theme_mode = if dark { "light" } else { "dark" }.to_owned();
            settings.save();
        });
        self.apply_theme(cx);
    }

    fn apply_theme(&self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx);
        let palette = settings.palette(is_dark(settings, self.system)).convert();
        theme::apply(palette, cx);
    }

    /// The way a plain arrow key goes through the conversations, unless something else uses it. The
    /// search box of the list takes its own (see [`Workspace::step_from_search`]).
    fn arrow_step(&self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> Option<Direction> {
        let direction = match event.keystroke.key.as_str() {
            "up" => Direction::Prev,
            "down" => Direction::Next,
            _ => return None,
        };
        let updates = self.updates.read(cx);
        let covered = !self.overlays.is_empty()
            || !self.allows_pages(cx)
            || self.is_locked(cx)
            || updates.notes_open
            || (updates.open && !updates.waits)
            || menu_has_focus(window);
        let page = self.workspace.as_ref()?.read(cx).page();
        let steps = !event.keystroke.modifiers.modified()
            && bare_arrow_steps_allowed(page, covered, window.has_focused_input(cx), false);
        steps.then_some(direction)
    }

    fn step(&self, direction: Direction, unread_only: bool, window: &Window, cx: &mut Context<Self>) {
        let note = self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).note_has_keys(window, cx));
        if self.quick_switch.is_none() && !self.is_asking(cx) && self.settings_window.is_none() && !note {
            self.on_workspace(cx, |workspace, cx| workspace.step(direction, unread_only, cx));
        }
    }

    /// Hand keys to the page on screen, or on to whatever else wants them.
    fn on_page_keys(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        keys: impl FnOnce(&mut Workspace, &Window, &mut Context<Workspace>) -> bool,
    ) {
        let mut taken = false;
        self.on_page(cx, |workspace, cx| taken = keys(workspace, window, cx));
        if !taken {
            cx.propagate();
        }
    }

    /// Quit, once the notes are stored.
    fn on_quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        if self.quits_now(window, cx) {
            main_window::quit(cx);
        }
    }

    fn open_page(&mut self, OpenPage(page): &OpenPage, _: &mut Window, cx: &mut Context<Self>) {
        if self.allows_pages(cx) {
            self.on_workspace(cx, |workspace, cx| {
                if workspace.page() != *page {
                    workspace.open_page(*page, cx);
                }
            });
        }
    }
}

/// `None` when animations are off.
fn animation_speed(settings: &AppSettings) -> Option<f32> {
    settings.animations_enabled.then(|| settings.normalized_animation_speed())
}

fn motion_of(settings: &AppSettings) -> Motion {
    Motion::new(settings.animations_enabled, settings.normalized_animation_speed())
}

/// How long a new toast takes to appear; `None` without animations.
fn toast_slide(settings: &AppSettings) -> Option<Duration> {
    animation_speed(settings).map(|speed| Duration::from_secs_f32((TOAST_SLIDE / speed).max(TOAST_SLIDE_MIN)))
}

/// Tell the lock that somebody uses the mouse, wherever in the window.
pub(super) fn watch_pointer(lock: Entity<LockView>) -> impl IntoElement {
    let listen = move |_, (), window: &mut Window, _: &mut App| {
        fn watch<E: MouseEvent>(lock: Entity<LockView>, window: &mut Window) {
            window.on_mouse_event(move |_: &E, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    lock.update(cx, |lock, cx| lock.note_activity(cx));
                }
            });
        }
        watch::<MouseMoveEvent>(lock.clone(), window);
        watch::<MouseDownEvent>(lock.clone(), window);
        watch::<ScrollEvent>(lock.clone(), window);
    };
    canvas(|_, _, _| (), listen).absolute().size_0()
}

fn apply_theme(settings: &AppSettings, system: Option<WindowAppearance>, cx: &mut App) {
    theme::apply(settings.palette(is_dark(settings, system)).convert(), cx);
}

/// What a new window's `appearance` says about the system. On Linux GPUI reports light until the
/// desktop answers, which not every desktop does.
pub fn declared(appearance: WindowAppearance) -> Option<WindowAppearance> {
    Some(appearance).filter(|look| !cfg!(target_os = "linux") || *look != WindowAppearance::Light)
}

/// Whether the stored theme choice means the dark palette, also when the system declares nothing.
pub fn is_dark(settings: &AppSettings, system: Option<WindowAppearance>) -> bool {
    match settings.theme_mode.as_str() {
        "light" => false,
        "system" => !matches!(system, Some(WindowAppearance::Light | WindowAppearance::VibrantLight)),
        _ => true,
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.is_locked(cx);
        self.follow_welcome(window, cx);
        let release = self.release_window(window, cx);
        let ready = self.update_card(window, cx);
        let signed_in = self.login.is_none() && self.workspace.is_some();
        let from_below = self.workspace.as_ref().is_some_and(|view| view.read(cx).toasts_from_below());
        self.toasts.update(cx, |toasts, _| {
            toasts.signed_in = signed_in;
            toasts.from_below = signed_in && from_below;
            toasts.lifted = self.card_takes.get();
        });
        let screen = match &self.login {
            _ if locked => self.lock.clone().into_any_element(),
            Some(login) => login.clone().into_any_element(),
            None => self.workspace.clone().map_or_else(|| Empty.into_any_element(), IntoElement::into_any_element),
        };
        let lock_button = (!locked && (self.workspace.is_some() || self.has_accounts)).then(|| {
            let click: ClickHandler = Rc::new(cx.listener(|shell, _, window, cx| shell.lock_clicked(window, cx)));
            (self.lock.read(cx).model().config.enabled, click)
        });
        let hides = main_window::hides_to_tray(self.settings.read(cx).close_to_tray, cx);
        let in_call = cfg!(windows) && self.calls.read(cx).active().is_some();
        let account = self.workspace.as_ref().filter(|_| !locked).map(|w| w.read(cx).account().name.clone());
        let bar = TitleBar {
            account,
            to_tray: hides && !in_call,
            on_theme: Rc::new(cx.listener(|shell, _, _, cx| shell.toggle_theme(cx))),
            lock: lock_button,
            on_history: (!locked && self.has_history()).then(|| {
                let show: ClickHandler = Rc::new(cx.listener(|shell, _, window, cx| shell.show_history(window, cx)));
                show
            }),
            on_close: Rc::new(cx.listener(|shell, _, window, cx| shell.close_window(window, cx))),
            update: self.update_button(cx).filter(|_| !locked),
        };
        let overlays = self.overlays.order().iter().filter_map(|overlay| self.overlay(*overlay, window, cx));
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::toggle_shortcut_sheet))
            .on_action(cx.listener(Self::show_privacy))
            .on_action(cx.listener(Self::toggle_quick_switch))
            .on_action(cx.listener(Self::on_lock))
            .on_action(cx.listener(Self::toggle_task_capture))
            .on_action(cx.listener(|shell, _: &DuplicateTask, _, cx| shell.task_action(cx, Workspace::copy_task_key)))
            .on_action(
                cx.listener(|shell, _: &PreviousThread, window, cx| shell.step(Direction::Prev, false, window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextThread, window, cx| shell.step(Direction::Next, false, window, cx)))
            .on_action(
                cx.listener(|shell, _: &PreviousUnread, window, cx| shell.step(Direction::Prev, true, window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextUnread, window, cx| shell.step(Direction::Next, true, window, cx)))
            .on_action(cx.listener(Self::copy_selection))
            .on_action(cx.listener(Self::search_chat))
            .on_action(cx.listener(|shell, _: &PasteFiles, window, cx| {
                shell.on_page(cx, |page, cx| {
                    let into_note = page.note_has_keys(window, cx) && page.paste_into_note(cx);
                    if !into_note && !(page.task_has_keys(window, cx) && page.paste_into_task(cx)) {
                        page.paste_files(PastedBy::Page, cx);
                    }
                })
            }))
            .on_action(cx.listener(|shell, _: &NewOnPage, window, cx| {
                shell
                    .on_page_keys(window, cx, |page, window, cx| page.new_on_page(window, cx) || page.new_task_key(cx));
            }))
            .on_action(cx.listener(|shell, _: &FindOnPage, window, cx| {
                shell.on_page_keys(window, cx, |page, _, cx| page.find_on_page(cx));
            }))
            .on_action(cx.listener(|shell, _: &SaveOnPage, window, cx| {
                shell.on_page_keys(window, cx, |page, window, cx| {
                    page.save_on_page(window, cx) || page.save_task_key(window, cx)
                });
            }))
            .on_action(cx.listener(|shell, _: &QuickNote, _, cx| shell.on_page(cx, Workspace::quick_note)))
            .on_action(cx.listener(Self::on_quit))
            .on_action(cx.listener(|shell, _: &TakeScreenshot, _, cx| shell.on_page(cx, Workspace::take_screenshot)))
            .on_action(cx.listener(Self::open_page))
            .capture_key_down(cx.listener(|shell, _, _, cx| shell.lock.update(cx, |lock, cx| lock.note_activity(cx))))
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .map(|el| match theme::backdrop(&palette(cx)) {
                Some(backdrop) => el.child(backdrop),
                None => el.bg(palette(cx).bg_app),
            })
            .child(scrolling::follow(self.scrolling.clone()))
            .child(announce("new-message", self.corner.read(cx).announcement(cx), false))
            .child(bar)
            .child(div().flex_1().min_h_0().child(screen))
            .children(ready)
            .children(overlays)
            .children(self.welcome.clone())
            .children(release)
            .when(!locked, |el| el.child(self.toasts.clone()))
            .child(watch_pointer(self.lock.clone()))
    }
}

/// Keep only a few pictures and give the rest of the memory back. Only for a hidden or locked window.
fn give_back_memory(cx: &mut App) {
    pictures::shrink_to(HIDDEN_PICTURES, cx);
    crate::mem_compact::give_back_memory();
}
