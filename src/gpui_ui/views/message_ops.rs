//! Carries out what the user does to messages: react, pin, star, pick several of them and delete.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Context, Div, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use super::chat::send;
use super::incoming::Changed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::app_core::model::inbox::is_hidden;
use crate::app_core::model::message_actions::{pin_failed, save_star, Me, PinSettled, Reactors, Share, ShareTarget};
use crate::app_core::model::profile_sheet::ProfileSheet;
use crate::app_core::model::saved::UNSAVED;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::chat::ChatMessage;
use crate::gpui_ui::components::form_button::FormButton;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::text::{icon, TextRoleExt};
use crate::gpui_ui::theme::{palette, pt};
use crate::message_selection::MessageSelection;
use crate::pin_pending::{PinState, PinTracker, Settle};
use crate::store::SavedItem;
use crate::ui_core::lucide;
use crate::ui_core::type_scale::TextRole;

/// Room left of the messages for the marks of the picked ones.
pub(super) const GUTTER: f32 = 34.0;
const MARK: f32 = 18.0;

/// What a dialog about a message is opened for.
#[derive(Clone)]
pub enum MessageAsk {
    /// With whom it is shared.
    Share(Box<ChatMessage>),
    /// Who reacted to it.
    Reactors { thread_id: String, msg_id: String },
    /// What it said before it was edited.
    History { msg_id: String, text: String },
    /// When to send the text of the box.
    Schedule,
    /// When to remind the user of it.
    Remind { preview: String },
    /// Which reminders there are.
    Reminders,
    /// Which messages are saved.
    Saved,
    /// Who somebody named in the messages is.
    Person(Box<ProfileSheet>),
}

#[derive(Default)]
pub(super) struct MessageOps {
    pins: PinTracker,
    /// Messages picked to be deleted together.
    selection: Option<MessageSelection>,
    /// Their deletion waits for a second click.
    confirming: bool,
    /// Stars set while the stored messages were being deleted: conversation, message, on or off.
    unsaved_stars: Vec<(String, String, bool)>,
}

impl MessageOps {
    pub fn stop_picking(&mut self) {
        self.selection = None;
        self.confirming = false;
    }
}

/// An answer about a message pinned on the board of its group.
pub(super) struct PinAnswer {
    pub thread_id: String,
    pub msg_id: String,
    pub seq: u64,
    pub result: Result<PinState, String>,
}

impl Workspace {
    /// The open conversation and whether it is a group.
    fn target(&self) -> Option<(String, bool)> {
        self.data.selected().map(|open| (open.id.clone(), open.is_group))
    }

    /// React to a message, or take that back. The count follows once the server tells it.
    pub(super) fn react(&mut self, msg: &ChatMessage, reaction: &str) {
        let Some((to_id, is_group)) = self.target() else { return };
        let (msg, reaction) = (msg.clone(), reaction.to_owned());
        send(WorkerCmd::React { origin: self.stamp(), to_id, is_group, msg, reaction });
    }

    pub(super) fn recall(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some((to_id, is_group)) = self.target() else { return };
        cx.emit(WorkspaceEvent::Told("Đang thu hồi tin nhắn…".to_owned()));
        send(WorkerCmd::RecallMessage { origin: self.stamp(), to_id, is_group, msg: msg.clone() });
    }

    pub(super) fn delete_for_me(&mut self, msg: &ChatMessage) {
        let Some((to_id, is_group)) = self.target() else { return };
        send(WorkerCmd::DeleteForMe { origin: self.stamp(), to_id, is_group, msg: msg.clone() });
    }

    /// Messages of the conversation look different now.
    fn redraw(&mut self, thread_id: String, cx: &mut Context<Self>) {
        self.chat.changed();
        self.save(Changed::One(thread_id));
        cx.notify();
    }

