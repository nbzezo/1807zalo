//! The message box of the open conversation: what is typed, answered, changed or waits in it, and
//! what sending does. [`super::composer_view`] draws it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext, ClipboardEntry, Context, Entity, EntityInputHandler, Focusable, RenderImage, ScrollHandle,
    Subscription, Task, Window,
};
use gpui_component::input::{InputEvent, TextareaState};

use super::chat::send;
use super::incoming::Changed;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::contact_card::SharedPerson;
use crate::zalo_tools::Place;
use crate::app_core::attachments::{read_clipboard_file_list, PickMode, PreparedAttachment};
use crate::app_core::desktop::read_clipboard_image_to_png;
use crate::app_core::events::GuiEvent;
use crate::app_core::model::composer::{
    group_candidates, peer_candidate, Composer, DraftWrite, Drafts, FailedEdit, MentionCandidate, Submit, Switched,
};
use crate::app_core::model::sending::{ack_outbox, Outgoing, SendFailure, Unsent};
use crate::app_core::model::thread_info as info;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::audio::VoiceRecorder;
use crate::chat::{can_edit_message, extract_first_url, ChatMessage, LinkMetadata};
use crate::gpui_ui::components::context_menu::MenuState;
use crate::gpui_ui::pictures::drawable;
use crate::login::unix_now;
use crate::message_edit::{fail_toast, EditFailStage};
use crate::message_model::DeliveryState;
use crate::outbox::{Recovery, RecoveryBook};
use crate::outgoing::{can_edit, FailureOutcome};
use crate::store::MessageStore;
use crate::store_reads::{self, StoreRead};
use crate::thread_draft::{DraftChangeLog, LoadedDrafts, PersistDraft};
use crate::ui_core::composer_bar::loading_link;
use crate::ui_core::mention_draft::step_mention_selection;

/// Lines of text the box shows before it scrolls.
const MAX_LINES: usize = 5;

const DRAFT_IN_THE_WAY: &str =
    "Hội thoại đã có bản nháp nên tin chưa gửi được chưa được đưa lại; ứng dụng giữ tin này và đưa lại ở lần mở sau.";
const DRAFT_NOT_KEPT: &str =
    "Không lưu được tin chưa gửi thành bản nháp; ứng dụng giữ tin này và đưa lại ở lần mở sau.";
/// The page behind a link is asked for once typing paused this long.
const LINK_PAUSE: Duration = Duration::from_millis(200);
/// How often the length and loudness of a voice message are drawn.
const VOICE_STEP: Duration = Duration::from_millis(200);

/// Where the user asked to paste.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PastedBy {
    /// The keys in the message box. What turns out to be text goes into it.
    Box,
    /// The menu of the box, which says when there is no file.
    Menu,
    /// The keys while no text field has them.
    Page,
}

pub(super) struct ComposeBox {
    pub model: Composer<Arc<RenderImage>>,
    pub drafts: Drafts,
    pub changes: DraftChangeLog,
    recovery: RecoveryBook,
    pub field: Entity<TextareaState>,
    /// Text of the model that the field has. `None` puts it there again, without the undo steps of
    /// another conversation.
    shown: Option<String>,
    /// Where the text cursor goes with the next text put into the field, in characters; else to its end.
    cursor: Option<usize>,
    /// Place of the text cursor in the last frame, in bytes.
    drawn_cursor: usize,
    hint: String,
    enter_sends: Option<bool>,
    pub wants_focus: bool,
    /// Another conversation was opened: the box gives up the keys until the user goes back into it.
    leaves_focus: bool,
    /// Who can be tagged with the name being typed.
    pub names: Vec<MentionCandidate>,
    pub names_scroll: ScrollHandle,
    pub paste_menu: Entity<MenuState>,
    pub original_hd: bool,
    /// Files are dragged over the window; `true` where dropping sends them at once.
    pub dragged: Option<bool>,
    links: HashMap<String, LinkMetadata>,
    hidden_link: String,
    link_pause: Option<Task<()>>,
    voice_steps: Option<Task<()>>,
    /// Pictures of waiting files on the graphics card.
    previews: Vec<Arc<RenderImage>>,
    /// Escape is ending the input of an input method and goes no further.
    pub ends_input: bool,
    _subscriptions: [Subscription; 3],
}

