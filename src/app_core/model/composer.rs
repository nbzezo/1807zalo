//! The message box: its text, reply, edit, tags and waiting files, and the drafts of the other
//! conversations. A frontend owns the cursor and draws; what a key does to the text is here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::app_core::attachments::{merge_into_queue, PreparedAttachment, MAX_PENDING_ATTACHMENTS};
use crate::app_core::model::moved_contacts::Moved;
use crate::app_core::model::threads::ThreadDataState;
use crate::audio::VoiceRecorder;
use crate::chat::{ChatMessage, SidebarMember};
use crate::message_edit::{append, recover, EditFailStage, Place, Recovery};
use crate::outbox::RecoveryBook;
use crate::outgoing_mentions::{draft_tags, of_message, OutgoingMention, MENTION_ALL_UID};
use crate::scheduler::ScheduledMessage;
use crate::store::DraftEntry;
use crate::store_reads::StoreReadKind;
use crate::store_writes::schedule_save_clears_composer;
use crate::thread_draft::{self, DraftChangeLog, DraftMaps, LoadedDrafts, PersistDraft, SwitchPlan};
use crate::ui_core::mention_draft::{extract_active_mention_query, replace_active_mention_in_text, MentionDraft, Tag};

/// The peer is told at most this often that the user types.
const TYPING_EVERY: Duration = Duration::from_millis(3200);

/// The message whose text is being changed. Sending recalls it and sends the new text.
#[derive(Debug, Clone)]
pub struct EditingMessage {
    pub thread_id: String,
    pub is_group: bool,
    pub msg_id: String,
    pub msg_ts: i64,
    pub old_text: String,
    /// What was in the box before, given back when the edit ends.
    pub draft: String,
    /// Tags of `draft`, put back with it.
    pub draft_tags: Vec<Tag>,
}

impl EditingMessage {
    /// The message as shown, or what is known of it.
    fn message(&self, data: &ThreadDataState) -> ChatMessage {
        let thread = data.threads.iter().find(|thread| thread.id == self.thread_id);
        let shown = thread.and_then(|thread| thread.messages.iter().find(|message| message.id == self.msg_id));
        shown.cloned().unwrap_or_else(|| ChatMessage {
            id: self.msg_id.clone(),
            text: self.old_text.clone(),
            ts: self.msg_ts,
            is_outgoing: true,
            ..Default::default()
        })
    }
}

/// A message answered by the draft of the open conversation that is not loaded.
pub struct AwaitedReply {
    thread_id: String,
    msg_id: String,
    asked: bool,
}

/// A file waiting in the strip of the box until the user sends it.
pub struct PendingAttachment<T> {
    pub path: PathBuf,
    /// Original pixel size of an image.
    pub dims: Option<(u32, u32)>,
    pub thumb: Option<T>,
}

/// What waits in a conversation that is not open, until it is opened again.
pub struct Waiting<T> {
    pub files: Vec<PendingAttachment<T>>,
    /// Its microphone is off.
    pub voice: Option<VoiceRecorder>,
}

impl<T> Default for Waiting<T> {
    fn default() -> Self {
        Self { files: Vec::new(), voice: None }
    }
}

/// A scheduled message being changed in the box, and what was typed before it.
pub struct ScheduledEdit {
    /// `None` once the message no longer waits: its text is stored as a new one.
    pub id: Option<i64>,
    draft: String,
    draft_tags: Vec<Tag>,
}

/// The box of the open conversation. `T` is what a frontend draws as the preview of a file.
pub struct Composer<T> {
    pub loading_link_previews: HashSet<String>,
    pub input_message: String,
    pub replying_to: Option<ChatMessage>,
    /// The message a draft answers, while it is being read from the store.
    pub awaited_reply: Option<AwaitedReply>,
    /// Files from the clipboard, a drop, a picker or a screenshot, at most
    /// [`MAX_PENDING_ATTACHMENTS`].
    pub pending_attachments: Vec<PendingAttachment<T>>,
    pub editing_message: Option<EditingMessage>,
    pub scheduled_edit: Option<ScheduledEdit>,
    pub confirmed_mentions: MentionDraft,
    pub dismissed_mention_suggest_for: Option<String>,
    pub composer_mention_selected: usize,
    pub composer_sticker_selected: Option<usize>,
    pub voice_recorder: Option<VoiceRecorder>,
    /// What waits in the other conversations, by their ids.
    pub waiting: HashMap<String, Waiting<T>>,
    pub last_typing_sent_at: Option<(String, Instant)>,
    /// Drafts came before any conversation, so the one that opens first still has to show its own.
    pub awaits_conversation: bool,
}

impl<T> Default for Composer<T> {
    fn default() -> Self {
        Self {
            loading_link_previews: HashSet::new(),
            input_message: String::new(),
            replying_to: None,
            awaited_reply: None,
            pending_attachments: Vec::new(),
            editing_message: None,
            scheduled_edit: None,
            confirmed_mentions: MentionDraft::default(),
            dismissed_mention_suggest_for: None,
            composer_mention_selected: 0,
            composer_sticker_selected: None,
            voice_recorder: None,
            waiting: HashMap::new(),
            last_typing_sent_at: None,
            awaits_conversation: false,
        }
    }
}

