//! The small window in the corner of the screen for a note or task that is due. Which one is
//! shown and for how long is decided in [`crate::app_core::model::note_reminders`].

use std::time::Duration;

use gpui::{
    div, point, size, AnyWindowHandle, App, AppContext, Bounds, ClickEvent, Context, Div, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Pixels, Render, Stateful, StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity,
    Window, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
};
use gpui_component::Root;

use super::notes_page::now_ms;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::account_epoch;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::note_reminders::ReminderPopup;
use crate::app_core::model::shared_due::{self, SharedDue};
use crate::app_core::model::withheld::PIN_FIRST;
use crate::app_core::settings::TrayBubbleMode;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::gpui_ui::components::button::{Button, TextButton};
use crate::gpui_ui::main_window;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt, pt_px};
use crate::note_reminder_work::{ReminderJob, ReminderReply, ReminderRequest};
use crate::note_reminders::{NoteReminderClaim, ReminderTarget};
use crate::ui_core::note_editor::reminder_due_line;
use crate::ui_core::task_board::Snooze;
use crate::ui_core::type_scale::TextRole;

const TITLE: &str = "1807zalo — Nhắc lịch";
/// Size of the window, and how far its corner is from that of the screen.
const SIZE: (f32, f32) = (376.0, 204.0);
const FROM_CORNER: (f32, f32) = (390.0, 210.0);
/// How often the window looks whether its time is over.
const CLOCK: Duration = Duration::from_millis(250);

/// The window and what of the reminder the page keeps besides the model.
#[derive(Default)]
pub(super) struct ReminderSeat {
    window: Option<AnyWindowHandle>,
    /// One is being opened or closed.
    turning: bool,
    /// The app is locked: nothing about notes is shown.
    pub locked: bool,
}

fn finish_first(open: &str) -> String {
    format!("Bản nháp được giữ lại. Hãy lưu hoặc hoàn tất nội dung đang thêm, rồi bấm {open} để thử lại.")
}

impl Workspace {
    pub(super) fn may_remind(&self, cx: &App) -> bool {
        let settings = self.settings.read(cx);
        !self.notes.seat.locked
            && !self.switching
            && !self.stored_only
            && settings.enable_notifications
            && settings.tray_bubble_mode != TrayBubbleMode::Off
    }

    fn is_current_reminder(&self, request: &ReminderRequest) -> bool {
        request.matches(&self.account.uin, account_epoch(), !self.stored_only, self.switching)
    }

    fn ask_reminder_job(&self, request: ReminderRequest, job: ReminderJob) -> bool {
        self.is_current_reminder(&request)
            && WORKER_TX.get().is_some_and(|tx| tx.send(WorkerCmd::NoteReminder { request, job }).is_ok())
    }

    /// Whether the reminder on screen is about something of a hidden conversation.
    fn reminds_of_hidden(&self, cx: &App) -> bool {
        self.notes.data.reminders.popup_is_from(&self.locked_threads(cx))
    }

