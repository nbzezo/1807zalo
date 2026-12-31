//! The small window in the corner of the screen for a new message. What it tells and what waits
//! behind it is decided in [`crate::ui_core::popup_state`]; it is drawn in `corner_popup_card`.

use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Context, DisplayId, Entity, EventEmitter, Pixels, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowId, WindowKind, WindowOptions,
};
use gpui_component::Root;

use super::corner_popup_card::{popup_bounds, CornerCard};
use super::lock::LockView;
use super::workspace::Workspace;
use crate::app_core::model::corner_popup::QuickReply;
use crate::app_core::model::inbox::is_hidden_locked;
use crate::app_core::settings::{format_simple_tray_notification, AppSettings, TrayBubbleMode};
use crate::app_lock::popup_allows_interaction;
use crate::gpui_ui::main_window;
use crate::ui_core::a11y::new_message_announcement;
use crate::ui_core::corner_popup::{lasts_ms, CardAction, WINDOW_TITLE};
use crate::ui_core::popup_state::{collapsed_preview, next_after_close, put_away, return_kept, IncomingPopupState};

/// What the main window has to do for the popup.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    /// Come to the front with this conversation; without an id only come to the front.
    Open(Option<String>),
    Reply(QuickReply),
}

/// The screen the popup goes to.
#[derive(Clone, Copy)]
pub(super) struct Screen {
    id: DisplayId,
    /// The part that nothing covers for good.
    pub free: Bounds<Pixels>,
    /// Pixels of the device in one of its own.
    pub scale: f32,
}

pub struct CornerPopup {
    pub(super) settings: Entity<AppSettings>,
    lock: Entity<LockView>,
    /// Knows what is still unread and what is hidden, while somebody is signed in.
    workspace: Option<WeakEntity<Workspace>>,
    /// The window whose screen the popup goes to.
    main: AnyWindowHandle,
    shown: Option<IncomingPopupState>,
    /// An unfinished reply while the app is locked or in the tray.
    kept: Option<IncomingPopupState>,
    /// When what is shown came, and since when nobody touches it.
    untouched: Option<(Instant, Instant)>,
    /// The pointer rests on the window.
    hovered: bool,
    window: Option<AnyWindowHandle>,
    /// One is being opened or closed.
    turning: bool,
    /// Whether this desktop shows the popup. Elsewhere the notices of the system take its place.
    enabled: bool,
}

/// The user asked for this in the popup.
impl EventEmitter<CardAction> for CornerPopup {}

impl CornerPopup {
    pub fn new(settings: Entity<AppSettings>, lock: Entity<LockView>, main: AnyWindowHandle) -> Self {
        Self {
            settings,
            lock,
            workspace: None,
            main,
            shown: None,
            kept: None,
            untouched: None,
            hovered: false,
            window: None,
            turning: false,
            enabled: cfg!(windows),
        }
    }

    /// Show the popup on this desktop too, for tests.
    pub fn enable(&mut self) {
        self.enabled = true;
    }

    /// The account on screen is another one now, or none: what was told about the last one goes.
    pub fn follow_account(&mut self, workspace: Option<WeakEntity<Workspace>>, cx: &mut Context<Self>) {
        self.workspace = workspace;
        self.kept = None;
        self.clear(cx);
    }

    pub fn popup(&self) -> Option<&IncomingPopupState> {
        self.shown.as_ref()
    }

    /// What a screen reader says about the newest message, masked like the popup.
    pub fn announcement(&self, cx: &App) -> String {
        let Some(shown) = &self.shown else { return String::new() };
        let waiting = shown.waiting.as_deref().filter(|waiting| waiting.arrived_at > shown.arrived_at);
        let newest = waiting.unwrap_or(shown);
        let from = if newest.sender.is_empty() {
            newest.title.clone()
        } else {
            format!("{} · {}", newest.sender, newest.title)
        };
        new_message_announcement(&from, &collapsed_preview(&newest.text).0, self.is_masked(cx))
    }