/// What the user sends with the box.
#[derive(Debug, Clone)]
pub enum Submit {
    /// There is nothing to send.
    Nothing,
    /// An edit ended without a change.
    EditEnded,
    Files {
        paths: Vec<PathBuf>,
        caption: String,
        mentions: Vec<OutgoingMention>,
    },
    /// Replace a message. The edit goes on until [`Composer::end_edit`], so that nothing is lost
    /// if the worker cannot take it.
    Edit {
        is_group: bool,
        old_msg: ChatMessage,
        text: String,
        mentions: Vec<OutgoingMention>,
    },
    Text {
        text: String,
        quoted: Option<ChatMessage>,
        mentions: Vec<OutgoingMention>,
    },
}

impl<T> Composer<T> {
    /// Whether the send button does something. An empty box ends an edit.
    pub fn can_send(&self) -> bool {
        !self.input_message.trim().is_empty() || !self.pending_attachments.is_empty() || self.editing_message.is_some()
    }

    /// Take what the box of `thread_id` sends. An edit goes first and leaves waiting files alone.
    pub fn submit(&mut self, uin: &str, data: &ThreadDataState, thread_id: &str) -> Submit {
        if !self.can_send() {
            return Submit::Nothing;
        }
        let mentions = self.mentions(uin, thread_id);
        let text = self.input_message.trim().to_owned();
        self.composer_sticker_selected = None;
        let Some(editing) = &self.editing_message else {
            self.input_message.clear();
            if !self.pending_attachments.is_empty() {
                let paths = self.pending_attachments.drain(..).map(|file| file.path).collect();
                return Submit::Files { paths, caption: text, mentions };
            }
            self.awaited_reply = None;
            return Submit::Text { text, quoted: self.replying_to.take(), mentions };
        };
        if editing.thread_id != thread_id {
            self.editing_message = None;
            self.input_message.clear();
            // The reply is kept for the next message.
            return if text.is_empty() { Submit::Nothing } else { Submit::Text { text, quoted: None, mentions } };
        }
        if text.is_empty() || text == editing.old_text.trim() {
            self.end_edit();
            return Submit::EditEnded;
        }
        Submit::Edit { is_group: editing.is_group, old_msg: editing.message(data), text, mentions }
    }

    /// Change the text of `message`. What was typed is put aside.
    pub fn begin_edit(&mut self, uin: &str, thread_id: &str, is_group: bool, message: &ChatMessage) {
        let (draft, draft_tags) = match self.editing_message.take() {
            Some(before) => (before.draft, before.draft_tags),
            None => {
                let draft = std::mem::take(&mut self.input_message);
                self.confirmed_mentions.sync(uin, thread_id, &draft);
                (draft, self.confirmed_mentions.snapshot())
            }
        };
        self.input_message.clone_from(&message.text);
        self.confirmed_mentions.restore(&message.text, self::draft_tags(&message.text, &of_message(message)));
        self.editing_message = Some(EditingMessage {
            thread_id: thread_id.to_owned(),
            is_group,
            msg_id: message.id.clone(),
            msg_ts: message.ts,
            old_text: message.text.clone(),
            draft,
            draft_tags,
        });
    }

    /// End an edit and put back what was typed before it. Returns whether there was one.
    pub fn end_edit(&mut self) -> bool {
        let Some(editing) = self.editing_message.take() else { return false };
        self.confirmed_mentions.restore(&editing.draft, editing.draft_tags);
        self.input_message = editing.draft;
        true
    }

    /// Change a scheduled message in the box, keeping what was typed for [`Self::end_scheduled_edit`].
    pub fn edit_scheduled(&mut self, item: &ScheduledMessage) {
        let (draft, draft_tags) = match self.scheduled_edit.take() {
            Some(before) => (before.draft, before.draft_tags),
            None => (std::mem::take(&mut self.input_message), self.confirmed_mentions.snapshot()),
        };
        self.confirmed_mentions.restore(&item.text, self::draft_tags(&item.text, &item.mentions));
        self.input_message.clone_from(&item.text);
        self.scheduled_edit = Some(ScheduledEdit { id: Some(item.id), draft, draft_tags });
    }

    /// The scheduled message being changed, while it still waits.
    pub fn scheduled_id(&self) -> Option<i64> {
        self.scheduled_edit.as_ref()?.id
    }

    /// The scheduled message `id` was sent or cancelled before its change was stored. What is in the
    /// box would be a new one.
    pub fn scheduled_gone(&mut self, id: i64) {
        if let Some(edit) = self.scheduled_edit.as_mut().filter(|edit| edit.id == Some(id)) {
            edit.id = None;
        }
    }

    /// `text` was stored as a scheduled message, in place of `id` if that waited. It leaves the box
    /// unless it was changed since, or another scheduled message is there by now.
    pub fn scheduled_stored(&mut self, id: Option<i64>, text: &str) {
        if id == self.scheduled_id() {
            if schedule_save_clears_composer(text, &self.input_message) {
                self.input_message.clear();
                self.end_scheduled_edit();
            }
        } else if let Some(edit) = self.scheduled_edit.as_mut().filter(|_| id.is_none()) {
            if schedule_save_clears_composer(text, &edit.draft) {
                edit.draft.clear();
                edit.draft_tags.clear();
            }
        }
    }