    /// Take an answer about reminders, or the beat of the worker. Gives back what is neither.
    pub(super) fn reminder_event(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<GuiEvent> {
        match event {
            GuiEvent::NoteReminderTick { account, epoch } => {
                if account == self.account.uin && epoch == account_epoch() {
                    self.reminder_tick(cx);
                }
            }
            GuiEvent::NoteReminder { request, job, result } => {
                if self.is_current_reminder(&request) && !self.notes.seat.locked {
                    self.reminder_answered(&request, &job, result, cx);
                }
            }
            event => return Some(event),
        }
        self.follow_reminder(cx);
        None
    }

    fn reminder_tick(&mut self, cx: &mut Context<Self>) {
        self.withhold_hidden_items(cx);
        let (may, time) = (self.may_remind(cx), self.notes.time(cx));
        let reminders = &mut self.notes.data.reminders;
        reminders.suspend(!may);
        if !may {
            return self.hush_shared();
        }
        self.desk.due.wake(now_ms(), time);
        let (account, epoch) = (self.account.uin.clone(), account_epoch());
        reminders.wake_snoozed(&account, epoch, now_ms(), time);
        // Only Windows shows notes and tasks that are due.
        if cfg!(windows) {
            if let Some(request) = reminders.poll(&account, epoch) {
                self.notes.data.reminders.work.polling = self.ask_reminder_job(request, ReminderJob::Poll);
            }
        }
    }

    fn reminder_answered(
        &mut self,
        request: &ReminderRequest,
        job: &ReminderJob,
        result: Result<ReminderReply, String>,
        cx: &mut Context<Self>,
    ) {
        let (may, time) = (self.may_remind(cx), self.notes.time(cx));
        let reminders = &mut self.notes.data.reminders;
        reminders.answered(job, time);
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => {
                reminders.error = error;
                return;
            }
        };
        let is_open = matches!(job, ReminderJob::Open(_) | ReminderJob::OpenTask(_));
        if is_open || reminders.work.activation(request).is_none() {
            reminders.error.clear();
        }
        match reply {
            ReminderReply::Pending(pending) => {
                for claim in self.notes.data.reminders_came(request, pending, may, time) {
                    self.acknowledge_reminder(request.clone(), &claim);
                }
            }
            ReminderReply::Acknowledged(claim, _) => self.notes.data.reminder_acknowledged(&claim),
            ReminderReply::Opened(Some(note)) => {
                if !self.notes.data.reminders.waits_for(request, ReminderTarget::Note, note.id) {
                    return;
                }
                if self.notes.data.board.is_hidden(&note) || self.reminds_of_hidden(cx) {
                    self.notes.data.reminders.error = PIN_FIRST.into();
                    return;
                }
                if self.notes.data.editor.picking.is_some() || self.notes.viewed.is_some() {
                    self.notes.data.reminders.error =
                        "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở ghi chú để thử lại.".into();
                    return;
                }
                self.notes.data.reminder_opened();
                self.notes.chooser = None;
                if self.notes.data.editor.holds(&self.account.uin, note.id) {
                    self.notes.data.editor.open = true;
                    self.show_notes_page(cx);
                } else {
                    self.edit_note(note, Some(Box::new(Self::show_notes_page)), cx);
                }
            }
            ReminderReply::OpenedTask(Some(task)) => {
                if !self.notes.data.reminders.waits_for(request, ReminderTarget::Task, task.id) {
                    return;
                }
                if self.tasks.data.is_hidden(&task) || self.reminds_of_hidden(cx) {
                    self.notes.data.reminders.error = PIN_FIRST.into();
                    return;
                }
                if self.notes.data.editor.picking.is_some()
                    || self.notes.viewed.is_some()
                    || self.is_choosing_task_file()
                {
                    self.notes.data.reminders.error =
                        "Hãy hoàn tất thao tác tệp hoặc đóng ảnh rồi bấm Mở công việc để thử lại.".into();
                    return;
                }
                if !self.open_reminded_task(task, cx) {
                    self.notes.data.reminders.error = finish_first("Mở công việc");
                    return;
                }
                self.notes.data.reminder_opened();
                self.notes.chooser = None;
            }
            ReminderReply::OpenedTask(None) => {
                self.notes.data.reminders.finish();
                cx.emit(WorkspaceEvent::Told("Công việc không còn khả dụng.".to_owned()));
            }
            ReminderReply::Opened(None) => {
                self.notes.data.reminders.finish();
                let told = "Ghi chú không còn khả dụng hoặc đã vào thùng rác.";
                cx.emit(WorkspaceEvent::Told(told.to_owned()));
            }
        }
        cx.notify();
    }

    fn acknowledge_reminder(&mut self, request: ReminderRequest, claim: &NoteReminderClaim) {
        if self.notes.data.reminders.work.begin_ack(claim)
            && !self.ask_reminder_job(request, ReminderJob::Acknowledge(claim.clone()))
        {
            self.notes.data.reminders.work.finish_ack(claim);
        }
    }

    /// The window drew the reminder: it counts as shown now.
    fn reminder_drawn(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = &self.notes.data.reminders.popup else { return };
        let (request, claim) = (popup.request.clone(), popup.preview.claim.clone());
        if self.notes.data.reminders.work.needs_display(&claim) {
            self.notes.data.reminders.work.displayed(&claim);
            self.acknowledge_reminder(request, &claim);
            if self.settings.read(cx).play_notification_sound {
                main_window::chime(cx);
            }
        }
    }

