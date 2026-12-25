//! Root view of the main window: owns the settings, the event stream and what is on screen.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, AnyElement, App, AppContext, Context, DispatchPhase, Empty, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseDownEvent, MouseEvent, MouseMoveEvent, ParentElement, Render, ScrollEvent, Styled,
    Subscription, Task, Window, WindowAppearance,
};

use super::bridge::{self, EventSource};
use super::components::floating_window::FloatingWindow;
use super::components::press::ClickHandler;
use super::scrolling::{self, Scrolling};
use super::shortcuts::{
    CopySelection, Lock, NextThread, NextUnread, OpenPage, PasteFiles, PreviousThread, PreviousUnread, SearchChat,
    ShowPrivacy, TakeScreenshot, ToggleQuickSwitch, ToggleShortcutSheet,
};
use super::theme::{self, palette};
use super::title_bar::TitleBar;
use super::toasts::Toasts;
use super::views::composer::PastedBy;
use super::views::hidden_pin::{HiddenPin, HiddenPinEvent, PinFor};
use super::views::incoming::Seat;
use super::views::lock::{LockEvent, LockView};
use super::views::login::{LoginEvent, LoginView};
use super::views::quick_switch::{Picked, QuickSwitch};
use super::views::settings::{SettingsEvent, SettingsWindow};
use super::views::workspace::{Workspace, WorkspaceEvent};
use super::{fonts, main_window, pictures, shortcut_sheet};
use crate::account_bind;
use crate::account_manager::{account_epoch, has_any_saved_credentials, AccountStamp};
use crate::app_core::desktop::{pick_native_folder_dialog_result, FolderPick};
use crate::app_core::events::{accept_login_attempt_event, BackupImageError, GuiEvent};
use crate::app_core::model::lock::LockModel;
use crate::app_core::model::stickers::Stickers;
use crate::app_core::model::stored_list::{Account, StoredList};
use crate::app_core::settings::AppSettings;
use crate::app_core::textures::set_backup_media_scope;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::login::unix_now;
use crate::login_attempt::ATTEMPTS;
use crate::thread_draft::LoadedDrafts;
use crate::ui_core::navigation::{Direction, CHEAT_SHEET_TITLE};
use crate::ui_core::overlay::{Overlay, OverlayStack};
use crate::ui_core::settings_search::SettingsTab;
use crate::ui_core::thread_row::window_title;
use crate::ui_core::title_bar::LOCK_NEEDS_LOGIN;
use crate::ui_core::toast::ToastKind;

/// Time a new toast takes to appear at normal animation speed, and the least it may take.
const TOAST_SLIDE: f32 = 0.18;
const TOAST_SLIDE_MIN: f32 = 0.05;

/// How often the lock looks at the clocks.
const LOCK_CLOCK: Duration = Duration::from_secs(5);

/// Said instead of doing what only the egui frontend can.
const MISSING: &str = "Màn hình này chưa có trên giao diện mới";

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
    /// Shown while nobody is signed in.
    login: Option<Entity<LoginView>>,
    lock: Entity<LockView>,
    /// Whether this device keeps an account the lock could protect.
    has_accounts: bool,
    /// A saved account is being opened.
    switching: bool,
    /// Notices that came while the app was locked.
    held: Vec<(String, ToastKind)>,
    /// What Esc closes, and the order it is drawn in.
    overlays: OverlayStack,
    quick_switch: Option<Entity<QuickSwitch>>,
    hidden_pin: Option<Entity<HiddenPin>>,
    settings_window: Option<Entity<SettingsWindow>>,
    /// The dialog for the folder of downloads is open.
    picking_folder: bool,
    scrolling: Entity<Scrolling>,
    toasts: Entity<Toasts>,
    /// The font choice in use.
    font: String,
    /// Has the focus while no control does, so that shortcuts reach this view.
    focus: FocusHandle,
    _tasks: [Task<()>; 2],
    _subscriptions: [Subscription; 5],
}