    /// What was typed before an edit, while the box holds the text of one.
    fn stash(&mut self) -> Option<(&mut String, &mut Vec<Tag>)> {
        match (&mut self.editing_message, &mut self.scheduled_edit) {
            (Some(edit), _) => Some((&mut edit.draft, &mut edit.draft_tags)),
            (None, Some(edit)) => Some((&mut edit.draft, &mut edit.draft_tags)),
            (None, None) => None,
        }
    }

    /// Put back what was typed before a scheduled message was changed. Returns whether one was.
    pub fn end_scheduled_edit(&mut self) -> bool {
        let Some(edit) = self.scheduled_edit.take() else { return false };
        self.confirmed_mentions.restore(&edit.draft, edit.draft_tags);
        self.input_message = edit.draft;
        true
    }

    /// The members tagged in the text.
    pub fn mentions(&mut self, uin: &str, thread_id: &str) -> Vec<OutgoingMention> {
        self.confirmed_mentions.sync(uin, thread_id, &self.input_message);
        let tags = self.confirmed_mentions.tags();
        tags.filter_map(|(range, id)| OutgoingMention::at_chars(&self.input_message, range, id)).collect()
    }

    /// The name being typed after an `@` before the character `cursor`, unless the user closed its
    /// suggestions.
    pub fn mention_query(&mut self, uin: &str, thread_id: &str, cursor: Option<usize>) -> Option<String> {
        self.confirmed_mentions.sync_at(uin, thread_id, &self.input_message, cursor);
        let head = &self.input_message[..byte_at(&self.input_message, cursor)];
        let (at, query) = extract_active_mention_query(head)?;
        let tagged = self.confirmed_mentions.is_confirmed(head[..at].chars().count(), head.chars().count());
        let closed = self.dismissed_mention_suggest_for.as_deref() == Some(query);
        (!tagged && !closed).then(|| query.to_owned())
    }

    /// Put `name` in place of what is typed after the `@`. Returns the new place of the cursor.
    pub fn confirm_mention(&mut self, cursor: Option<usize>, name: &str, uid: &str) -> Option<usize> {
        let head = &self.input_message[..byte_at(&self.input_message, cursor)];
        let (at, _) = extract_active_mention_query(head)?;
        let start = head[..at].chars().count();
        let (text, next) = replace_active_mention_in_text(&self.input_message, cursor, name)?;
        self.confirmed_mentions.confirm(&text, start, start + 1 + name.chars().count(), uid);
        self.input_message = text;
        self.composer_mention_selected = 0;
        self.dismissed_mention_suggest_for = None;
        Some(next)
    }

