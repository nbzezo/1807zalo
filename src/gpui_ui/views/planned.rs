//! Messages to send later and reminders of messages: what the store and the worker say about them,
//! and what the user asks. [`super::schedule_window`] and [`super::reminder_windows`] draw them.

use std::sync::mpsc;

use gpui::{canvas, div, App, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use super::incoming::{Alert, Seat};
use super::message_ops::MessageAsk;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::AccountStamp;
use crate::account_reset::BEING_WIPED;
use crate::app_core::model::planned::{self, AfterWrite, Planned};
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::main_window;
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::login::unix_now;
use crate::scheduler::{format_schedule_time, take_scheduled_for_send_on, ScheduledMessage};
use crate::store::{db_path_for_account, MessageStore, ReminderItem};
use crate::store_reads::{self, StoreRead, StoreReadKind};
use crate::store_writes::{self, reminder_save_closes_picker, StoreWriteKind};
use crate::ui_core::schedule;
use crate::ui_core::toast::ToastKind;
use crate::ui_core::type_scale::TextRole;

/// Told when the login ended, which leaves nothing to send with.
const NO_LOGIN: &str = "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại để gửi tin.";
const NOTICE_WIDTH: f32 = 346.0;

#[derive(Default)]
pub struct PlannedWork {
    pub model: Planned,
    /// A change is on its way to the store.
    writing: bool,
    /// The window of scheduled messages is over this screen.
    pub(super) scheduling: bool,
    /// Time typed into it, which it still has when it opens again.
    pub(super) custom: String,
    /// Conversation and message the window asks a reminder for.
    picked: Option<(String, String)>,
}

impl Workspace {
    pub fn planned(&self) -> &PlannedWork {
        &self.planned
    }

    /// Run `work` on the writer of the store and hand what came of it to `done`.
    pub(super) fn on_store<T: Send + 'static>(
        &self,
        label: &'static str,
        work: impl FnOnce(&mut MessageStore) -> anyhow::Result<T> + Send + 'static,
        cx: &Context<Self>,
        done: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let (reply, answer) = mpsc::channel();
        let db = db_path_for_account(&self.account.uin);
        crate::store_jobs::shared().submit_with_reply(db, label, work, move |result| drop(reply.send(result)));
        let answer = cx.background_spawn(async move { answer.recv() });
        cx.spawn(async move |view, cx| {
            let Ok(result) = answer.await else { return };
            let _ = view.update(cx, |view, cx| done(view, result.map_err(|error| error.to_string()), cx));
        })
        .detach();
    }

    /// Read both lists.
    pub(super) fn read_planned(&mut self, cx: &mut Context<Self>) {
        self.read_scheduled(false, cx);
        self.read_reminders(cx);
    }

    /// `announce_sent`: the worker sent one of them.
    pub(super) fn read_scheduled(&mut self, announce_sent: bool, cx: &mut Context<Self>) {
        if self.wiping {
            return;
        }
        let kind = StoreReadKind::Scheduled { announce_sent };
        let asked = kind.clone();
        let read = move |store: &mut MessageStore| store_reads::run(asked, store, "");
        self.on_store("gpui::scheduled", read, cx, move |view, rows, cx| {
            let rows = match rows {
                Ok(StoreRead::Scheduled(rows)) => rows,
                Ok(_) | Err(_) => return,
            };
            if view.planned.model.scheduled_came(&kind, rows) {
                view.chime(cx);
                cx.emit(WorkspaceEvent::Told(planned::SENT_BY_ITSELF.to_owned()));
            }
            cx.notify();
        });
    }

    pub(super) fn read_reminders(&mut self, cx: &mut Context<Self>) {
        if self.wiping {
            return;
        }
        self.on_store(
            "gpui::reminders",
            |store| Ok(store.list_reminders()),
            cx,
            |view, rows, cx| {
                if let Ok(rows) = rows {
                    view.planned.model.reminder_items = rows;
                    cx.notify();
                }
            },
        );
    }

    pub(super) fn chime(&self, cx: &mut Context<Self>) {
        let settings = self.settings.read(cx);
        if settings.enable_notifications && settings.play_notification_sound {
            cx.emit(WorkspaceEvent::Alert(Alert { sound: true, flash: false, banners: Vec::new(), tray: None }));
        }
    }

    /// The time of reminders came.
    pub(super) fn reminders_due(
        &mut self,
        origin: AccountStamp,
        items: Vec<ReminderItem>,
        seat: Seat,
        cx: &mut Context<Self>,
    ) {
        let Some(told) = self.planned.model.came_due(origin, items) else { return };
        self.chime(cx);
        self.read_reminders(cx);
        let told = if seat.masked { planned::REMINDER_HIDDEN.to_owned() } else { told };
        cx.emit(WorkspaceEvent::Told(told));
        cx.notify();
    }

    /// Whether nothing can be changed for now, which the user is told.
    fn planning_waits(&self, cx: &mut Context<Self>) -> bool {
        if self.wiping {
            cx.emit(WorkspaceEvent::Told(BEING_WIPED.to_owned()));
        } else if self.planned.writing {
            cx.emit(WorkspaceEvent::Warned(planned::STILL_WRITING.to_owned()));
        }
        self.wiping || self.planned.writing
    }

    /// Store a change, one at a time.
    fn write_planned(&mut self, kind: StoreWriteKind, cx: &mut Context<Self>) {
        if self.planning_waits(cx) {
            return;
        }
        self.planned.writing = true;
        let asked = kind.clone();
        let write = move |store: &mut MessageStore| store_writes::run(&asked, store);
        self.on_store("gpui::planned", write, cx, move |view, result, cx| {
            view.planned.writing = false;
            let Some((told, tone, after)) = planned::written(kind, result) else { return };
            cx.emit(match tone {
                ToastKind::Error => WorkspaceEvent::Failed(told),
                ToastKind::Warning => WorkspaceEvent::Warned(told),
                _ => WorkspaceEvent::Told(told),
            });
            match after {
                AfterWrite::Nothing => return cx.notify(),
                AfterWrite::Scheduled => {}
                AfterWrite::ScheduleStored { id, text } => view.compose.model.scheduled_stored(id, &text),
                AfterWrite::ScheduleGone(id) => view.compose.model.scheduled_gone(id),
                AfterWrite::ReminderStored { thread_id, msg_id } => {
                    let picked = view.planned.picked.as_ref().map(|(thread, msg)| (thread.as_str(), msg.as_str()));
                    if reminder_save_closes_picker(&thread_id, &msg_id, picked) {
                        view.planned.picked = None;
                    }
                    return view.read_reminders(cx);
                }
            }
            view.read_scheduled(false, cx);
            cx.notify();
        });
    }

    /// Open the window of scheduled messages, or close it.
    pub(super) fn toggle_schedule(&mut self, cx: &mut Context<Self>) {
        if self.planned.scheduling {
            self.close_schedule(cx);
        } else {
            self.open_schedule(cx);
        }
    }

    pub(super) fn open_schedule(&mut self, cx: &mut Context<Self>) {
        self.take_marked(cx);
        self.close_stickers(cx);
        self.planned.scheduling = true;
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Schedule));
        cx.notify();
    }

    /// Put back what was typed before a scheduled message was changed. Quiet once closed: the window
    /// closes when it hears of a change.
    pub(in crate::gpui_ui) fn close_schedule(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.planned.scheduling) {
            self.compose.model.end_scheduled_edit();
            cx.notify();
        }
    }

    /// Schedule a reminder of `msg` as a message to its conversation.
    pub(super) fn schedule_about(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        self.take_marked(cx);
        if self.compose.model.input_message.trim().is_empty() {
            self.compose.model.input_message = planned::reminder_message(&msg.text);
        }
        self.open_schedule(cx);
        cx.emit(WorkspaceEvent::Told(planned::PICK_TIME.to_owned()));
    }

    /// Take the text typed into the window of scheduled messages.
    pub(super) fn type_scheduled(&mut self, text: String, cx: &mut Context<Self>) {
        if self.compose.model.input_message != text {
            self.compose.model.input_message = text;
            cx.notify();
        }
    }

    /// Send the text of the box at `deliver_at`.
    pub(super) fn schedule_for(&mut self, deliver_at: i64, cx: &mut Context<Self>) {
        if self.planning_waits(cx) {
            return;
        }
        self.tag_by_zalo_names();
        let model = &mut self.compose.model;
        let text = model.input_message.trim().to_owned();
        if text.is_empty() {
            return cx.emit(WorkspaceEvent::Told(planned::NO_TEXT.to_owned()));
        }
        let Some(open) = self.data.selected().filter(|open| !open.id.is_empty()) else { return };
        let mentions = model.mentions(&self.account.uin, &open.id);
        let kind = match model.scheduled_id() {
            Some(id) => StoreWriteKind::ScheduleUpdate { id, text, mentions, deliver_at },
            None => StoreWriteKind::ScheduleAdd {
                thread_id: open.id.clone(),
                thread_name: open.name.clone(),
                is_group: open.is_group,
                text,
                mentions,
                deliver_at,
                now_ts: unix_now(),
            },
        };
        self.write_planned(kind, cx);
    }

    pub(super) fn cancel_scheduled(&mut self, id: i64, cx: &mut Context<Self>) {
        self.write_planned(StoreWriteKind::ScheduleCancel { id }, cx);
    }

    /// Change a scheduled message in the box.
    pub fn edit_scheduled(&mut self, item: &ScheduledMessage, cx: &mut Context<Self>) {
        self.compose.model.edit_scheduled(item);
        self.planned.custom = format_schedule_time(item.deliver_at);
        cx.notify();
    }

    pub fn send_scheduled_now(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.is_switching(cx) || self.planning_waits(cx) {
            return;
        }
        if self.stored_only {
            return cx.emit(WorkspaceEvent::Warned(NO_LOGIN.to_owned()));
        }
        self.planned.writing = true;
        let origin = self.stamp();
        // Handed to the worker right here, so that a message taken out of the list is never lost.
        let send = move |store: &mut MessageStore| {
            let Some(tx) = WORKER_TX.get().filter(|tx| !tx.is_closed()) else {
                return Err(anyhow::anyhow!(planned::CANNOT_SEND));
            };
            let Some(item) = take_scheduled_for_send_on(&store.conn, id)? else { return Ok(false) };
            let send = WorkerCmd::SendMessage {
                origin,
                client_id: None,
                to_id: item.thread_id,
                text: item.text,
                is_group: item.is_group,
                mentions: item.mentions,
            };
            Ok(tx.send(send).is_ok())
        };
        self.on_store("gpui::send_scheduled", send, cx, |view, sent, cx| {
            view.planned.writing = false;
            cx.emit(match sent {
                Ok(true) => WorkspaceEvent::Told(planned::SENDING_NOW.to_owned()),
                Ok(false) => WorkspaceEvent::Told(planned::NOTHING_TO_SEND.to_owned()),
                Err(error) => WorkspaceEvent::Failed(error),
            });
            view.read_scheduled(false, cx);
        });
    }

    /// Ask when to remind the user of `msg`.
    pub fn ask_reminder(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some((thread_id, _)) = self.open_chat() else { return };
        self.planned.picked = Some((thread_id, msg.id.clone()));
        self.read_reminders(cx);
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Remind { preview: planned::reminder_preview(&msg.text) }));
    }

    /// Whether the window that asks for it has still something to ask.
    pub(super) fn asks_reminder(&self) -> bool {
        self.planned.picked.is_some()
    }

    pub(in crate::gpui_ui) fn end_reminder(&mut self) {
        self.planned.picked = None;
    }

    pub(super) fn remind_at(&mut self, due_at: i64, preview: &str, cx: &mut Context<Self>) {
        let Some((thread_id, msg_id)) = self.planned.picked.clone() else { return };
        let (preview, now_sec) = (preview.to_owned(), unix_now());
        self.write_planned(StoreWriteKind::ReminderAdd { thread_id, msg_id, due_at, preview, now_sec }, cx);
    }

    pub fn drop_reminder(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.planning_waits(cx) {
            return;
        }
        let drop = move |store: &mut MessageStore| store.delete_reminder(id);
        self.on_store("gpui::delete_reminder", drop, cx, |view, _, cx| view.read_reminders(cx));
    }

    /// Go to the message of a reminder. One in a hidden conversation stays due until the PIN opened it.
    pub fn open_reminder(&mut self, thread_id: &str, msg_id: &str, cx: &mut Context<Self>) {
        if !self.data.threads.iter().any(|thread| thread.id == thread_id) {
            return cx.emit(WorkspaceEvent::Told(planned::REMINDER_THREAD_GONE.to_owned()));
        }
        if self.open_at_message(thread_id, msg_id, cx) {
            self.planned.model.looked_at(thread_id, msg_id);
        }
    }

    /// Row above the box of a conversation that messages wait for.
    pub(super) fn schedule_strip(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        let (count, next) = self.planned.model.waiting_for(&self.open_chat()?.0)?;
        let (pal, id) = (palette(cx), next.id);
        let button = |id: &'static str, text| FormButton::raised(id, text).small();
        let manage = button("schedule-manage", "Quản lý");
        let manage = manage.on_click(cx.listener(|view, _, _, cx| view.open_schedule(cx)));
        let cancel = button("schedule-cancel", "Hủy");
        let cancel = cancel.on_click(cx.listener(move |view, _, _, cx| view.cancel_scheduled(id, cx)));
        let text = div().flex_1().min_w_0().truncate().role_text(TextRole::Label);
        Some(
            div()
                .id("schedule-strip")
                .flex()
                .flex_none()
                .items_center()
                .gap(pt(8.0))
                .px(pt(13.0))
                .py(pt(5.0))
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.border)
                .child(text.text_color(pal.primary_hover).child(written(schedule::strip_text(count, next))))
                .child(manage)
                .child(cancel),
        )
    }

    /// Notice about reminders whose time came.
    pub(super) fn due_notice(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        let (told, look) = self.planned.model.due_notice()?;
        let pal = palette(cx);
        let look = FormButton::primary("reminder-look", look, true).role(TextRole::Label).radius(6.0).height(24.0);
        let look = look.on_click(cx.listener(|view, _, _, cx| {
            let first = view.planned.model.reminder_due_pending.first();
            if let Some((thread, msg)) = first.map(|item| (item.thread_id.clone(), item.msg_id.clone())) {
                view.open_reminder(&thread, &msg, cx);
            }
        }));
        let later = FormButton::bare("reminder-later", "Để sau").role(TextRole::Label).height(24.0);
        let later = later.ink(pal.text_secondary).on_click(cx.listener(|view, _, _, cx| {
            view.planned.model.reminder_due_pending.clear();
            cx.notify();
        }));
        let view = cx.weak_entity();
        let drawn = move |_, (), window: &mut Window, cx: &mut App| {
            if main_window::is_out_of_sight(window, cx) {
                return;
            }
            let view = view.clone();
            window.defer(cx, move |_, cx| {
                let _ = view.update(cx, |view, _| view.notice_drawn());
            });
        };
        Some(
            div()
                .id("reminder-notice")
                .absolute()
                .right(pt(14.0))
                .bottom(pt(14.0))
                .w(pt(NOTICE_WIDTH))
                .flex()
                .flex_col()
                .gap(pt(6.0))
                .px(pt(12.0))
                .py(pt(8.0))
                .bg(pal.bg_elevated)
                .border(pt(1.0))
                .border_color(pal.primary)
                .rounded(pt(10.0))
                .occlude()
                .child(div().role_text(TextRole::Label).text_color(pal.text_primary).child(written(told)))
                .child(div().flex().gap(pt(8.0)).child(look).child(later))
                .child(canvas(|_, _, _| (), drawn).absolute().size_0()),
        )
    }

    fn notice_drawn(&mut self) {
        let stamp = self.stamp();
        let Some(ack) = self.planned.model.notice_drawn(true, &stamp.uin, stamp.epoch) else { return };
        if !WORKER_TX.get().is_some_and(|tx| tx.send(ack).is_ok()) {
            crate::logger::log_error("gpui::reminders", "ack not queued; the worker claims them again");
        }
    }
}