impl ComposeBox {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let field = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, MAX_LINES).context_menu(false));
        let paste_menu = cx.new(|cx| MenuState::new(window, cx));
        let events = cx.subscribe(&field, |view, _, event, cx| match event {
            InputEvent::Change => view.text_typed(cx),
            InputEvent::PressEnter { secondary, shift } => {
                let sends = if view.sends_with_ctrl(cx) { *secondary } else { !shift };
                if sends {
                    view.submit(cx);
                }
            }
            InputEvent::Blur => {
                view.compose.model.composer_sticker_selected = None;
                cx.notify();
            }
            InputEvent::Focus => cx.notify(),
        });
        let moved = cx.observe(&field, |view, field, cx| {
            if view.compose.drawn_cursor != field.read(cx).cursor() {
                cx.notify();
            }
        });
        let menu = cx.observe(&paste_menu, |_, _, cx| cx.notify());
        Self {
            model: Composer::default(),
            drafts: Drafts::default(),
            changes: DraftChangeLog::default(),
            recovery: RecoveryBook::default(),
            field,
            shown: None,
            cursor: None,
            drawn_cursor: 0,
            hint: String::new(),
            enter_sends: None,
            wants_focus: false,
            leaves_focus: false,
            names: Vec::new(),
            names_scroll: ScrollHandle::new(),
            paste_menu,
            original_hd: true,
            dragged: None,
            links: HashMap::new(),
            hidden_link: String::new(),
            link_pause: None,
            voice_steps: None,
            previews: Vec::new(),
            ends_input: false,
            _subscriptions: [events, moved, menu],
        }
    }

    /// Place of the text cursor in characters.
    fn cursor_place(&self, cx: &App) -> usize {
        let field = self.field.read(cx);
        let at = field.cursor();
        field.value().char_indices().take_while(|(byte, _)| *byte < at).count()
    }
}

/// Hand `command` to the worker. Returns whether it took it.
pub(super) fn hand_over(command: WorkerCmd) -> bool {
    WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok())
}

impl Workspace {
    /// The open conversation: its id and whether it is a group.
    pub(super) fn open_chat(&self) -> Option<(String, bool)> {
        self.data.selected().filter(|open| !open.id.is_empty()).map(|open| (open.id.clone(), open.is_group))
    }

    /// Only the owners of the open group write there.
    pub(super) fn is_restricted(&self) -> bool {
        self.data.selected().is_some_and(|open| open.is_group && open.presentation.posting_restricted == Some(true))
    }

    /// Whether the box is on screen.
    pub(super) fn can_compose(&self, cx: &Context<Self>) -> bool {
        self.shows_messages(cx) && self.open_chat().is_some() && !self.is_restricted() && !self.shows_library(cx)
    }

    pub(super) fn sends_with_ctrl(&self, cx: &App) -> bool {
        self.settings.read(cx).send_message_key == "cmd_enter"
    }

    /// The text field, for tests.
    pub fn compose_field(&self) -> &Entity<TextareaState> {
        &self.compose.field
    }

    /// The text to send, for tests.
    pub fn compose_text(&self) -> &str {
        &self.compose.model.input_message
    }

    /// Take the word that an input method is still putting together: the text is about to be sent,
    /// kept or replaced, and the field does not report that word before it is done.
    pub(super) fn take_marked(&mut self, cx: &App) {
        let compose = &mut self.compose;
        let field = compose.field.read(cx);
        if field.is_composing() && compose.shown.as_ref() == Some(&compose.model.input_message) {
            compose.model.input_message = field.value().to_string();
            compose.shown = None;
        }
    }