    /// Turn the tags that show the name the user knows a member by into the member's name from Zalo:
    /// the group does not know the other one, which may be private. `names` gives both names, the
    /// user's first, of a member the user has a name for.
    pub fn tag_by_zalo_names<'a>(
        &mut self,
        uin: &str,
        thread_id: &str,
        names: impl Fn(&str) -> Option<(&'a str, &'a str)>,
    ) {
        self.confirmed_mentions.sync(uin, thread_id, &self.input_message);
        let mut tags = self.confirmed_mentions.snapshot();
        tags.sort_by_key(|(range, _)| range.start);
        let typed: Vec<char> = self.input_message.chars().collect();
        let (mut text, mut length, mut copied) = (String::new(), 0, 0);
        for (range, uid) in &mut tags {
            text.extend(&typed[copied..range.start]);
            length += range.start - copied;
            copied = range.end;
            let label: String = typed[range.clone()].iter().collect();
            let from_zalo = names(uid).filter(|(own, _)| label.strip_prefix('@') == Some(*own));
            let label = from_zalo.map_or(label, |(_, name)| format!("@{name}"));
            let start = length;
            length += label.chars().count();
            text.push_str(&label);
            *range = start..length;
        }
        text.extend(&typed[copied..]);
        if text != self.input_message {
            self.confirmed_mentions.restore(&text, tags);
            self.input_message = text;
        }
    }

    /// Whether to tell the peer now that the user types.
    pub fn typing_due(&mut self, thread_id: &str, now: Instant) -> bool {
        let last = self.last_typing_sent_at.as_ref();
        if last.is_some_and(|(told, at)| told == thread_id && now.duration_since(*at) < TYPING_EVERY) {
            return false;
        }
        self.last_typing_sent_at = Some((thread_id.to_owned(), now));
        true
    }

    /// Whether files or a recording wait in a conversation that is not open.
    pub fn waits_in(&self, thread_id: &str) -> bool {
        self.waiting.contains_key(thread_id)
    }

    /// Previews of all waiting files, also those of the conversations that are not open.
    pub fn thumbs(&self) -> impl Iterator<Item = &T> {
        let others = self.waiting.values().flat_map(|waiting| &waiting.files);
        self.pending_attachments.iter().chain(others).filter_map(|file| file.thumb.as_ref())
    }

    /// Keep what waits for `thread_id`, which is not open.
    pub(super) fn keep_waiting(&mut self, thread_id: &str, waiting: Waiting<T>) {
        if !waiting.files.is_empty() || waiting.voice.is_some() {
            self.waiting.insert(thread_id.to_owned(), waiting);
        }
    }

    /// Put files back into their conversation, before those that were added there meanwhile.
    pub(super) fn give_back(&mut self, data: &ThreadDataState, thread_id: &str, mut files: Vec<PendingAttachment<T>>) {
        if files.is_empty() {
            return;
        }
        let queue = if is_open(data, thread_id) {
            &mut self.pending_attachments
        } else {
            &mut self.waiting.entry(thread_id.to_owned()).or_default().files
        };
        for file in std::mem::take(queue) {
            if files.iter().all(|kept| kept.path != file.path) {
                files.push(file);
            }
        }
        *queue = files;
    }

    /// Take what waits for `thread_id`, which is not open.
    pub(super) fn take_waiting(&mut self, thread_id: &str) -> Waiting<T> {
        self.waiting.remove(thread_id).unwrap_or_default()
    }

    /// Show what waits in `to` in place of what waits in `from`. A running recording stops.
    fn swap_waiting(&mut self, from: &str, to: &str) {
        let files = std::mem::take(&mut self.pending_attachments);
        let mut voice = self.voice_recorder.take();
        if let Some(recorder) = &mut voice {
            recorder.hold();
        }
        self.keep_waiting(from, Waiting { files, voice });
        let Waiting { files, voice } = self.take_waiting(to);
        (self.pending_attachments, self.voice_recorder) = (files, voice);
    }

    /// Add files that were chosen for `thread_id`, which may not be open any more. Returns whether
    /// the box shows new ones and the words for the user.
    pub fn queue_files_for(
        &mut self,
        data: &ThreadDataState,
        thread_id: &str,
        items: Vec<PreparedAttachment>,
        truncated: usize,
        preview: impl FnMut(&Path, &image::RgbaImage) -> T,
    ) -> (bool, String) {
        if is_open(data, thread_id) {
            let (added, told) = self.queue_files(items, truncated, preview);
            return (added > 0, told);
        }
        if !data.threads.iter().any(|thread| thread.id == thread_id) {
            return (false, "Không thêm được tệp: hội thoại đã chọn không còn trong danh sách".to_owned());
        }
        let mut waiting = self.take_waiting(thread_id);
        let (added, rejected) = add_files(&mut waiting.files, items, truncated, preview);
        self.keep_waiting(thread_id, waiting);
        let mut told = match added {
            0 => "Không có tập tin mới để đính kèm".to_owned(),
            added => format!("Đã giữ {added} tệp ở hội thoại bạn vừa rời — mở lại hội thoại đó để gửi"),
        };
        if rejected > 0 {
            told.push_str(&format!(" (bỏ qua {rejected} tệp vì vượt giới hạn {MAX_PENDING_ATTACHMENTS} tệp)"));
        }
        (false, told)
    }

    /// Add files to the strip, without the ones already there or past the limit. `truncated`
    /// files were dropped before. Returns how many were added and the words for the user.
    pub fn queue_files(
        &mut self,
        items: Vec<PreparedAttachment>,
        truncated: usize,
        preview: impl FnMut(&Path, &image::RgbaImage) -> T,
    ) -> (usize, String) {
        let (added, rejected) = add_files(&mut self.pending_attachments, items, truncated, preview);
        let total = self.pending_attachments.len();
        let told = match (added, rejected) {
            (0, 0) => "Không có tập tin mới để đính kèm".to_owned(),
            (added, 0) => format!("Đã thêm {added} tệp ({total} đang chờ) — nhấn Enter để gửi"),
            (added, over) => {
                format!("Đã thêm {added} tệp, bỏ qua {over} tệp vì vượt giới hạn {MAX_PENDING_ATTACHMENTS} tệp")
            }
        };
        (added, told)
    }

    /// Show the reply kept with a draft. A message that is not loaded has to be read first, see
    /// [`Self::reply_to_read`].
    fn show_reply(&mut self, data: &ThreadDataState, thread_id: &str, reply: Option<String>) {
        (self.replying_to, self.awaited_reply) = (None, None);
        if let Some(msg_id) = reply.filter(|reply| !reply.trim().is_empty()) {
            let thread = data.threads.iter().find(|thread| thread.id == thread_id);
            let loaded = thread.and_then(|thread| thread.messages.iter().find(|message| message.id == msg_id));
            self.replying_to = loaded.cloned();
            if loaded.is_none() {
                self.awaited_reply = Some(AwaitedReply { thread_id: thread_id.to_owned(), msg_id, asked: false });
            }
        }
        self.composer_sticker_selected = None;
    }

    /// What to read from the store for the reply of the draft shown now. Each is given out once.
    pub fn reply_to_read(&mut self) -> Option<StoreReadKind> {
        let awaited = self.awaited_reply.as_mut().filter(|awaited| !awaited.asked)?;
        awaited.asked = true;
        Some(StoreReadKind::ReplyMessage { thread_id: awaited.thread_id.clone(), msg_id: awaited.msg_id.clone() })
    }

    /// The store was read for [`Self::reply_to_read`]. A message that is no longer stored takes the
    /// reply out of the draft. Returns whether the box looks different now.
    pub fn reply_read(
        &mut self,
        drafts: &mut Drafts,
        thread_id: &str,
        msg_id: &str,
        message: Option<ChatMessage>,
    ) -> bool {
        let awaited = |awaited: &mut AwaitedReply| awaited.thread_id == thread_id && awaited.msg_id == msg_id;
        if self.awaited_reply.take_if(awaited).is_none() {
            return false;
        }
        if message.is_none() {
            drafts.draft_reply_map.remove(thread_id);
        }
        self.replying_to = message;
        self.replying_to.is_some()
    }

    /// Whether the box answers a message, which may still have to be read.
    fn has_reply(&self) -> bool {
        self.replying_to.is_some() || self.awaited_reply.is_some()
    }

    /// Take the reply out of the box. Returns the id of its message.
    pub(super) fn take_reply(&mut self) -> Option<String> {
        let shown = self.replying_to.take().map(|message| message.id);
        let awaited = self.awaited_reply.take().map(|awaited| awaited.msg_id);
        shown.or(awaited)
    }

    /// Answer `message` of the open conversation. In a group the box starts with the name of who
    /// wrote it, unless it is there already.
    pub fn reply_to(&mut self, is_group: bool, message: ChatMessage, members: Option<&[SidebarMember]>) {
        if is_group && !message.is_outgoing {
            let sender = message.sender.trim();
            let named = !matches!(sender, "" | "0" | "Tôi" | "Bạn") && !sender.chars().all(|c| c.is_ascii_digit());
            let name = if named {
                sender.to_owned()
            } else {
                let id = crate::chat::sidebar_sender_id(&message);
                let member = id.and_then(|id| members?.iter().find(|member| member.id == id));
                member.map(|member| member.name.clone()).unwrap_or_default()
            };
            let tag = format!("@{name}");
            if !name.is_empty() && !self.input_message.contains(&tag) {
                self.input_message = format!("{tag} {}", self.input_message.trim_start());
            }
        }
        self.replying_to = Some(message);
        self.awaited_reply = None;
    }

    /// Take over the drafts read from the store after `mark`. The open conversation shows the one
    /// it had when the app closed, unless something was typed there meanwhile.
    pub fn take_drafts(
        &mut self,
        data: &ThreadDataState,
        drafts: &mut Drafts,
        loaded: LoadedDrafts,
        log: &DraftChangeLog,
        mark: u64,
    ) {
        let open = data.selected().map(|open| open.id.clone()).unwrap_or_default();
        let known = drafts.of(&open) != Default::default();
        thread_draft::apply_loaded_drafts(&mut drafts.maps(), loaded, log, mark);
        self.awaits_conversation = !known;
        self.show_waiting_draft(data, drafts);
    }

    /// Show the draft of the conversation that opened after the drafts were read, unless something
    /// was typed there meanwhile.
    pub fn show_waiting_draft(&mut self, data: &ThreadDataState, drafts: &mut Drafts) {
        let Some(open) = data.selected().filter(|open| self.awaits_conversation && !open.id.is_empty()) else { return };
        self.awaits_conversation = false;
        if self.input_message.is_empty() && !self.has_reply() && self.editing_message.is_none() {
            let (text, reply) = drafts.of(&open.id);
            self.input_message = text;
            self.show_reply(data, &open.id, reply);
        }
    }

    /// Keep what is typed in the open conversation as its draft: the account or the app is being
    /// left. Returns the draft to store, if there is or was one.
    pub fn put_aside(&mut self, data: &ThreadDataState, drafts: &mut Drafts) -> Option<PersistDraft> {
        self.end_scheduled_edit();
        self.show_waiting_draft(data, drafts);
        let open = data.selected().filter(|open| !open.id.is_empty())?;
        let text = self.editing_message.as_ref().map_or(&self.input_message, |editing| &editing.draft);
        let reply = self.reply_id();
        let nothing = text.trim().is_empty() && reply.is_empty() && drafts.of(&open.id) == Default::default();
        (!nothing).then(|| drafts.keep(&open.id, text, &reply))
    }

    /// Open the conversation `to`, keeping what was typed in `from` as its draft, with its waiting
    /// files and recording. `None` when it
    /// is not in the list.
    pub fn switch(
        &mut self,
        data: &mut ThreadDataState,
        drafts: &mut Drafts,
        from: &str,
        to: &str,
    ) -> Option<Switched> {
        self.end_scheduled_edit();
        self.show_waiting_draft(data, drafts);
        let put_aside = self.editing_message.as_ref().filter(|_| from != to).map(|editing| editing.draft.clone());
        let reply = self.reply_id();
        let ids = data.threads.iter().map(|thread| thread.id.as_str());
        let plan = thread_draft::plan_switch(drafts.maps(), ids, from, to, &self.input_message, put_aside, &reply)?;
        match plan {
            SwitchPlan::Same { index } => {
                data.selected_thread_index = index;
                if data.local_history_failed {
                    data.local_history_request = None;
                }
                Some(Switched::Same)
            }
            SwitchPlan::Switch { index, composer, reply_ref, persist } => {
                data.local_history_request = None;
                self.end_edit();
                self.swap_waiting(from, to);
                data.selected_thread_index = index;
                self.input_message = composer;
                self.show_reply(data, to, reply_ref);
                Some(Switched::Other(persist))
            }
        }
    }

    /// Id of the message the box answers, empty without one.
    pub(super) fn reply_id(&self) -> String {
        let awaited = self.awaited_reply.as_ref().map(|awaited| &awaited.msg_id);
        self.replying_to.as_ref().map(|message| &message.id).or(awaited).cloned().unwrap_or_default()
    }

    /// Whether the box of `thread_id` has nothing that a returned text would be mixed with.
    pub fn is_free_for(&self, data: &ThreadDataState, drafts: &Drafts, thread_id: &str) -> bool {
        if !is_open(data, thread_id) {
            let (text, reply) = drafts.of(thread_id);
            return text.trim().is_empty() && reply.is_none_or(|reply| reply.trim().is_empty());
        }
        match (&self.editing_message, &self.scheduled_edit) {
            (Some(editing), _) => editing.draft.trim().is_empty(),
            (None, Some(editing)) => editing.draft.trim().is_empty() && !self.has_reply(),
            (None, None) => self.input_message.trim().is_empty() && !self.has_reply(),
        }
    }

    /// Show a text just saved as the draft of `thread_id`, after what was typed there meanwhile.
    /// Returns the draft to store.
    pub fn show_recovered(
        &mut self,
        data: &ThreadDataState,
        drafts: &mut Drafts,
        thread_id: &str,
        text: &str,
    ) -> PersistDraft {
        if !is_open(data, thread_id) {
            let (kept, reply) = drafts.of(thread_id);
            return drafts.keep(
                thread_id,
                &thread_draft::merge_text(&kept, text),
                reply.as_deref().unwrap_or_default(),
            );
        }
        let kept = self.stash().map(|(draft, _)| draft);
        let text = match kept {
            Some(draft) => {
                *draft = thread_draft::merge_text(draft, text);
                draft.clone()
            }
            None => {
                self.input_message = thread_draft::merge_text(&self.input_message, text);
                self.input_message.clone()
            }
        };
        PersistDraft { thread_id: thread_id.to_owned(), text, reply_ref: self.reply_id() }
    }

    /// A person is listed under another id now. What the box shows stays; what was kept for their
    /// other id is added to it, or to what waits for them.
    pub(super) fn follow(&mut self, data: &ThreadDataState, drafts: &mut Drafts, moved: &Moved) {
        let Moved { from, to, was_open } = moved;
        let editing = self.editing_message.as_mut().map(|editing| &mut editing.thread_id);
        let awaited = self.awaited_reply.as_mut().map(|awaited| &mut awaited.thread_id);
        editing.into_iter().chain(awaited).filter(|id| *id == from).for_each(|id| to.clone_into(id));
        let unseen = if *was_open { to } else { from };
        let ((text, reply), waiting) = (drafts.of(unseen), self.take_waiting(unseen));
        drafts.forget(from);
        if *was_open || is_open(data, to) {
            drafts.forget(to);
        }
        if !text.trim().is_empty() {
            self.show_recovered(data, drafts, to, &text);
        }
        if is_open(data, to) {
            if !self.has_reply() && reply.is_some() {
                self.show_reply(data, to, reply);
            }
            self.voice_recorder = self.voice_recorder.take().or(waiting.voice);
        } else {
            let (text, kept) = drafts.of(to);
            if let Some(reply) = reply.filter(|_| kept.is_none()) {
                drafts.keep(to, &text, &reply);
            }
            let mut there = self.take_waiting(to);
            there.voice = there.voice.or(waiting.voice);
            self.keep_waiting(to, there);
        }
        self.give_back(data, to, waiting.files);
    }

    /// Give the text of a failed edit back without losing anything already typed. Returns the
    /// draft to store when its conversation is not open.
    pub fn return_edit(
        &mut self,
        uin: &str,
        data: &ThreadDataState,
        drafts: &mut Drafts,
        failed: FailedEdit,
    ) -> Option<PersistDraft> {
        let FailedEdit { thread_id, old_id, text: new_text, mentions, stage } = failed;
        let (saved, reply) = drafts.of(thread_id);
        let stash = self.stash().map(|(draft, _)| draft.clone());
        let place = if !is_open(data, thread_id) {
            Place::Other { draft: &saved }
        } else if let Some(stash) = &stash {
            Place::ActiveEditingOther { stash }
        } else {
            Place::Active { composer: &self.input_message }
        };
        let returned = |text: &str| -> Vec<Tag> {
            let Some(before) = text.strip_suffix(new_text) else { return Vec::new() };
            let at = before.chars().count();
            let tags = draft_tags(new_text, mentions).into_iter();
            tags.map(|(range, id)| (range.start + at..range.end + at, id)).collect()
        };
        match recover(stage, place, new_text) {
            Recovery::ReEnterEdit { composer, stash } => {
                let thread = data.threads.iter().find(|thread| thread.id == thread_id);
                let original = thread
                    .and_then(|thread| Some((thread, thread.messages.iter().find(|message| message.id == old_id)?)));
                let Some((thread, message)) = original else {
                    self.input_message = append(&stash, &composer);
                    return None;
                };
                self.confirmed_mentions.sync(uin, thread_id, &stash);
                let draft_tags = self.confirmed_mentions.snapshot();
                self.confirmed_mentions.restore(&composer, returned(&composer));
                self.input_message = composer;
                self.editing_message = Some(EditingMessage {
                    thread_id: thread_id.to_owned(),
                    is_group: thread.is_group,
                    msg_id: message.id.clone(),
                    msg_ts: message.ts,
                    old_text: message.text.clone(),
                    draft: stash,
                    draft_tags,
                });
                None
            }
            Recovery::Composer(text) => {
                self.confirmed_mentions.sync(uin, thread_id, &self.input_message);
                let tags = self.confirmed_mentions.snapshot().into_iter().chain(returned(&text)).collect();
                self.confirmed_mentions.restore(&text, tags);
                self.input_message = text;
                None
            }
            Recovery::EditStash(text) => {
                if let Some((draft, tags)) = self.stash() {
                    tags.extend(returned(&text));
                    *draft = text;
                }
                None
            }
            Recovery::ThreadDraft(text) => Some(drafts.keep(thread_id, &text, reply.as_deref().unwrap_or_default())),
        }
    }
}