    pub(super) fn toggle_star(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some((thread_id, _)) = self.target() else { return };
        if let Some(starred) = self.data.toggle_star(&thread_id, &msg.id, msg.ts) {
            self.ops.unsaved_stars.push((thread_id.clone(), msg.id.clone(), starred));
            if !self.wiping {
                self.save_stars();
                self.read_saved(cx);
            }
            self.redraw(thread_id, cx);
        }
    }

    /// Save a message no longer.
    pub fn unsave(&mut self, item: &SavedItem, cx: &mut Context<Self>) {
        let thread_id = self.data.unstar(&item.msg_id);
        self.ops.unsaved_stars.push((item.thread_id.clone(), item.msg_id.clone(), false));
        self.saved.items.retain(|saved| saved.msg_id != item.msg_id);
        self.saved.forget_typed(&item.msg_id);
        if !self.wiping {
            self.save_stars();
            self.read_saved(cx);
        }
        match thread_id {
            Some(thread_id) => self.redraw(thread_id, cx),
            None => cx.notify(),
        }
        cx.emit(WorkspaceEvent::Told(UNSAVED.to_owned()));
    }

    pub(super) fn save_stars(&mut self) {
        for (thread_id, msg_id, starred) in std::mem::take(&mut self.ops.unsaved_stars) {
            save_star(&self.account.uin, &thread_id, &msg_id, starred);
        }
    }