    fn text_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.compose.field.read(cx).value().to_string();
        let cursor = self.compose.cursor_place(cx);
        self.compose.shown = Some(text.clone());
        self.compose.model.input_message = text;
        let Some((id, is_group)) = self.open_chat() else { return };
        let model = &mut self.compose.model;
        model.mention_query(&self.account.uin, &id, Some(cursor));
        let tells = !self.stored_only && !self.settings.read(cx).block_typing && !model.input_message.trim().is_empty();
        if tells && model.typing_due(&id, cx.background_executor().now()) {
            send(WorkerCmd::SendTyping { origin: self.stamp(), thread_id: id, is_group });
        }
        self.look_for_link(cx);
        cx.notify();
    }

    /// Bring the field up to date with what the program changed.
    pub(super) fn sync_field(&mut self, hint: String, window: &mut Window, cx: &mut Context<Self>) {
        let enter_sends = !self.sends_with_ctrl(cx);
        let compose = &mut self.compose;
        compose.model.show_waiting_draft(&self.data, &mut compose.drafts);
        if !self.wiping {
            self.read_reply(cx);
        }
        let compose = &mut self.compose;
        let replaced = compose.shown.as_ref() != Some(&compose.model.input_message);
        let (hinted, rebound) = (compose.hint != hint, compose.enter_sends != Some(enter_sends));
        let cursor = compose.cursor.take();
        if replaced || hinted || rebound {
            let text = compose.model.input_message.clone();
            compose.field.update(cx, |field, cx| {
                if hinted {
                    field.set_placeholder(hint.clone(), window, cx);
                }
                if rebound {
                    field.set_submit_on_enter(enter_sends, cx);
                }
                if replaced {
                    let end = cursor.and_then(|at| text.char_indices().nth(at)).map_or(text.len(), |(byte, _)| byte);
                    field.set_value(text.clone(), window, cx);
                    field.set_selected_range(end..end, cx);
                }
            });
            compose.shown = Some(text);
            compose.hint = hint;
            compose.enter_sends = Some(enter_sends);
        }
        compose.drawn_cursor = compose.field.read(cx).cursor();
        if replaced {
            self.look_for_link(cx);
        }
        let leaves_focus = std::mem::take(&mut self.compose.leaves_focus);
        if std::mem::take(&mut self.compose.wants_focus) {
            let field = self.compose.field.clone();
            window.defer(cx, move |window, cx| field.update(cx, |field, cx| field.focus(window, cx)));
        } else if leaves_focus {
            let field = self.compose.field.clone();
            window.defer(cx, move |window, cx| {
                if field.focus_handle(cx).is_focused(window) {
                    window.blur(cx);
                }
            });
        }
        self.find_names(cx);
        self.suggest_stickers(cx);
        self.drop_previews(cx);
    }

    /// Look up who can be tagged with the name before the text cursor.
    fn find_names(&mut self, cx: &mut Context<Self>) {
        let cursor = self.compose.cursor_place(cx);
        let Some(open) = self.data.threads.get(self.data.selected_thread_index) else { return };
        let query = self.compose.model.mention_query(&self.account.uin, &open.id, Some(cursor));
        self.compose.names = match query.filter(|_| self.settings.read(cx).suggest_mentions) {
            Some(query) if open.is_group => {
                let members = self.data.group_members_map.get(&open.id);
                let is_due = members.is_none() || self.data.members_are_old(&open.id, crate::login::unix_now());
                if is_due && !self.stored_only && self.data.fetching_group_members.insert(open.id.clone()) {
                    send(WorkerCmd::FetchGroupMembers { group_id: open.id.clone() });
                }
                group_candidates(&query, members.map(Vec::as_slice), |id| self.chat.members.saved(id))
            }
            Some(query) => peer_candidate(&query, &open.name, open.avatar.as_deref()).into_iter().collect(),
            None => Vec::new(),
        };
        self.pick_name(false, false);
    }

    /// Whether the names take the keys. While an input method is at work the keys are its own.
    pub(super) fn names_take_keys(&self, cx: &App) -> bool {
        !self.compose.names.is_empty() && !self.compose.field.read(cx).is_composing()
    }

    fn pick_name(&mut self, up: bool, down: bool) {
        let model = &mut self.compose.model;
        model.composer_mention_selected =
            step_mention_selection(model.composer_mention_selected, self.compose.names.len(), up, down);
    }

    pub(super) fn step_names(&mut self, up: bool, cx: &mut Context<Self>) {
        self.pick_name(up, !up);
        self.compose.names_scroll.scroll_to_item(self.compose.model.composer_mention_selected);
        cx.notify();
    }

    /// Tag the person at `place` of the names shown. Only the "@" and what follows it change in the
    /// field: a new text would put the text cursor at the start until it is moved back, and whatever
    /// an input method does in between would land there. A word it is still putting together is
    /// finished first, or that word alone would be replaced.
    pub(super) fn tag_name(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(who) = self.compose.names.get(place).cloned() else { return };
        self.take_marked(cx);
        let compose = &mut self.compose;
        let cursor = compose.cursor_place(cx);
        let typed = compose.model.input_message.clone();
        if let Some(next) = compose.model.confirm_mention(Some(cursor), &who.name, &who.uid) {
            let text = compose.model.input_message.clone();
            let byte = |text: &str, at: usize| text.char_indices().nth(at).map_or(text.len(), |(byte, _)| byte);
            let end = byte(&typed, cursor);
            let start = typed[..end].rfind('@').unwrap_or(end);
            let name = text[start..text.len() - (typed.len() - end)].to_owned();
            let next = byte(&text, next);
            compose.field.update(cx, |field, cx| {
                if field.value() == typed.as_str() {
                    field.unmark_text(window, cx);
                    field.set_selected_range(start..end, cx);
                    field.replace(name, window, cx);
                } else {
                    field.set_value(text.clone(), window, cx);
                }
                field.set_selected_range(next..next, cx);
            });
            compose.shown = Some(text);
        }
        self.focus_box(cx);
    }

    pub(super) fn close_names(&mut self, cx: &mut Context<Self>) {
        let cursor = self.compose.cursor_place(cx);
        if let Some((id, _)) = self.open_chat() {
            let query = self.compose.model.mention_query(&self.account.uin, &id, Some(cursor));
            self.compose.model.dismissed_mention_suggest_for = query;
        }
        cx.notify();
    }

    /// Put the text cursor into the box with the next frame.
    pub(super) fn focus_box(&mut self, cx: &mut Context<Self>) {
        self.compose.wants_focus = true;
        cx.notify();
    }

    fn look_for_link(&mut self, cx: &Context<Self>) {
        let compose = &mut self.compose;
        compose.link_pause = None;
        let Some(url) = extract_first_url(&compose.model.input_message) else { return compose.hidden_link.clear() };
        if url == compose.hidden_link || compose.links.contains_key(&url) {
            return;
        }
        compose.link_pause = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(LINK_PAUSE).await;
            let _ = view.update(cx, |view, cx| {
                if view.compose.model.loading_link_previews.insert(url.clone()) && !view.stored_only {
                    send(WorkerCmd::ParseLinkPreview { origin: view.stamp(), url });
                }
                cx.notify();
            });
        }));
    }

    /// What the first link in the text shows.
    pub(super) fn composed_link(&self) -> Option<LinkMetadata> {
        let compose = &self.compose;
        let url = extract_first_url(&compose.model.input_message).filter(|url| *url != compose.hidden_link)?;
        let known = compose.links.get(&url).cloned();
        known.or_else(|| compose.model.loading_link_previews.contains(&url).then(|| loading_link(url)))
    }

    pub(super) fn hide_link(&mut self, cx: &mut Context<Self>) {
        self.compose.hidden_link = extract_first_url(&self.compose.model.input_message).unwrap_or_default();
        cx.notify();
    }

    pub(super) fn link_came(&mut self, link: &LinkMetadata) {
        self.compose.model.loading_link_previews.remove(&link.url);
        self.compose.links.insert(link.url.clone(), link.clone());
    }

    /// Open the conversation at `index`, keeping what was typed in the one left.
    pub(super) fn switch_chat(&mut self, index: usize, cx: &mut Context<Self>) {
        self.take_marked(cx);
        let Some(to) = self.data.threads.get(index).map(|thread| thread.id.clone()) else { return };
        let from = self.data.selected().map(|open| open.id.clone()).unwrap_or_default();
        let compose = &mut self.compose;
        let switched = compose.model.switch(&mut self.data, &mut compose.drafts, &from, &to);
        if let Some(Switched::Other(left)) = switched {
            if let Some(row) = left {
                DraftWrite::leaving(row, &compose.recovery).queue(&self.account.uin, &mut compose.changes);
            }
            self.chat_switched();
            self.silence_recordings(cx);
        }
        self.data.selected_thread_index = index;
        self.data.opened(&to);
    }

    /// Show the drafts stored for the account.
    pub(super) fn take_drafts(&mut self, stored: LoadedDrafts) {
        let compose = &mut self.compose;
        compose.model.take_drafts(&self.data, &mut compose.drafts, stored, &compose.changes, 0);
        compose.shown = None;
    }

    /// Store what is typed now: the account or the app is being left. Returns all drafts, once
    /// they are known.
    pub fn put_drafts_aside(&mut self, cx: &App) -> Option<LoadedDrafts> {
        if !self.loaded {
            return self.kept_drafts.take();
        }
        self.put_group_notes_aside(cx);
        self.take_marked(cx);
        let compose = &mut self.compose;
        if let Some(row) = compose.model.put_aside(&self.data, &mut compose.drafts) {
            DraftWrite::leaving(row, &compose.recovery).queue(&self.account.uin, &mut compose.changes);
        }
        Some(compose.drafts.all())
    }

    pub(super) fn write_draft(&mut self, change: DraftWrite) {
        change.queue(&self.account.uin, &mut self.compose.changes);
    }

    /// Store the draft of a conversation that is not open.
    pub(super) fn keep_draft(&mut self, row: PersistDraft) {
        self.write_draft(DraftWrite::leaving(row, &self.compose.recovery));
    }

    /// The draft of a conversation is no longer the stored one.
    pub(super) fn draft_changed(&mut self, id: &str) {
        self.compose.changes.note_change(id);
    }

    /// `text` was sent to a conversation that is being deleted: its draft does not come back.
    pub(super) fn held_draft_sent(&mut self, id: &str, text: &str) {
        if self.removals.draft_sent(id, text) {
            self.write_draft(DraftWrite::Delete(id.to_owned()));
        }
    }

    /// Another conversation is open, with what was being written there.
    pub(super) fn chat_switched(&mut self) {
        let compose = &mut self.compose;
        compose.shown = None;
        compose.cursor = None;
        compose.wants_focus = false;
        compose.leaves_focus = true;
        compose.voice_steps = None;
        self.stickers.model.forget_dismissed();
        self.stickers.model.compact();
        self.ops.stop_picking();
    }

    /// Know the pictures of the waiting files, to free them with the files.
    pub(super) fn track_previews(&mut self) {
        let compose = &mut self.compose;
        compose.previews = compose.model.thumbs().cloned().collect();
    }

    /// The name the user gave the member `uid` of the open group, and the one from Zalo.
    fn both_names(&self, uid: &str) -> Option<(&str, &str)> {
        let open = self.data.selected().filter(|open| open.is_group)?;
        let member = info::members(&self.data, open).iter().find(|member| member.id == uid)?;
        let from_zalo = Some(member.name.trim()).filter(|name| !name.is_empty())?;
        Some((self.chat.members.saved(uid)?, from_zalo))
    }

    /// Tag people in the open group by the names it knows them by: the text is about to be sent.
    pub(super) fn tag_by_zalo_names(&mut self) {
        let Some((id, true)) = self.open_chat() else { return };
        let mut model = std::mem::take(&mut self.compose.model);
        model.tag_by_zalo_names(&self.account.uin, &id, |uid| self.both_names(uid));
        self.compose.model = model;
    }

    /// Nothing is sent while another account is being opened, and the user is told so.
    pub(super) fn is_switching(&self, cx: &mut Context<Self>) -> bool {
        if self.switching {
            cx.emit(WorkspaceEvent::Told("Đang chuyển tài khoản…".to_owned()));
        }
        self.switching
    }

    /// Send what is in the box.
    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        self.take_marked(cx);
        let Some((id, is_group)) = self.open_chat() else { return };
        self.tag_by_zalo_names();
        let submitted = self.compose.model.submit(&self.account.uin, &self.data, &id);
        if !matches!(submitted, Submit::Nothing) {
            self.stickers.model.forget_dismissed();
        }
        match submitted {
            Submit::Nothing => return,
            Submit::EditEnded => {}
            Submit::Text { text, quoted, mentions } => {
                self.send_shown(Outgoing::new(&id, is_group, text, quoted, mentions), cx);
                self.end_search(cx);
            }
            Submit::Files { paths, caption, mentions } => {
                let original_hd = self.compose.original_hd;
                let origin = self.stamp();
                let command =
                    WorkerCmd::SendAttachments { origin, to_id: id, is_group, paths, caption, mentions, original_hd };
                send(command);
                self.end_search(cx);
            }
            Submit::Edit { is_group, old_msg, text: new_text, mentions } => {
                let origin = self.stamp();
                let command = WorkerCmd::EditMessageCommit { origin, to_id: id, is_group, old_msg, new_text, mentions };
                if hand_over(command) {
                    self.compose.model.end_edit();
                    let told = "⏳ Đang lưu sửa đổi… (bên kia thấy thu hồi + tin mới)";
                    cx.emit(WorkspaceEvent::Told(told.to_owned()));
                } else {
                    let told = "Chưa gửi được yêu cầu sửa tin. Vui lòng thử lại.";
                    cx.emit(WorkspaceEvent::Failed(told.to_owned()));
                }
            }
        }
        self.focus_box(cx);
    }

    /// Show `message` as being sent and send it.
    fn send_shown(&mut self, message: Outgoing, cx: &mut Context<Self>) {
        let echo = message.echo();
        self.announce_sent(&message.thread_id, &echo, cx);
        let motion = self.motion(cx);
        self.chat.go_to_end(motion);
        // A card is sent beside what stands in the box.
        if message.person.is_none() {
            self.compose.drafts.forget(&message.thread_id);
            self.write_draft(DraftWrite::sent(&message.thread_id, &message.text, &self.compose.recovery));
        }
        let origin = self.stamp();
        self.data.send_text(message, echo, origin);
        self.refresh(cx);
    }

    /// Let `message` enter with motion if the open conversation shows it for the first time. Call
    /// it before the message is added.
    pub(super) fn announce_sent(&mut self, thread_id: &str, message: &ChatMessage, cx: &Context<Self>) {
        let open = self.data.selected().filter(|open| open.id == thread_id);
        if let Some(open) = open {
            self.chat.announce_sent(open, message, cx.background_executor().now());
        }
    }

    /// Send the cards of `people` to the conversation `place`, one message each.
    pub(super) fn send_cards(&mut self, place: &Place, people: Vec<SharedPerson>, cx: &mut Context<Self>) {
        for person in people {
            self.send_shown(Outgoing::card(&place.id, place.is_group, person), cx);
        }
    }

    pub(super) fn send_again(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        let Some((id, _)) = self.open_chat() else { return };
        match self.data.take_for_resend(&id, message_id) {
            Ok(Some((message, failed))) => {
                ack_outbox(&self.account.uin, failed);
                self.send_shown(message, cx);
            }
            Ok(None) => {}
            Err(why) => cx.emit(WorkspaceEvent::Told(why.to_owned())),
        }
    }

    pub(super) fn drop_unsent(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let Some((id, _)) = self.open_chat() else { return };
        if let Some(failed) = self.data.discard_unsent(&id, message_id) {
            ack_outbox(&self.account.uin, failed);
            self.refresh(cx);
        }
    }

    /// Answer `message` of the open conversation.
    pub(super) fn reply_to(&mut self, message: ChatMessage, cx: &mut Context<Self>) {
        let Some((id, is_group)) = self.open_chat() else { return };
        self.take_marked(cx);
        let members = self.data.group_members_map.get(&id);
        self.compose.model.reply_to(is_group, message, members.map(Vec::as_slice));
        self.focus_box(cx);
    }

    /// Tag the member called `name` at Zalo at the end of what is typed, by the name the user gave them.
    pub(super) fn tag_person(&mut self, name: &str, uid: &str, cx: &mut Context<Self>) {
        self.take_marked(cx);
        let name = self.both_names(uid).map_or(name, |(own, _)| own).to_owned();
        let model = &mut self.compose.model;
        model.confirmed_mentions.tag_member(&mut model.input_message, &name, uid);
        self.focus_box(cx);
    }

    /// Read the message that the draft of the open conversation answers, when it is not loaded.
    fn read_reply(&mut self, cx: &mut Context<Self>) {
        let Some(read) = self.compose.model.reply_to_read() else { return };
        let origin = self.stamp();
        let work = move |store: &mut MessageStore| store_reads::run(read, store, "");
        self.on_store("gpui::reply_message", work, cx, move |view, read, cx| {
            let Ok(StoreRead::ReplyMessage { thread_id, msg_id, message }) = read else { return };
            if view.stamp() != origin {
                return;
            }
            let compose = &mut view.compose;
            let message = message.map(|message| *message);
            if compose.model.reply_read(&mut compose.drafts, &thread_id, &msg_id, message) {
                cx.notify();
            }
        });
    }

    pub(super) fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        self.compose.model.replying_to = None;
        cx.notify();
    }

    /// Change the text of `message` in the box.
    pub(super) fn edit(&mut self, message: &ChatMessage, cx: &mut Context<Self>) {
        let Some((id, is_group)) = self.open_chat() else { return };
        if !can_edit_message(message, unix_now() * 1000) {
            let told = "Chỉ sửa được tin text của bạn trong 15 phút";
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        } else if !can_edit(message) {
            cx.emit(WorkspaceEvent::Told(fail_toast(EditFailStage::NotEditable).to_owned()));
        } else {
            self.take_marked(cx);
            self.compose.model.begin_edit(&self.account.uin, &id, is_group, message);
            self.focus_box(cx);
        }
    }

    pub(super) fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.compose.model.end_edit() {
            self.focus_box(cx);
        }
    }

    /// Esc in the box: close what floats over it. Returns whether there was any.
    pub fn escape_floats(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_compose(cx) {
            return false;
        }
        if self.stickers.model.open {
            self.close_stickers(cx);
            self.focus_box(cx);
            return true;
        }
        if !self.compose.names.is_empty() {
            self.close_names(cx);
            return true;
        }
        if self.shows_strip() {
            self.hide_strip(cx);
            return true;
        }
        false
    }

    /// Esc in the box with nothing over it: end an edit and drop the waiting files, or else stop
    /// answering a message. Returns whether there was any.
    pub fn escape_composer(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.can_compose(cx) {
            return false;
        }
        let model = &mut self.compose.model;
        let (edited, waited) = (model.editing_message.is_some(), !model.pending_attachments.is_empty());
        self.cancel_edit(cx);
        if waited {
            self.drop_files(cx);
        }
        if edited || waited {
            return true;
        }
        let answered = self.compose.model.replying_to.is_some();
        if answered {
            self.cancel_reply(cx);
        }
        answered
    }

    pub(super) fn pick_files(&mut self, mode: PickMode) {
        if let Some((to_id, _)) = self.open_chat() {
            send(WorkerCmd::PickAttachments { origin: self.stamp(), to_id, mode });
        }
    }

    pub fn take_screenshot(&mut self, cx: &mut Context<Self>) {
        let Some((to_id, _)) = self.open_chat().filter(|_| self.can_compose(cx)) else { return };
        if hand_over(WorkerCmd::TriggerScreenshot { origin: self.stamp(), to_id }) {
            let told = "Đang bật chế độ chụp màn hình… Kéo chuột để chọn vùng cần chụp";
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        }
    }

    /// Whether the clipboard has something else than text, or something GPUI cannot read.
    pub(super) fn clipboard_has_files(cx: &App) -> bool {
        cx.read_from_clipboard()
            .is_none_or(|item| item.entries().iter().any(|entry| !matches!(entry, ClipboardEntry::String(_))))
    }

    /// Add the files or the picture on the clipboard to the open conversation.
    pub fn paste_files(&mut self, by: PastedBy, cx: &mut Context<Self>) {
        let Some((to_id, _)) = self.open_chat().filter(|_| self.can_compose(cx)) else { return };
        let uin = self.account.uin.clone();
        let read = cx.background_spawn(async move {
            let files = read_clipboard_file_list();
            let picture = if files.is_empty() { read_clipboard_image_to_png(&uin) } else { None };
            (files, picture)
        });
        cx.spawn(async move |view, cx| {
            let (files, picture) = read.await;
            let _ = view.update(cx, |view, cx| {
                if !files.is_empty() {
                    view.prepare_files(to_id, files);
                } else if let Some((path, width, height, image)) = picture {
                    view.add_files(
                        &to_id,
                        vec![PreparedAttachment { path, preview: Some((width, height, image)) }],
                        0,
                        cx,
                    );
                } else if view.open_chat().is_some_and(|(open, _)| open == to_id) {
                    view.no_files_pasted(by, cx);
                }
            });
        })
        .detach();
    }

    /// The clipboard had neither files nor a picture.
    fn no_files_pasted(&mut self, by: PastedBy, cx: &mut Context<Self>) {
        if by == PastedBy::Menu {
            let told = "Không tìm thấy hình ảnh hoặc tệp nào trong Clipboard";
            cx.emit(WorkspaceEvent::Told(told.to_owned()));
        } else if by == PastedBy::Box {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            self.insert_text(&text.unwrap_or_default(), cx);
        }
    }

    /// Take the whole text out of the box.
    pub(super) fn clear_box(&mut self) {
        self.compose.model.input_message.clear();
        self.compose.shown = None;
    }

    /// Put `text` where the text cursor is.
    fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.take_marked(cx);
        let at = self.compose.cursor_place(cx);
        let typed = &mut self.compose.model.input_message;
        let byte = typed.char_indices().nth(at).map_or(typed.len(), |(byte, _)| byte);
        typed.insert_str(byte, text);
        self.compose.cursor = Some(at + text.chars().count());
        cx.notify();
    }

    pub(super) fn prepare_files(&self, to_id: String, paths: Vec<PathBuf>) {
        send(WorkerCmd::PrepareAttachments { origin: self.stamp(), to_id, paths });
    }

    /// Files were dropped on the window.
    pub(super) fn files_dropped(&mut self, paths: Vec<PathBuf>, at_once: bool, cx: &mut Context<Self>) {
        let Some((to_id, is_group)) = self.open_chat().filter(|_| !paths.is_empty() && self.can_compose(cx)) else {
            return;
        };
        if !at_once {
            return self.prepare_files(to_id, paths);
        }
        if self.is_switching(cx) {
            return;
        }
        let (origin, original_hd) = (self.stamp(), self.compose.original_hd);
        let (caption, mentions) = (String::new(), Vec::new());
        send(WorkerCmd::SendAttachments { origin, to_id, is_group, paths, caption, mentions, original_hd });
        cx.emit(WorkspaceEvent::Told("Đang tải lên và gửi nhanh…".to_owned()));
        self.end_search(cx);
    }

    /// Let files wait in the box of the conversation they were chosen for.
    pub(super) fn add_files(
        &mut self,
        to_id: &str,
        items: Vec<PreparedAttachment>,
        truncated: usize,
        cx: &mut Context<Self>,
    ) {
        let compose = &mut self.compose;
        let previews = &mut compose.previews;
        let (shown, told) = compose.model.queue_files_for(&self.data, to_id, items, truncated, |_, picture| {
            let picture = drawable(picture.clone());
            previews.push(picture.clone());
            picture
        });
        if shown {
            self.focus_box(cx);
        }
        cx.emit(WorkspaceEvent::Told(told));
    }

    pub(super) fn drop_file(&mut self, place: usize, cx: &mut Context<Self>) {
        if place < self.compose.model.pending_attachments.len() {
            self.compose.model.pending_attachments.remove(place);
        }
        cx.notify();
    }

    pub(super) fn drop_files(&mut self, cx: &mut Context<Self>) {
        self.compose.model.pending_attachments.clear();
        cx.notify();
    }

    /// Take the pictures of all waiting files off the graphics card: the screen closes.
    pub fn free_previews(&self, cx: &mut Context<Self>) {
        for picture in self.compose.model.thumbs() {
            cx.drop_image(picture.clone(), None);
        }
    }

    /// Take the pictures of files that no longer wait off the graphics card.
    fn drop_previews(&mut self, cx: &mut Context<Self>) {
        let model = &self.compose.model;
        let waits = |picture: &Arc<RenderImage>| model.thumbs().any(|thumb| Arc::ptr_eq(thumb, picture));
        let (kept, dropped) = std::mem::take(&mut self.compose.previews).into_iter().partition(waits);
        self.compose.previews = kept;
        let dropped: Vec<_> = dropped;
        for picture in dropped {
            cx.drop_image(picture, None);
        }
    }

    /// Start a voice message, or send the one being recorded.
    pub(super) fn voice_clicked(&mut self, cx: &mut Context<Self>) {
        if self.compose.model.voice_recorder.is_some() {
            return self.send_voice(cx);
        }
        match VoiceRecorder::start() {
            Ok(recorder) => {
                self.compose.model.voice_recorder = Some(recorder);
                self.compose.voice_steps = Some(cx.spawn(async move |view, cx| loop {
                    cx.background_executor().timer(VOICE_STEP).await;
                    if view.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }));
                let told = "🔴 Đang thu — bấm Gửi thoại để gửi, X để hủy";
                cx.emit(WorkspaceEvent::Told(told.to_owned()));
            }
            Err(e) => cx.emit(WorkspaceEvent::Failed(format!("Không thu được: {e}"))),
        }
        cx.notify();
    }

    pub(super) fn cancel_voice(&mut self, cx: &mut Context<Self>) {
        self.compose.voice_steps = None;
        if let Some(recorder) = self.compose.model.voice_recorder.take() {
            recorder.cancel();
            cx.emit(WorkspaceEvent::Told("Đã hủy ghi âm".to_owned()));
        }
        cx.notify();
    }

    pub(super) fn send_voice(&mut self, cx: &mut Context<Self>) {
        if self.is_switching(cx) {
            return;
        }
        self.compose.voice_steps = None;
        let Some((to_id, is_group)) = self.open_chat() else { return };
        let Some(recorder) = self.compose.model.voice_recorder.take() else { return };
        cx.notify();
        let record = match recorder.stop_and_encode() {
            Ok(record) => record,
            Err(e) => return cx.emit(WorkspaceEvent::Failed(format!("Không gửi được thoại: {e}"))),
        };
        cx.emit(WorkspaceEvent::Told(format!("⏳ Đang gửi thoại ({}s)…", record.duration_secs)));
        let command = WorkerCmd::SendVoice {
            origin: self.stamp(),
            to_id,
            is_group,
            voice_path: record.path.clone(),
            voice_dir: record.dir.clone(),
            mime: record.mime.clone(),
            duration_secs: record.duration_secs,
        };
        if !hand_over(command) {
            record.cleanup();
            let told = "Không gửi được thoại: worker chưa sẵn sàng";
            return cx.emit(WorkspaceEvent::Failed(told.to_owned()));
        }
        self.end_search(cx);
    }

    /// The server took a message.
    pub(super) fn sent(&mut self, thread_id: &str, message: ChatMessage) -> Changed {
        let stored = self.data.confirm_sent(self.removals.held(), thread_id, message);
        stored.map_or(Changed::Nothing, Changed::One)
    }

    /// A message was not sent: mark it, or give its text back when nothing on screen shows it.
    pub(super) fn send_failed(&mut self, unsent: Unsent, delivery: DeliveryState, error: &str, cx: &mut Context<Self>) {
        crate::logger::log_error("gpui::send", error);
        let failure = self.data.send_failed(self.removals.held(), unsent.thread_id, &unsent.client_id, delivery);
        let SendFailure { outcome, thread_id, elsewhere } = failure;
        let unsent = Unsent { thread_id, ..unsent };
        match outcome {
            FailureOutcome::Marked => {}
            FailureOutcome::NotShown if !unsent.text.trim().is_empty() => self.recover(unsent, cx),
            FailureOutcome::AlreadyConfirmed | FailureOutcome::NotShown => {
                ack_outbox(&unsent.origin.uin, unsent.client_id);
            }
        }
        if elsewhere {
            cx.emit(WorkspaceEvent::Told("Có tin nhắn chưa gửi được ở hội thoại khác".to_owned()));
        }
    }

    fn recover(&mut self, unsent: Unsent, cx: &mut Context<Self>) {
        let compose = &mut self.compose;
        let is_free = compose.model.is_free_for(&self.data, &compose.drafts, &unsent.thread_id);
        let (reply, answer) = tokio::sync::oneshot::channel();
        let kept = unsent.recover(is_free && !self.wiping, &mut compose.recovery, move |event| {
            let _ = reply.send(event);
        });
        if !kept {
            // Its outbox row stays, and the text is offered again at the next start.
            if !is_free {
                cx.emit(WorkspaceEvent::Warned(DRAFT_IN_THE_WAY.to_owned()));
            }
            return;
        }
        cx.spawn(async move |view, cx| {
            if let Ok(GuiEvent::OutboxDraftRecovered { client_id, thread_id, text, result, .. }) = answer.await {
                let _ = view.update(cx, |view, cx| view.recovered(&client_id, &thread_id, &text, result, cx));
            }
        })
        .detach();
    }

    fn recovered(
        &mut self,
        client_id: &str,
        thread_id: &str,
        text: &str,
        result: Result<Recovery, String>,
        cx: &mut Context<Self>,
    ) {
        let restored = matches!(result, Ok(Recovery::Restored));
        let compose = &mut self.compose;
        compose.recovery.finish(client_id, restored);
        match result {
            Ok(Recovery::Occupied) => cx.emit(WorkspaceEvent::Warned(DRAFT_IN_THE_WAY.to_owned())),
            Ok(_) => {}
            Err(e) => {
                crate::logger::log_error("gpui::outbox_recover", &e);
                cx.emit(WorkspaceEvent::Warned(DRAFT_NOT_KEPT.to_owned()));
            }
        }
        if restored {
            let row = compose.model.show_recovered(&self.data, &mut compose.drafts, thread_id, text);
            self.write_draft(DraftWrite::Save(row));
            cx.notify();
        }
    }

    /// An edit did not reach the server.
    pub(super) fn edit_failed(&mut self, failed: FailedEdit, reason: &str, cx: &mut Context<Self>) {
        let stage = failed.stage;
        crate::logger::log_error("gpui::edit", &format!("edit stopped at {stage:?}: {reason}"));
        let is_open = self.data.selected().is_some_and(|open| open.id == failed.thread_id);
        let compose = &mut self.compose;
        let was_editing = compose.model.editing_message.is_some();
        let row = compose.model.return_edit(&self.account.uin, &self.data, &mut compose.drafts, failed);
        if let Some(row) = row {
            self.write_draft(DraftWrite::Save(row));
        } else if is_open && !was_editing {
            self.focus_box(cx);
        }
        cx.emit(WorkspaceEvent::Failed(fail_toast(stage).to_owned()));
    }
}