    /// "Mở ghi chú" or "Mở công việc".
    pub fn open_reminded(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.notes.data.reminders.popup.as_mut() else { return };
        let (open, claim, job) = (popup.open_label(), popup.preview.claim.clone(), popup.open_job());
        let work = &mut self.notes.data.reminders.work;
        if work.opening || !work.begin_activation(&popup.request, &claim) {
            return;
        }
        popup.preview.title = format!("{open} đã nhắc");
        popup.preview.body.clear();
        self.notes.data.reminders.error = finish_first(open);
        let ask = move |view: &mut Self, cx: &mut Context<Self>| {
            let request = view.notes.data.reminders.work.request(&view.account.uin, account_epoch());
            if let Some(popup) = view.notes.data.reminders.popup.as_mut() {
                popup.request = request.clone();
            }
            let sent = view.ask_reminder_job(request, job);
            let reminders = &mut view.notes.data.reminders;
            reminders.work.opening = sent;
            reminders.error = if sent {
                String::new()
            } else {
                format!("Chưa gửi được yêu cầu. Bấm {open} để thử lại.")
            };
            cx.notify();
        };
        self.after_saving_note(Box::new(ask), cx);
        main_window::come_forward(cx);
        cx.notify();
    }

    fn snooze_reminder(&mut self, choice: Snooze, cx: &mut Context<Self>) {
        if let Some(popup) = self.notes.data.reminders.popup.take() {
            let told = self.notes.data.reminders.snooze(&popup, choice, chrono::Local::now().naive_local());
            cx.emit(WorkspaceEvent::Told(told));
        }
        self.follow_reminder(cx);
    }

    /// Let go of the reminders of conversations when their window is off. Behind the lock they
    /// wait: Zalo tells of each only once.
    fn hush_shared(&mut self) {
        if !self.notes.seat.locked {
            self.desk.due.silence();
        }
    }

    /// Close what the window shows.
    fn close_corner(&mut self, cx: &mut Context<Self>) {
        if self.notes.data.reminders.popup.is_some() {
            self.close_reminder(cx);
        } else {
            self.close_due(cx);
        }
    }

    fn close_reminder(&mut self, cx: &mut Context<Self>) {
        self.notes.data.reminders.close();
        self.follow_reminder(cx);
    }

    /// The time of the reminder may be over. `held`: the pointer rests on its window.
    fn look_at_reminder(&mut self, held: bool, cx: &mut Context<Self>) {
        let (time, may) = (self.notes.time(cx), self.may_remind(cx));
        let reminders = &mut self.notes.data.reminders;
        if let Some(popup) = reminders.popup.as_mut().filter(|_| held) {
            popup.shown_at = time;
        }
        let is_over = |popup: &ReminderPopup| !may || reminders.is_over(popup, time);
        if reminders.popup.as_ref().is_some_and(is_over) {
            reminders.popup = None;
        }
        // The one of a conversation waits behind a note or a task.
        let is_behind = self.notes.data.reminders.popup.is_some();
        if let Some(popup) = self.desk.due.popup.as_mut().filter(|_| held || is_behind) {
            popup.shown_at = time;
        }
        if !may {
            self.hush_shared();
        } else if self.desk.due.is_over(time) {
            self.desk.due.close(time);
        }
        self.follow_reminder(cx);
    }

    /// Open the window for a reminder, or close it when there is none.
    pub(super) fn follow_reminder(&mut self, cx: &mut Context<Self>) {
        let time = self.notes.time(cx);
        if self.may_remind(cx) {
            self.notes.data.reminders.restore_popup(&self.account.uin, account_epoch(), time);
        }
        // A new message goes first; the reminder has its whole time once that window is gone.
        let covered = self.corner.read(cx).popup().is_some();
        let waits = covered || self.notes.seat.window.is_none();
        if let Some(popup) = self.notes.data.reminders.popup.as_mut().filter(|_| waits) {
            popup.shown_at = time;
        }
        if let Some(popup) = self.desk.due.popup.as_mut().filter(|_| waits) {
            popup.shown_at = time;
        }
        let is_due = self.notes.data.reminders.popup.is_some() || self.desk.due.popup.is_some();
        let wanted = is_due && self.may_remind(cx) && !covered;
        if self.notes.seat.turning || wanted == self.notes.seat.window.is_some() {
            return;
        }
        self.notes.seat.turning = true;
        let page = cx.weak_entity();
        let before = self.notes.seat.window.take();
        cx.defer(move |cx| {
            if let Some(window) = before {
                let _ = window.update(cx, |_, window, _| window.remove_window());
                let _ = page.update(cx, |view, cx| view.reminder_turned(None, cx));
            } else {
                open_window(page, cx);
            }
        });
    }