    /// Ask the server for a pin, or take the pin back at once when it cannot be asked.
    fn send_pin(&mut self, command: WorkerCmd, cx: &mut Context<Self>) {
        let WorkerCmd::PinMessage { origin: _, thread_id, msg, seq, .. } = &command else { return };
        let (thread_id, msg_id, seq) = (thread_id.clone(), msg.id.clone(), *seq);
        if !WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok()) {
            let settle = self.ops.pins.settle(&thread_id, &msg_id, seq, Err(()));
            let changed = self.settle_pin(thread_id, &msg_id, settle, cx);
            self.save(changed);
        }
    }

    fn settle_pin(&mut self, thread_id: String, msg_id: &str, settle: Settle, cx: &mut Context<Self>) -> Changed {
        let origin = self.stamp();
        let PinSettled { changed, command } =
            self.data.settle_pin(&mut self.ops.pins, (&thread_id, msg_id), settle, &origin);
        if let Some(command) = command {
            self.send_pin(command, cx);
        }
        if changed {
            self.chat.changed();
            cx.notify();
        }
        Changed::one(thread_id, changed)
    }

    pub(super) fn toggle_message_pin(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let (Some((thread_id, _)), origin) = (self.target(), self.stamp()) else { return };
        let asked = self.data.toggle_pin(&mut self.ops.pins, (&thread_id, &msg.id, msg.ts), &origin);
        if let Some(asked) = asked {
            self.redraw(thread_id, cx);
            if let Some(command) = asked.command {
                self.send_pin(command, cx);
            }
        }
    }

    /// The server answered. Returns what is to be stored.
    pub(super) fn pin_answered(&mut self, answer: PinAnswer, cx: &mut Context<Self>) -> Changed {
        let PinAnswer { thread_id, msg_id, seq, result } = answer;
        let failed = result.as_ref().err().cloned();
        let settle = self.ops.pins.settle(&thread_id, &msg_id, seq, result.map_err(drop));
        if let Some(why) = failed.filter(|_| settle != Settle::Ignore) {
            cx.emit(WorkspaceEvent::Told(pin_failed(&why)));
        }
        self.settle_pin(thread_id, &msg_id, settle, cx)
    }

    /// Who reacted to a message, of the kind `tab` or of any.
    pub fn reactors(&self, thread_id: &str, msg_id: &str, tab: Option<i32>) -> Option<Reactors> {
        self.data.reactors(thread_id, msg_id, tab, self.me())
    }

    pub(super) fn me(&self) -> Me<'_> {
        Me { uin: &self.account.uin, name: &self.account.name, avatar: self.account.avatar.as_deref() }
    }

    /// Take back the reaction of the user to a message that may be of a conversation no longer open.
    pub fn unreact(&mut self, thread_id: &str, msg_id: &str) {
        let Some(thread) = self.data.threads.iter().find(|t| t.id == thread_id) else { return };
        if let Some(msg) = thread.messages.iter().find(|m| m.id == msg_id) {
            send(WorkerCmd::React {
                origin: self.stamp(),
                to_id: thread.id.clone(),
                is_group: thread.is_group,
                msg: msg.clone(),
                reaction: crate::chat::CLEAR_REACTION_CODE.to_owned(),
            });
        }
    }

    pub(super) fn share(&self, msg: &ChatMessage, cx: &mut Context<Self>) {
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Share(Box::new(msg.clone()))));
    }

    /// Conversations a message can be shared with now.
    pub(super) fn share_targets(&self, share: &Share, cx: &App) -> Vec<ShareTarget> {
        let settings = self.settings.read(cx);
        let no_labels = HashMap::new();
        let labels = self.labels.as_ref();
        let labels = labels.map_or((&[][..], &no_labels), |labels| (labels.catalog.as_slice(), &labels.threads));
        share.targets(&self.data.threads, labels, |t| {
            is_hidden(settings, &t.id, t.presentation.hidden) && !self.unlocked.contains(&t.id)
        })
    }

    pub(super) fn ask_reactors(&self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some((thread_id, _)) = self.target() else { return };
        cx.emit(WorkspaceEvent::AskMessage(MessageAsk::Reactors { thread_id, msg_id: msg.id.clone() }));
    }

    /// Pick messages from now on, `msg` first.
    pub(super) fn start_picking(&mut self, msg: &ChatMessage, cx: &mut Context<Self>) {
        let Some((thread_id, _)) = self.target() else { return };
        let mut selection = MessageSelection::new(thread_id);
        selection.select(msg);
        self.ops.selection = Some(selection);
        self.ops.confirming = false;
        self.chat.changed();
        cx.notify();
    }

    /// The messages picked in the open conversation, while picking.
    pub fn picked(&self) -> Option<&MessageSelection> {
        let open = self.data.selected()?;
        self.ops.selection.as_ref().filter(|selection| selection.thread_id() == open.id)
    }

    fn stop_picking(&mut self, cx: &mut Context<Self>) {
        self.ops.stop_picking();
        self.chat.changed();
        cx.notify();
    }

    /// Esc: back from the question whether to delete, then from picking. Returns whether there was any.
    pub fn escape_picking(&mut self, cx: &mut Context<Self>) -> bool {
        if self.picked().is_none() || !self.shows_messages(cx) {
            return false;
        }
        if std::mem::take(&mut self.ops.confirming) {
            cx.notify();
        } else {
            self.stop_picking(cx);
        }
        true
    }

    /// Pick the messages of one row, or no longer.
    fn toggle_picked(&mut self, row: &[usize], cx: &mut Context<Self>) {
        let Some(open) = self.data.selected() else { return };
        if let Some(selection) = &mut self.ops.selection {
            selection.toggle_group(row.iter().filter_map(|index| open.messages.get(*index)));
            self.ops.confirming &= !selection.is_empty();
        }
        cx.notify();
    }

    fn delete_picked(&mut self, cx: &mut Context<Self>) {
        let Some((to_id, is_group)) = self.target() else { return };
        let picked = self.picked().zip(self.data.selected());
        let msgs: Vec<_> =
            picked.map_or_else(Vec::new, |(picked, open)| picked.picked(&open.messages).into_iter().cloned().collect());
        self.stop_picking(cx);
        if !msgs.is_empty() {
            cx.emit(WorkspaceEvent::Told(format!("⏳ Đang xóa {} tin nhắn…", msgs.len())));
            send(WorkerCmd::DeleteForMeBatch { origin: self.stamp(), to_id, is_group, msgs });
        }
    }

    /// Lays the mark of a row of messages over it. A click anywhere on the row picks it.
    pub(super) fn pick_mark(&self, messages: &[usize], window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let (selection, open) = (self.picked()?, self.data.selected()?);
        let on = messages.iter().all(|index| open.messages.get(*index).is_some_and(|msg| selection.contains(msg)));
        let pal = palette(cx);
        let first = *messages.first()?;
        let name = if on { "Bỏ chọn tin nhắn" } else { "Chọn tin nhắn" };
        let row = messages.to_vec();
        let flip = Self::on_click(cx, move |view, _, cx| view.toggle_picked(&row, cx));
        let mark = div().size(pt(MARK));
        let mark = mark.flex().items_center().justify_center().rounded(pt(MARK * 0.5)).map(|mark| {
            if on {
                mark.bg(pal.primary).text_color(pal.primary_fg).child(icon(lucide::CHECK, 12.0).top_0())
            } else {
                mark.border(pt(1.5)).border_color(pal.text_muted)
            }
        });
        // In the middle of a low row, near the top of a high one.
        let place = div().absolute().left(pt((GUTTER - MARK) * 0.5)).top_0().h_full().max_h(pt(44.0));
        let place = place.flex().items_center();
        let cover = Press::new(("pick", first), name)
            .toggle(gpui::accesskit::Role::CheckBox, on)
            .radius(6.0)
            .on_click(Some(flip))
            .render(window, cx)
            .absolute()
            .inset_0()
            // The wheel still scrolls the list below.
            .block_mouse_except_scroll()
            .map(|el| {
                if on {
                    el.bg(pal.primary.opacity(0.12))
                } else {
                    el.hover(|style| style.bg(pal.primary.opacity(0.05)))
                }
            })
            .child(place.child(mark));
        Some(div().absolute().inset_0().child(cover))
    }

    /// Bar above the message box while picking.
    pub(super) fn picking_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let picked = self.picked()?;
        // A picked message may be gone by now.
        let count = self.data.selected().map_or(0, |open| picked.picked(&open.messages).len());
        let pal = palette(cx);
        let confirming = self.ops.confirming && count > 0;
        let text = match count {
            _ if confirming => format!("Xóa {count} tin nhắn ở phía bạn? Không thể hoàn tác."),
            0 => "Bấm vào tin nhắn để chọn".to_owned(),
            _ => format!("Đã chọn {count} tin nhắn"),
        };
        let ask = |confirm: bool| {
            cx.listener(move |view, _, _, cx| {
                view.ops.confirming = confirm;
                cx.notify();
            })
        };
        let buttons = if confirming {
            let delete = FormButton::plain("pick-delete", "Xóa").glyph(lucide::TRASH_2).ink(pal.danger_text);
            let back = FormButton::plain("pick-back", "Không").on_click(ask(false));
            [delete.on_click(cx.listener(|view, _, _, cx| view.delete_picked(cx))), back]
        } else {
            let delete = FormButton::plain("pick-ask", "Xóa ở phía tôi").glyph(lucide::TRASH_2).ink(pal.danger_text);
            let cancel = FormButton::plain("pick-cancel", "Hủy");
            let cancel = cancel.on_click(cx.listener(|view, _, _, cx| view.stop_picking(cx)));
            [delete.enabled(count > 0).on_click(ask(true)), cancel]
        };
        let text = div().flex_1().min_w_0().role_text(TextRole::Body).child(text);
        let text = text.text_color(if confirming { pal.danger_text } else { pal.text_primary });
        let bar = div().flex().flex_none().items_center().gap(pt(8.0)).px(pt(13.0)).py(pt(7.0));
        let bar = bar.bg(pal.bg_elevated).border(pt(1.0)).border_color(pal.border);
        Some(bar.child(text).children(buttons.map(IntoElement::into_any_element)))
    }

    /// Whether messages are being picked, so that a click on them does nothing else.
    pub(super) fn is_picking(&self) -> bool {
        self.picked().is_some()
    }
}