/// An edit the worker could not finish.
pub struct FailedEdit<'a> {
    pub thread_id: &'a str,
    pub old_id: &'a str,
    pub text: &'a str,
    pub mentions: &'a [OutgoingMention],
    pub stage: EditFailStage,
}

/// What [`Composer::switch`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    /// The conversation was open already.
    Same,
    /// Another one is open. The draft of the one left is to be stored.
    Other(Option<PersistDraft>),
}

fn is_open(data: &ThreadDataState, thread_id: &str) -> bool {
    data.selected().map_or("", |open| &open.id) == thread_id
}

/// Add files to a queue, without the ones already there. Returns how many were added and how many
/// were dropped, with the `truncated` ones.
fn add_files<T>(
    queue: &mut Vec<PendingAttachment<T>>,
    items: Vec<PreparedAttachment>,
    truncated: usize,
    mut preview: impl FnMut(&Path, &image::RgbaImage) -> T,
) -> (usize, usize) {
    let mut paths: Vec<PathBuf> = queue.iter().map(|file| file.path.clone()).collect();
    let (mut added, mut rejected) = (0, truncated);
    for item in items {
        let (new, over) = merge_into_queue(&mut paths, vec![item.path.clone()], MAX_PENDING_ATTACHMENTS);
        rejected += over;
        if new == 0 {
            continue;
        }
        added += 1;
        let dims = item.preview.as_ref().map(|(width, height, _)| (*width, *height));
        let thumb = item.preview.map(|(_, _, picture)| preview(&item.path, &picture));
        queue.push(PendingAttachment { path: item.path, dims, thumb });
    }
    (added, rejected)
}