    fn reminder_turned(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) {
        self.notes.seat.window = window;
        self.notes.seat.turning = false;
        self.follow_reminder(cx);
    }

    /// The window of the reminder that is shown, for tests.
    pub fn reminder_window(&self) -> Option<AnyWindowHandle> {
        self.notes.seat.window
    }
}

/// Where the window goes: the lower right corner of the main screen.
fn corner(cx: &App) -> Option<Bounds<Pixels>> {
    let screen = cx.primary_display()?.visible_bounds();
    let from = |length: f32| gpui::px(length);
    let place = point(screen.right() - from(FROM_CORNER.0), screen.bottom() - from(FROM_CORNER.1));
    let place = point(place.x.max(screen.left()), place.y.max(screen.top()));
    Some(Bounds { origin: place, size: size(from(SIZE.0), from(SIZE.1)) })
}

fn open_window(page: WeakEntity<Workspace>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: corner(cx).map(WindowBounds::Windowed),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_decorations: Some(WindowDecorations::Client),
        ..WindowOptions::default()
    };
    let shown = page.clone();
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(TITLE);
        let closed = shown.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let closed = closed.clone();
            cx.spawn(async move |cx| closed.update(cx, |view, cx| view.close_corner(cx))).detach();
            false
        });
        let card = cx.new(|cx| ReminderCard::new(shown, window, cx));
        cx.new(|cx| Root::new(card, window, cx))
    });
    cx.spawn(async move |cx| {
        let window = match opened.await {
            Ok(window) => Some(AnyWindowHandle::from(window)),
            Err(error) => {
                crate::logger::log_error("gpui::reminder_window", &format!("{error:#}"));
                None
            }
        };
        let taken = page.update(cx, |view, cx| {
            if window.is_none() {
                view.notes.data.reminders.close();
                view.desk.due.silence();
            }
            view.reminder_turned(window, cx);
        });
        if let (Err(_), Some(window)) = (taken, window) {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    })
    .detach();
}

/// What the small window shows.
struct ReminderCard {
    page: WeakEntity<Workspace>,
    focus: FocusHandle,
    _clock: Task<()>,
    _changed: Option<Subscription>,
}

impl ReminderCard {
    fn new(page: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let changed = page.upgrade().map(|page| cx.observe(&page, |_, _, cx| cx.notify()));
        let shown = page.clone();
        let clock = cx.spawn_in(window, async move |_, cx| loop {
            cx.background_executor().timer(CLOCK).await;
            let look = cx.update(|window, cx| {
                let held = window.is_window_hovered();
                let is_there = shown.update(cx, |view, cx| view.look_at_reminder(held, cx)).is_ok();
                if !is_there {
                    window.remove_window();
                }
                is_there
            });
            if !look.unwrap_or(false) {
                break;
            }
        });
        Self { page, focus: cx.focus_handle(), _clock: clock, _changed: changed }
    }

    fn on_page(
        &self,
        act: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
        let page = self.page.clone();
        move |_, _, cx| {
            let _ = page.update(cx, |view, cx| act(view, cx));
        }
    }
}