    /// The window of the popup, for tests.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window
    }

    pub(super) fn popup_mut(&mut self) -> Option<&mut IncomingPopupState> {
        self.shown.as_mut()
    }

    /// Take what is shown to put something new in its place, see [`Self::show`].
    pub(super) fn take(&mut self) -> Option<IncomingPopupState> {
        self.shown.take()
    }

    pub fn show(&mut self, popup: Option<IncomingPopupState>, cx: &mut Context<Self>) {
        self.shown = popup;
        self.follow(cx);
    }

    /// Tell something as the settings say, unless notices are off or the tray icon tells it.
    pub fn tell(&mut self, tell: impl FnOnce(&mut Option<IncomingPopupState>, &AppSettings), cx: &mut Context<Self>) {
        if !self.may_show(cx) {
            return self.clear(cx);
        }
        tell(&mut self.shown, self.settings.read(cx));
        self.follow(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_some() {
            self.show(None, cx);
        }
    }

    /// Its conversation was read on another device. An answer being typed stays.
    pub fn was_read(&mut self, thread_id: &str, cx: &mut Context<Self>) {
        let is_done = |popup: &IncomingPopupState| popup.thread_id == thread_id && !popup.is_held();
        if let Some(read) = self.shown.take_if(|popup| is_done(popup)) {
            self.show(next_after_close(read, false, |id| id != thread_id), cx);
        }
    }

    /// The app is being locked or goes to the tray: nothing stays on screen, but an unfinished reply
    /// comes back later.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        put_away(&mut self.shown, &mut self.kept);
        self.follow(cx);
    }

    /// The app was unlocked or its window came back. Does nothing while the other is still to come.
    pub fn bring_back(&mut self, cx: &mut Context<Self>) {
        if self.kept.is_some() && self.is_interactive(cx) && !main_window::is_parked(cx) {
            return_kept(&mut self.shown, &mut self.kept);
            self.follow(cx);
        }
    }

    /// Somebody types or clicks in the popup, so the app is not idle.
    pub(super) fn note_activity(&self, cx: &mut App) {
        self.lock.update(cx, |lock, cx| lock.note_activity(cx));
    }

    fn may_show(&self, cx: &App) -> bool {
        let settings = self.settings.read(cx);
        self.enabled
            && settings.enable_notifications
            && settings.tray_bubble_mode != TrayBubbleMode::Off
            && !main_window::is_parked(cx)
    }

    pub(super) fn is_simple(&self, cx: &App) -> bool {
        self.settings.read(cx).tray_bubble_mode == TrayBubbleMode::Simple
    }

    /// Whether the user can answer and open the conversation: not while the app is locked.
    pub(super) fn is_interactive(&self, cx: &App) -> bool {
        popup_allows_interaction(self.lock.read(cx).model().locked)
    }

    /// Whether neither names nor pictures may be shown.
    pub(super) fn is_masked(&self, cx: &App) -> bool {
        self.lock.read(cx).model().masks_notifications()
    }

    /// What the popup that only counts says.
    pub fn count_text(&self, cx: &App) -> String {
        let unread = self.workspace(cx).map_or(0, Workspace::unread);
        let told = self.shown.as_ref().map_or(0, |popup| popup.unread_total);
        format_simple_tray_notification(unread.max(told))
    }

    fn workspace<'a>(&self, cx: &'a App) -> Option<&'a Workspace> {
        Some(self.workspace.as_ref()?.upgrade()?.read(cx))
    }

    /// Whether the user types in the popup or reads all of it, so that it stays.
    fn is_held(&self, cx: &App) -> bool {
        !self.is_simple(cx) && self.shown.as_ref().is_some_and(IncomingPopupState::is_held)
    }

    /// Part of the time that is left before the popup closes by itself, unless it stays.
    pub(super) fn remaining(&self, cx: &App) -> Option<f32> {
        if self.is_held(cx) {
            return None;
        }
        if self.hovered {
            return Some(1.0);
        }
        let (_, since) = self.untouched?;
        let past = cx.background_executor().now().saturating_duration_since(since);
        Some((1.0 - past.as_secs_f32() / self.lasts(cx).as_secs_f32()).max(0.0))
    }

    fn lasts(&self, cx: &App) -> Duration {
        Duration::from_millis(lasts_ms(self.is_simple(cx)))
    }

    /// Called again and again while the window is open. It must not be called while the main
    /// screen is being changed.
    pub(super) fn look(&mut self, hovered: bool, cx: &mut Context<Self>) {
        self.hovered = hovered;
        self.conceal(cx);
        if !self.may_show(cx) {
            return self.clear(cx);
        }
        let now = cx.background_executor().now();
        let stays = hovered || self.is_held(cx);
        let Some((_, since)) = &mut self.untouched else { return };
        if stays {
            *since = now;
        }
        let past = now.saturating_duration_since(*since);
        if past >= self.lasts(cx) {
            self.close(false, cx);
        } else {
            cx.notify();
        }
    }

    /// A conversation that was hidden meanwhile is no longer named.
    fn conceal(&mut self, cx: &App) {
        let Some(workspace) = self.workspace.as_ref().and_then(WeakEntity::upgrade) else { return };
        if let Some(popup) = &mut self.shown {
            popup.conceal_if(|id| workspace.read(cx).is_locked_away(id, cx));
        }
    }

    /// Close the popup and show what waits behind it, if that is still news.
    fn close(&mut self, dismissed: bool, cx: &mut Context<Self>) {
        let Some(closed) = self.shown.take() else { return };
        let workspace = self.workspace(cx);
        let next = next_after_close(closed, dismissed, |id| workspace.is_some_and(|view| view.has_unread(id)));
        self.show(next, cx);
    }

    /// Do what was asked for in the popup. Returns what is left for the main window.
    pub fn act(&mut self, action: CardAction, cx: &mut Context<Self>) -> Option<Asked> {
        if action != CardAction::Dismiss && !self.is_interactive(cx) {
            return None;
        }
        let popup = self.shown.as_mut()?;
        match action {
            CardAction::Dismiss => {
                let dismissed = !self.is_simple(cx);
                self.close(dismissed, cx);
                None
            }
            CardAction::ToggleExpanded => {
                popup.expanded = !popup.expanded;
                cx.notify();
                None
            }
            CardAction::ShowWaiting => {
                popup.show_waiting();
                self.follow(cx);
                None
            }
            CardAction::Send => {
                let reply = popup.can_send().then(|| QuickReply::of(popup))?;
                self.close(false, cx);
                Some(Asked::Reply(reply))
            }
            CardAction::Open => {
                popup.waiting.take_if(|next| next.thread_id == popup.thread_id);
                let id = popup.can_reply().then(|| popup.thread_id.clone());
                self.close(false, cx);
                Some(Asked::Open(id))
            }
        }
    }

    /// Open the window for what is shown, or close it when there is nothing.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if !self.may_show(cx) {
            self.shown = None;
        }
        let came = self.shown.as_ref().map(|popup| popup.arrived_at);
        if self.untouched.map(|(of, _)| of) != came {
            self.untouched = came.map(|came| (came, cx.background_executor().now()));
        }
        if self.turning || came.is_some() == self.window.is_some() {
            return;
        }
        self.turning = true;
        self.hovered = false;
        let popup = cx.weak_entity();
        let before = self.window.take();
        cx.defer(move |cx| {
            if let Some(window) = before {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                let _ = popup.update(cx, |view, cx| view.turned(None, cx));
            } else {
                open_window(popup, cx);
            }
        });
    }

    fn turned(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) {
        self.window = window;
        self.turning = false;
        self.follow(cx);
    }

    /// The screen of the main window.
    pub(super) fn screen(main: AnyWindowHandle, cx: &mut App) -> Option<Screen> {
        let seen = main.update(cx, |_, window, cx| (window.display(cx), window.scale_factor()));
        let (display, scale) = seen.ok()?;
        let display = display.or_else(|| cx.primary_display())?;
        Some(Screen { id: display.id(), free: display.visible_bounds(), scale })
    }

    /// The window went away without being asked to: what it told goes with it.
    pub(super) fn window_gone(&mut self, id: WindowId, cx: &mut Context<Self>) {
        if self.window.take_if(|window| window.window_id() == id).is_some() {
            self.show(None, cx);
        }
    }

    pub(super) fn lock(&self) -> &Entity<LockView> {
        &self.lock
    }

    pub(super) fn main(&self) -> AnyWindowHandle {
        self.main
    }
}