/// Byte of the character `cursor`, or the end.
fn byte_at(text: &str, cursor: Option<usize>) -> usize {
    cursor.and_then(|at| text.char_indices().nth(at)).map_or(text.len(), |(byte, _)| byte)
}

/// Unsent texts of the conversations that are not open.
#[derive(Default)]
pub struct Drafts {
    pub draft_map: HashMap<String, String>,
    /// Message each draft replies to.
    pub draft_reply_map: HashMap<String, String>,
    /// Conversations with a "nháp" mark.
    pub draft_threads: HashSet<String>,
}

impl Drafts {
    pub fn maps(&mut self) -> DraftMaps<'_> {
        DraftMaps { text: &mut self.draft_map, reply: &mut self.draft_reply_map, threads: &mut self.draft_threads }
    }

    /// Text and reply kept for a conversation.
    pub fn of(&self, thread_id: &str) -> (String, Option<String>) {
        thread_draft::load(&self.draft_map, &self.draft_reply_map, thread_id)
    }

    /// Keep a draft. Returns the row to store.
    pub fn keep(&mut self, thread_id: &str, text: &str, reply: &str) -> PersistDraft {
        thread_draft::save(&mut self.maps(), thread_id, text, reply)
    }

    /// All of them, in the form the store has.
    pub fn all(&self) -> LoadedDrafts {
        let ids: HashSet<&String> = self.draft_map.keys().chain(self.draft_reply_map.keys()).collect();
        let entry = |id: &String| {
            let (text, reply) = self.of(id);
            DraftEntry { thread_id: id.clone(), text, reply_ref: reply.unwrap_or_default(), updated_at: 0 }
        };
        LoadedDrafts {
            draft_threads: self.draft_threads.iter().cloned().collect(),
            drafts: ids.into_iter().map(entry).collect(),
        }
    }

    pub fn forget(&mut self, thread_id: &str) {
        self.draft_map.remove(thread_id);
        self.draft_reply_map.remove(thread_id);
        self.draft_threads.remove(thread_id);
    }

    /// Whether the draft of a conversation is the text just sent.
    pub fn is_sent(&self, thread_id: &str, sent: &str) -> bool {
        self.draft_map.get(thread_id).is_some_and(|draft| draft.trim() == sent.trim())
    }
}