impl Shell {
    pub fn new(start: Start, source: EventSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Start { settings, account, expired, lock, has_accounts } = start;
        let appearance = cx.observe_window_appearance(window, |shell, window, cx| {
            shell.apply_theme(window.appearance(), cx);
        });
        apply_theme(&settings, window.appearance(), cx);
        let slide = toast_slide(&settings);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| match &shell.settings_window {
            Some(settings) if shell.top_overlay() == Some(Overlay::Settings) => {
                settings.read(cx).focus_handle().focus(window, cx);
            }
            _ => shell.focus.focus(window, cx),
        });
        let lock = cx.new(|cx| LockView::new(lock, window, cx));
        let unlocked = cx.subscribe_in(&lock, window, |shell, _, event, window, cx| match event {
            LockEvent::Opened => shell.unlocked(window, cx),
            LockEvent::Due => shell.close_lock(window, cx),
        });
        let lock_changed = cx.observe(&lock, |_, _, cx| cx.notify());
        let quits = cx.on_app_quit(|shell, cx| {
            shell.leave_workspace(cx);
            async {}
        });
        cx.on_release(|shell, cx| {
            shell.leave_workspace(cx);
        })
        .detach();
        let clock = cx.spawn_in(window, async move |shell, cx| loop {
            cx.background_executor().timer(LOCK_CLOCK).await;
            if shell.update_in(cx, Self::follow_clock).is_err() {
                break;
            }
        });
        let font = settings.font_family.clone();
        let settings = cx.new(|_| settings);
        let mut shell = Self {
            scrolling: Scrolling::new(settings.clone(), cx),
            settings,
            workspace: None,
            early_list: None,
            expired,
            stickers: None,
            login: None,
            lock,
            has_accounts,
            switching: false,
            held: Vec::new(),
            overlays: OverlayStack::default(),
            quick_switch: None,
            hidden_pin: None,
            settings_window: None,
            picking_folder: false,
            toasts: cx.new(|cx| Toasts::new(slide, cx)),
            font,
            focus,
            _tasks: [bridge::pump(source, Self::on_event, window, cx), clock],
            _subscriptions: [appearance, focus_lost, unlocked, lock_changed, quits],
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
        cx.subscribe_in(&login, window, |shell, _, event, _, cx| match event {
            LoginEvent::Toast(text, kind) => shell.toast(text.clone(), *kind, cx),
            LoginEvent::OpenAccount(uin) => shell.open_account(uin.clone(), cx),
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
        let early = self.early_list.take().filter(|list| list.account.uin == account.uin);
        let settings = self.settings.clone();
        let stored_only = self.expired.as_ref() == Some(&account.uin);
        let workspace = cx.new(|cx| Workspace::new(account, settings, stored_only, window, cx));
        cx.subscribe_in(&workspace, window, |shell, _, event, window, cx| match event {
            WorkspaceEvent::Alert(alert) => main_window::alert(alert, window.is_window_active(), cx),
            WorkspaceEvent::Settings => shell.toggle_settings(window, cx),
            WorkspaceEvent::Missing => shell.toast(MISSING, ToastKind::Info, cx),
            WorkspaceEvent::Told(text) => shell.toast(text.clone(), ToastKind::Info, cx),
            WorkspaceEvent::Warned(text) => shell.toast(*text, ToastKind::Warning, cx),
            WorkspaceEvent::Failed(text) => shell.toast(text.clone(), ToastKind::Error, cx),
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
        if let Some(tx) = WORKER_TX.get().filter(|_| !stored_only) {
            // Sends that a closed app left behind.
            let origin = AccountStamp::new(workspace.read(cx).account().uin.clone(), account_epoch());
            let _ = tx.send(WorkerCmd::ReconcileOutbox { origin });
        }
        self.workspace = Some(workspace);
        if let Some(list) = early {
            self.stored_list(list, window, cx);
        }
    }

    /// Store what was typed on the main screen before it closes. Returns the account and its drafts.
    fn leave_workspace(&mut self, cx: &mut App) -> Option<(String, LoadedDrafts)> {
        if let Some(settings) = &self.settings_window {
            settings.update(cx, |settings, cx| settings.finish(cx));
        }
        let workspace = self.workspace.as_ref()?;
        self.stickers = Some(workspace.update(cx, |view, _| view.take_stickers()));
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
        if self.is_locked(cx) {
            self.held.push((text.into(), kind));
        } else {
            self.toasts.update(cx, |toasts, cx| toasts.push(text, kind, cx));
        }
    }

    fn show_held_toasts(&mut self, cx: &mut Context<Self>) {
        for (text, kind) in std::mem::take(&mut self.held) {
            self.toast(text, kind, cx);
        }
    }

    fn open_account(&mut self, uin: String, cx: &mut Context<Self>) {
        if self.switching {
            return;
        }
        let seq = account_bind::raise_switch();
        let command = WorkerCmd::SwitchAccount { target_uin: uin, seq };
        self.switching = WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok());
        if !self.switching {
            account_bind::finish_switch(seq);
            self.toast("Không gửi được yêu cầu chuyển tài khoản. Vui lòng thử lại.", ToastKind::Error, cx);
        }
    }

    fn signed_in(&mut self, account: Account, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlays(window, cx);
        self.switching = false;
        self.has_accounts = true;
        self.expired = None;
        self.login = None;
        self.keep_preferences(&account.uin, cx);
        self.show_workspace(account, window, cx);
        if !self.is_locked(cx) {
            self.lock.update(cx, |lock, cx| lock.note_activity(cx));
            self.focus.focus(window, cx);
        }
        cx.notify();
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
        if self.workspace.is_some() {
            self.leave_workspace(cx);
            self.keep_preferences("", cx);
            self.workspace = None;
            set_backup_media_scope("");
            window.set_window_title(&window_title(0));
        }
        self.early_list = None;
        self.expired = None;
        let login = self.show_login(window, cx);
        login.update(cx, |login, cx| login.restart(window, cx));
        cx.notify();
    }

    /// The server ended the login of the account: show the login screen, where the worker sends a new
    /// code, and keep the conversations for reading. The preferences of the account stay in use, or
    /// hidden conversations would open there without their PIN.
    fn session_expired(&mut self, reason: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace.clone() {
            self.close_overlays(window, cx);
            self.switching = false;
            let list = workspace.update(cx, |workspace, cx| workspace.take_list(cx));
            self.settings.update(cx, |settings, _| {
                settings.save_account_preferences(&list.account.uin);
                settings.save();
            });
            self.expired = Some(list.account.uin.clone());
            if self.early_list.as_ref().is_none_or(|early| early.account.uin != list.account.uin) {
                self.early_list = Some(Box::new(list));
            }
            self.workspace = None;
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

    /// Each screen takes over its events when it moves here from egui.
    pub fn on_event(&mut self, event: GuiEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(event) = accept_login_attempt_event(&ATTEMPTS, event) else {
            return;
        };
        match event {
            GuiEvent::LoginSuccess { .. } if self.switching => {}
            GuiEvent::LoginSuccess { name, uin, avatar } => {
                self.signed_in(Account { uin, name, avatar, ..Account::default() }, window, cx);
            }
            GuiEvent::AccountSwitched { uin, epoch, name, avatar, send2me_id, seq, .. } => {
                account_bind::finish_switch(seq);
                if epoch == account_epoch() {
                    self.signed_in(Account { uin, name, avatar, send2me_id }, window, cx);
                    if let Some(tx) = WORKER_TX.get() {
                        let _ = tx.send(WorkerCmd::RefreshThreads);
                    }
                } else {
                    self.switching = false;
                }
            }
            GuiEvent::AccountSwitchFailed { message, current } => {
                self.toast(message, ToastKind::Info, cx);
                if current.uin.is_empty() {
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
            GuiEvent::StoredListLoaded(list) => self.stored_list(list, window, cx),
            event @ (GuiEvent::StickerStoreLoaded(_)
            | GuiEvent::StickerPackItemsLoaded { .. }
            | GuiEvent::StickerSearchResults { .. }
            | GuiEvent::StickerSuggestKeywordsLoaded(_)
            | GuiEvent::ComposerStickerSuggestions { .. }) => {
                self.on_loaded(cx, |view, cx| view.stickers_came(event, cx));
            }
            GuiEvent::StickerImageReady { key, image } => pictures::loaded(key, image, cx),
            GuiEvent::StickerImageFailed { key, permanent } => pictures::failed(&key, permanent, cx),
            GuiEvent::BackupImageFetched { scope, key, result } if scope.is_current() => match result {
                Ok((image, _)) => pictures::loaded(key, image, cx),
                Err(BackupImageError::Stale) => {}
                Err(error) => pictures::failed(&key, matches!(error, BackupImageError::Permanent), cx),
            },
            GuiEvent::MapImageReady { key, image } => pictures::loaded(key, image, cx),
            GuiEvent::MapImageFailed { key, .. } => pictures::failed(&key, true, cx),
            GuiEvent::PollDetailLoaded { origin, poll_id, result } => {
                self.on_loaded(cx, |view, cx| view.poll_loaded(&origin, poll_id, result, cx));
            }
            GuiEvent::PollVoted { origin, poll_id, result } => {
                self.on_loaded(cx, |view, cx| view.poll_voted(&origin, poll_id, result, cx));
            }
            GuiEvent::ZInstantCardLoaded { msg_id, card } => {
                self.on_loaded(cx, |view, cx| view.oa_card_loaded(&msg_id, &card, cx));
            }
            GuiEvent::MessageTranslated { thread_id, msg_id, result, generation } => self.on_loaded(cx, |view, cx| {
                view.translated((&thread_id, &msg_id), generation, result, cx);
            }),
            GuiEvent::ImageCopied(Ok(())) => self.toast("Đã sao chép ảnh vào bộ nhớ tạm", ToastKind::Info, cx),
            GuiEvent::ImageCopied(Err(why)) => {
                self.toast(format!("Không sao chép được ảnh: {why}"), ToastKind::Error, cx);
            }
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
            #[cfg(windows)]
            GuiEvent::SettingsSaveFailed => self.show_error("Không thể lưu cài đặt.", cx),
            event => {
                let lock = self.lock.read(cx).model();
                let seat =
                    Seat { focused: window.is_window_active() && !lock.locked, masked: lock.masks_notifications() };
                if let Some(view) = &self.workspace {
                    view.update(cx, |view, cx| view.receive(event, seat, window, cx));
                }
            }
        }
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
    fn follow_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.update(cx, |lock, cx| lock.tick(cx)) {
            self.close_lock(window, cx);
        }
    }

    /// Lock when closing the window only hides it. Returns the setting for that.
    pub(super) fn lock_before_hiding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let close_to_tray = self.settings.read(cx).close_to_tray;
        if !main_window::is_quitting(cx) && main_window::hides_to_tray(close_to_tray, cx) {
            self.close_lock(window, cx);
        }
        close_to_tray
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
        self.close_overlays(window, cx);
        self.toasts.update(cx, |toasts, cx| toasts.clear(cx));
        if let Some(workspace) = &self.workspace {
            workspace.update(cx, |workspace, cx| workspace.lock(cx));
        }
        self.lock.update(cx, |lock, cx| lock.close(window, cx));
        cx.notify();
    }

    /// The passcode field had the focus.
    fn unlocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.show_held_toasts(cx);
        cx.notify();
    }

    fn lock_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.read(cx).model().config.enabled {
            self.close_lock(window, cx);
        } else if self.workspace.is_some() {
            self.toast(MISSING, ToastKind::Info, cx);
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

    fn toggle_quick_switch(&mut self, _: &ToggleQuickSwitch, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.is_locked(cx)) else { return };
        if self.quick_switch.is_some() {
            return self.close_overlay(Overlay::QuickSwitch, window, cx);
        }
        if self.hidden_pin.is_some() {
            return;
        }
        self.overlays.close(Overlay::ShortcutSheet);
        let switch = cx.new(|cx| QuickSwitch::new(workspace, window, cx));
        cx.subscribe_in(&switch, window, |shell, _, Picked(id), window, cx| {
            shell.close_overlay(Overlay::QuickSwitch, window, cx);
            shell.on_workspace(cx, |workspace, cx| workspace.open_by_id(id, cx));
        })
        .detach();
        self.quick_switch = Some(switch);
        self.overlays.open(Overlay::QuickSwitch);
        cx.notify();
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
                HiddenPinEvent::Forgotten => shell.toast(MISSING, ToastKind::Info, cx),
                HiddenPinEvent::Closed => {}
            }
        })
        .detach();
        self.hidden_pin = Some(ask);
        self.overlays.open(Overlay::HiddenPin);
        cx.notify();
    }

    fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_window.is_some() {
            return self.close_overlay(Overlay::Settings, window, cx);
        }
        self.open_settings(window, cx);
    }

    fn show_privacy(&mut self, _: &ShowPrivacy, window: &mut Window, cx: &mut Context<Self>) {
        if self.hidden_pin.is_some() {
            return;
        }
        self.overlays.close(Overlay::ShortcutSheet);
        self.close_overlay(Overlay::QuickSwitch, window, cx);
        if let Some(view) = self.open_settings(window, cx) {
            view.update(cx, |view, cx| view.show(SettingsTab::Privacy, cx));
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
        let uin = self.account(cx)?.to_owned();
        let unlocked = self.workspace.as_ref().is_some_and(|workspace| {
            workspace.update(cx, |view, cx| {
                view.show_settings_open(true, cx);
                view.has_unlocked()
            })
        });
        let settings = self.settings.clone();
        let view = cx.new(|cx| SettingsWindow::new(settings, uin, unlocked, window, cx));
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
            SettingsEvent::Look => self.follow_look(window, cx),
            SettingsEvent::Mode => {
                self.follow_look(window, cx);
                let dark = is_dark(self.settings.read(cx), window.appearance());
                let told =
                    if dark { "Đã chuyển sang giao diện Tối" } else { "Đã chuyển sang giao diện Sáng" };
                self.toast(told, ToastKind::Info, cx);
            }
            SettingsEvent::SplitInbox(on) => self.on_workspace(cx, |view, cx| view.ask_to_split(*on, cx)),
            SettingsEvent::PreviewsOn => self.on_workspace(cx, |view, cx| view.ask_links_again(cx)),
            SettingsEvent::PickDownloads => self.pick_downloads(cx),
            SettingsEvent::FeedOff => self.on_workspace(cx, |view, cx| view.leave_feed(cx)),
            SettingsEvent::ReloadStickers => {
                let mut packs = 0;
                self.on_workspace(cx, |view, cx| packs = view.reload_packs(cx));
                let told = format!("Đã nạp {packs} bộ Sticker Pack tùy chỉnh từ custom_stickers.json");
                self.toast(told, ToastKind::Info, cx);
            }
            SettingsEvent::LockHiddenChats => {
                self.on_workspace(cx, |view, cx| view.lock_hidden(cx));
                self.toast("Đã khoá lại các cuộc trò chuyện ẩn", ToastKind::Info, cx);
            }
            SettingsEvent::Missing => self.toast(MISSING, ToastKind::Info, cx),
            SettingsEvent::Told(text) => self.toast(text.clone(), ToastKind::Info, cx),
            SettingsEvent::Failed(text) => self.toast(text.clone(), ToastKind::Error, cx),
        }
    }

    /// Ask for another folder for downloads. The answer counts even when the settings closed meanwhile.
    fn pick_downloads(&mut self, cx: &mut Context<Self>) {
        if self.picking_folder {
            return;
        }
        self.picking_folder = true;
        let (account, epoch) = (self.account(cx).map(str::to_owned), account_epoch());
        let picked =
            cx.background_spawn(async { pick_native_folder_dialog_result("Chọn thư mục lưu file tải về") });
        cx.spawn(async move |shell, cx| {
            let picked = picked.await;
            let _ = shell.update(cx, |shell, cx| {
                shell.picking_folder = false;
                if shell.account(cx) != account.as_deref() || account_epoch() != epoch {
                    return;
                }
                match picked {
                    FolderPick::Picked(dir) => {
                        let dir = dir.display().to_string();
                        shell.toast(format!("Đã đổi thư mục lưu file: {dir}"), ToastKind::Info, cx);
                        shell.settings.update(cx, |settings, cx| {
                            settings.download_dir = dir;
                            settings.save();
                            cx.notify();
                        });
                    }
                    FolderPick::LaunchFailed(error) => shell.toast(format!("⚠️ {error}"), ToastKind::Warning, cx),
                    FolderPick::Cancelled => {}
                }
            });
        })
        .detach();
    }

    /// Draw everything in the colors, typeface, size and speed now set.
    fn follow_look(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.apply_theme(window.appearance(), cx);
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

    fn close_overlay(&mut self, overlay: Overlay, window: &mut Window, cx: &mut Context<Self>) {
        let held_focus = match overlay {
            Overlay::QuickSwitch => self.quick_switch.take().is_some(),
            Overlay::HiddenPin => self.hidden_pin.take().is_some(),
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
            self.focus.focus(window, cx);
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
        let mut copied = false;
        self.on_workspace(cx, |workspace, cx| copied = workspace.copy_selected_text(window, cx));
        if !copied {
            cx.propagate();
        }
    }

    fn search_chat(&mut self, _: &SearchChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_switch.is_none() && self.hidden_pin.is_none() && self.settings_window.is_none() {
            self.on_workspace(cx, |workspace, cx| workspace.toggle_chat_search(window, cx));
        }
    }

    /// Change the main screen when no dialog is open above it.
    fn on_page(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        if self.overlays.is_empty() {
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
            return;
        }
        self.on_workspace(cx, |workspace, cx| workspace.deselect_text(cx));
        if let Some(top) = self.overlays.top() {
            cx.stop_propagation();
            self.close_overlay(top, window, cx);
        } else {
            self.on_workspace(cx, |workspace, cx| {
                if workspace.escape_composer(cx)
                    || workspace.clear_search(window, cx)
                    || workspace.close_chat_search(cx)
                {
                    cx.stop_propagation();
                }
            });
        }
    }

    /// Each screen adds its overlays when it moves here from egui.
    fn overlay(&self, overlay: Overlay, cx: &Context<Self>) -> Option<AnyElement> {
        let close = cx.listener(move |shell, _, _, cx| {
            shell.overlays.close(overlay);
            cx.notify();
        });
        match overlay {
            Overlay::ShortcutSheet => {
                let sheet =
                    FloatingWindow::new("shortcut-sheet", CHEAT_SHEET_TITLE, shortcut_sheet::content(cx), close);
                Some(sheet.into_any_element())
            }
            Overlay::QuickSwitch => self.quick_switch.clone().map(IntoElement::into_any_element),
            Overlay::Settings => self.settings_window.clone().map(IntoElement::into_any_element),
            Overlay::HiddenPin => self.hidden_pin.clone().map(IntoElement::into_any_element),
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

    fn toggle_theme(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.settings.update(cx, |settings, _| {
            let dark = is_dark(settings, window.appearance());
            settings.theme_mode = if dark { "light" } else { "dark" }.to_owned();
            settings.save();
        });
        self.apply_theme(window.appearance(), cx);
    }

    fn apply_theme(&self, system: WindowAppearance, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx);
        let palette = settings.palette(is_dark(settings, system)).convert();
        theme::apply(palette, cx);
    }

    fn step(&self, direction: Direction, unread_only: bool, cx: &mut Context<Self>) {
        if self.quick_switch.is_none() && self.hidden_pin.is_none() && self.settings_window.is_none() {
            self.on_workspace(cx, |workspace, cx| workspace.step(direction, unread_only, cx));
        }
    }

    fn open_page(&mut self, OpenPage(page): &OpenPage, _: &mut Window, cx: &mut Context<Self>) {
        if self.overlays.is_empty() {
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

/// How long a new toast takes to appear; `None` without animations.
fn toast_slide(settings: &AppSettings) -> Option<Duration> {
    animation_speed(settings).map(|speed| Duration::from_secs_f32((TOAST_SLIDE / speed).max(TOAST_SLIDE_MIN)))
}

/// Tell the lock that somebody uses the mouse, wherever in the window.
fn watch_pointer(lock: Entity<LockView>) -> impl IntoElement {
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

fn apply_theme(settings: &AppSettings, system: WindowAppearance, cx: &mut App) {
    theme::apply(settings.palette(is_dark(settings, system)).convert(), cx);
}

/// Whether the stored theme choice means the dark palette.
pub(super) fn is_dark(settings: &AppSettings, system: WindowAppearance) -> bool {
    match settings.theme_mode.as_str() {
        "light" => false,
        "system" => matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark),
        _ => true,
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.is_locked(cx);
        let signed_in = self.login.is_none() && self.workspace.is_some();
        self.toasts.update(cx, |toasts, _| toasts.signed_in = signed_in);
        let screen = match &self.login {
            _ if locked => self.lock.clone().into_any_element(),
            Some(login) => login.clone().into_any_element(),
            None => self.workspace.clone().map_or_else(|| Empty.into_any_element(), IntoElement::into_any_element),
        };
        let lock_button = (!locked && (self.workspace.is_some() || self.has_accounts)).then(|| {
            let click: ClickHandler = Rc::new(cx.listener(|shell, _, window, cx| shell.lock_clicked(window, cx)));
            (self.lock.read(cx).model().config.enabled, click)
        });
        let close_to_tray = self.settings.read(cx).close_to_tray;
        let account = self.workspace.as_ref().filter(|_| !locked).map(|w| w.read(cx).account().name.clone());
        let bar = TitleBar {
            account,
            to_tray: main_window::hides_to_tray(close_to_tray, cx),
            on_theme: Rc::new(cx.listener(|shell, _, window, cx| shell.toggle_theme(window, cx))),
            lock: lock_button,
            on_history: (!locked && self.has_history()).then(|| {
                let show: ClickHandler = Rc::new(cx.listener(|shell, _, window, cx| shell.show_history(window, cx)));
                show
            }),
            on_close: Rc::new(cx.listener(|shell, _, window, cx| {
                let close_to_tray = shell.lock_before_hiding(window, cx);
                main_window::close(close_to_tray, window, cx);
            })),
        };
        let overlays = self.overlays.order().iter().filter_map(|overlay| self.overlay(*overlay, cx));
        div()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::toggle_shortcut_sheet))
            .on_action(cx.listener(Self::show_privacy))
            .on_action(cx.listener(Self::toggle_quick_switch))
            .on_action(cx.listener(Self::on_lock))
            .on_action(cx.listener(|shell, _: &PreviousThread, _, cx| shell.step(Direction::Prev, false, cx)))
            .on_action(cx.listener(|shell, _: &NextThread, _, cx| shell.step(Direction::Next, false, cx)))
            .on_action(cx.listener(|shell, _: &PreviousUnread, _, cx| shell.step(Direction::Prev, true, cx)))
            .on_action(cx.listener(|shell, _: &NextUnread, _, cx| shell.step(Direction::Next, true, cx)))
            .on_action(cx.listener(Self::copy_selection))
            .on_action(cx.listener(Self::search_chat))
            .on_action(cx.listener(|shell, _: &PasteFiles, _, cx| {
                shell.on_page(cx, |page, cx| page.paste_files(PastedBy::Page, cx))
            }))
            .on_action(cx.listener(|shell, _: &TakeScreenshot, _, cx| shell.on_page(cx, Workspace::take_screenshot)))
            .on_action(cx.listener(Self::open_page))
            .capture_key_down(cx.listener(|shell, _, _, cx| shell.lock.update(cx, |lock, cx| lock.note_activity(cx))))
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette(cx).bg_app)
            .child(scrolling::follow(self.scrolling.clone()))
            .child(bar)
            .child(div().flex_1().min_h_0().child(screen))
            .children(overlays)
            .when(!locked, |el| el.child(self.toasts.clone()))
            .child(watch_pointer(self.lock.clone()))
    }
}