fn open_window(popup: WeakEntity<CornerPopup>, cx: &mut App) {
    let Some(shown) = popup.upgrade() else { return };
    let main = shown.read(cx).main;
    let screen = CornerPopup::screen(main, cx);
    let bounds = screen.and_then(|screen| popup_bounds(shown.read(cx), screen.free, cx));
    let background =
        if cfg!(windows) { WindowBackgroundAppearance::Opaque } else { WindowBackgroundAppearance::Transparent };
    let options = WindowOptions {
        window_bounds: bounds.map(WindowBounds::Windowed),
        display_id: screen.map(|screen| screen.id),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_decorations: Some(WindowDecorations::Client),
        window_background: background,
        ..WindowOptions::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(WINDOW_TITLE);
        main_window::round_corners(window, cx);
        let closed = shown.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let closed = closed.clone();
            cx.spawn(async move |cx| closed.update(cx, |_, cx| cx.emit(CardAction::Dismiss))).detach();
            false
        });
        let card = cx.new(|cx| CornerCard::new(shown, window, cx));
        cx.new(|cx| Root::new(card, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = match opened.await {
            Ok(window) => Some(AnyWindowHandle::from(window)),
            Err(error) => {
                crate::logger::log_error("gpui::corner_popup", &format!("{error:#}"));
                None
            }
        };
        let taken = popup.update(cx, |view, cx| {
            if window.is_none() {
                view.shown = None;
            }
            view.turned(window, cx);
        });
        if let (Err(_), Some(window)) = (taken, window) {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    })
    .detach();
}

impl Workspace {
    /// Whether the conversation is hidden and its PIN was not given.
    fn is_locked_away(&self, id: &str, cx: &App) -> bool {
        let marked = self.thread(id).is_some_and(|thread| thread.presentation.hidden);
        is_hidden_locked(self.settings.read(cx), &self.unlocked, id, marked)
    }

    fn has_unread(&self, id: &str) -> bool {
        self.data.unread_counts.get(id).is_some_and(|count| *count > 0)
    }

    /// Send an answer that was typed in the popup. Its conversation was read there.
    pub fn quick_reply(&mut self, reply: QuickReply, window: &mut Window, cx: &mut Context<Self>) {
        let id = reply.thread_id.clone();
        let message = reply.message();
        self.announce_sent(&message.thread_id, &message.echo(), cx);
        let origin = self.stamp();
        self.data.send_quick_reply(message, origin);
        self.report_seen(&id, cx);
        self.take_back_mark(&id);
        self.show_unread(window, cx);
        self.refresh(cx);
    }
}