/// How a draft changes in the store of an account. While an unsent text is being restored to the
/// same conversation, what the store writer saved for it must survive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftWrite {
    Save(PersistDraft),
    /// Add the text after the restored one.
    Merge(PersistDraft),
    Delete(String),
    /// Delete the draft only if it is the text just sent.
    DeleteSent(String, String),
}

impl DraftWrite {
    /// Store a draft on leaving its conversation.
    pub fn leaving(row: PersistDraft, recovery: &RecoveryBook) -> Self {
        if recovery.pending_for(&row.thread_id) {
            Self::Merge(row)
        } else {
            Self::Save(row)
        }
    }

    /// Forget the draft of a conversation whose text was sent.
    pub fn sent(thread_id: &str, text: &str, recovery: &RecoveryBook) -> Self {
        if recovery.pending_for(thread_id) {
            Self::DeleteSent(thread_id.to_owned(), text.to_owned())
        } else {
            Self::Delete(thread_id.to_owned())
        }
    }

    /// Queue the write for the database of `uin`.
    pub fn queue(self, uin: &str, changes: &mut DraftChangeLog) {
        let (Self::Save(PersistDraft { thread_id, .. })
        | Self::Merge(PersistDraft { thread_id, .. })
        | Self::Delete(thread_id)
        | Self::DeleteSent(thread_id, _)) = &self;
        changes.note_change(thread_id);
        let (db, now) = (crate::store::db_path_for_account(uin), crate::login::unix_now());
        crate::store_jobs::shared().submit(db, "composer::draft", move |store| match self {
            Self::Save(row) => store.set_draft(&row.thread_id, &row.text, &row.reply_ref, now),
            Self::Merge(row) => store.merge_draft(&row.thread_id, &row.text, &row.reply_ref, now),
            Self::Delete(thread_id) => store.delete_draft(&thread_id),
            Self::DeleteSent(thread_id, sent) => store.delete_draft_if_text(&thread_id, &sent).map(|_| ()),
        });
    }
}