impl ReminderCard {
    /// Put the parts of a reminder into `card`.
    fn frame(
        &self,
        card: Div,
        heading: Div,
        lines: Vec<Div>,
        later: Div,
        buttons: Div,
        window: &mut Window,
    ) -> Stateful<Div> {
        let escape = self.page.clone();
        let text = div().id("reminder-text").flex().flex_col().gap(pt(6.0)).max_h(pt_px(72.0, window));
        card.id("note-reminder")
            .role(gpui::accesskit::Role::Alert)
            .aria_label(TITLE)
            .track_focus(&self.focus)
            .on_key_down(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = escape.update(cx, |view, cx| view.close_corner(cx));
                }
            })
            .child(heading)
            .child(text.overflow_y_scroll().children(lines))
            .child(div().flex_1())
            .child(later)
            .child(buttons.flex().flex_none().gap(pt(8.0)))
    }

    /// The reminder of a whole conversation.
    fn shared(
        &self,
        card: Div,
        due: &SharedDue,
        is_secret: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let pal = palette(cx);
        let line = |role, ink, text: String| div().w_full().role_text(role).text_color(ink).child(written(text));
        let now = chrono::Local::now().naive_local();
        let heading = line(TextRole::Label, pal.text_secondary, due.about(is_secret, now));
        let title = line(TextRole::Body, pal.text_primary, due.title(is_secret).to_owned());
        let later = Snooze::ALL.map(|(choice, name)| {
            TextButton::new(name, None, name).on_click(self.on_page(move |view, cx| view.snooze_due(choice, cx)))
        });
        let label = div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Để sau:");
        let later = div().flex().flex_none().items_center().gap(pt(12.0)).child(label).children(later);
        let open = Button::primary("due-open", shared_due::OPEN).on_click(self.on_page(Workspace::open_due));
        let close = Button::secondary("due-close", "Đóng").on_click(self.on_page(Workspace::close_due));
        self.frame(card, heading, vec![title], later, div().child(open).child(close), window)
    }
}

impl Render for ReminderCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = palette(cx);
        let card = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(pt(6.0))
            .p(pt(11.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .text_color(pal.text_primary);
        let Some(page) = self.page.upgrade() else { return card.into_any_element() };
        let (simple, view) = {
            let view = page.read(cx);
            (view.settings.read(cx).tray_bubble_mode == TrayBubbleMode::Simple, view)
        };
        let reminders = &view.notes.data.reminders;
        let Some(popup) = &reminders.popup else {
            let due = view.due_reminders().popup.as_ref().map(|popup| popup.due.clone());
            let is_secret = simple || view.due_is_secret(cx);
            return match due {
                Some(due) => self.shared(card, &due, is_secret, window, cx).into_any_element(),
                None => card.into_any_element(),
            };
        };
        let simple = simple || popup.is_from(view.notes.data.hidden_threads());
        let is_task = popup.is_task();
        let line = |role, ink, text: String| div().w_full().role_text(role).text_color(ink).child(written(text));
        let mut lines = Vec::new();
        if !reminders.error.is_empty() {
            lines.push(line(TextRole::Label, pal.danger_text, reminders.error.clone()));
        }
        if !simple || !is_task {
            lines.push(line(TextRole::Body, pal.text_primary, popup.title(simple).to_owned()));
        }
        let now = chrono::Local::now().naive_local();
        if let Some(due) = popup.preview.due_at_ms.and_then(|due| reminder_due_line(is_task, due, now)) {
            lines.push(line(TextRole::Label, pal.text_secondary, due));
        }
        if !simple && !popup.preview.body.trim().is_empty() {
            lines.push(line(TextRole::Label, pal.text_muted, popup.preview.body.clone()));
        }
        let opening = reminders.work.opening;
        let heading = line(TextRole::Label, pal.text_secondary, popup.heading().to_owned());
        let open = Button::primary("reminder-open", if opening { "Đang mở…" } else { popup.open_label() });
        let open = open.enabled(!opening).on_click(self.on_page(Workspace::open_reminded));
        let close = Button::secondary("reminder-close", "Đóng").on_click(self.on_page(Workspace::close_reminder));
        let later = Snooze::ALL.map(|(choice, name)| {
            let later = TextButton::new(name, None, name).enabled(!opening);
            later.on_click(self.on_page(move |view, cx| view.snooze_reminder(choice, cx)))
        });
        let label = div().role_text(TextRole::Label).text_color(pal.text_secondary).child("Để sau:");
        let later = div().flex().flex_none().items_center().gap(pt(12.0)).child(label).children(later);
        let page = self.page.clone();
        window.on_next_frame(move |_, cx| {
            let _ = page.update(cx, |view, cx| view.reminder_drawn(cx));
        });
        self.frame(card, heading, lines, later, div().child(open).child(close), window).into_any_element()
    }
}