/// Someone the user can tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionCandidate {
    /// User ID, `-1` for the whole group; empty in a private chat, which has no tags.
    pub uid: String,
    pub name: String,
    pub avatar: Option<String>,
    pub role: String,
    pub is_all: bool,
}

/// The members of a group with `query` in their name, and the whole group when its name begins so.
/// `saved` gives the name the user knows a member by. It is the one shown; the name from Zalo is found too.
/// It comes first only for "@" and "@All": elsewhere a member is meant, and Enter takes the first.
pub fn group_candidates<'a>(
    query: &str,
    members: Option<&'a [SidebarMember]>,
    saved: impl Fn(&str) -> Option<&'a str>,
) -> Vec<MentionCandidate> {
    let query = query.trim();
    let folded = crate::chat::strip_vn_for_sticker_kw(query);
    let everyone = query.is_empty() || ["all", "tat ca", "nhom"].iter().any(|word| word.starts_with(&folded));
    let all = everyone.then(|| MentionCandidate {
        uid: MENTION_ALL_UID.to_owned(),
        name: "All".to_owned(),
        avatar: None,
        role: "Nhắc cả nhóm (@All)".to_owned(),
        is_all: true,
    });
    let named = members.unwrap_or_default().iter();
    let named = named.map(|member| (member, saved(&member.id).unwrap_or(&member.name)));
    let named = named.filter(|(_, shown)| !shown.trim().is_empty());
    let named = named.filter(|(member, shown)| [*shown, &member.name].iter().any(|name| has_name(name, query, &folded)));
    let named = named.map(|(member, shown)| MentionCandidate {
        uid: member.id.clone(),
        name: shown.to_owned(),
        avatar: member.avatar.clone(),
        role: member.role.clone(),
        is_all: false,
    });
    if "all".starts_with(&folded) {
        all.into_iter().chain(named).collect()
    } else {
        named.chain(all).collect()
    }
}

/// The person of a private chat, when `query` is in their name.
pub fn peer_candidate(query: &str, name: &str, avatar: Option<&str>) -> Option<MentionCandidate> {
    let query = query.trim();
    let fits = !name.is_empty() && has_name(name, query, &crate::chat::strip_vn_for_sticker_kw(query));
    fits.then(|| MentionCandidate {
        uid: String::new(),
        name: name.to_owned(),
        avatar: avatar.map(str::to_owned),
        role: "Bạn bè".to_owned(),
        is_all: false,
    })
}

fn has_name(name: &str, query: &str, folded: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(&query.to_lowercase())
        || crate::chat::strip_vn_for_sticker_kw(name).contains(folded)
}
