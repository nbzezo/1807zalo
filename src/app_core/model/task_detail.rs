//! The detail pane of a task: its editor, saving on its own, and the parts around the form.

use crate::chat::{ChatMessage, Thread};
use crate::note_blocks::{from_markdown, to_markdown, BlockKind, NoteBlock};
use crate::note_message::{is_attachment, MessageImport};
use crate::personal_notes::{ChecklistItem, NoteAttachment};
use crate::personal_tasks::{PersonalTask, RelatedKind, RelatedParty, TaskKind, TaskRepeat};
use crate::shared_reminder::{Repeat, SharedReminder};
use crate::task_editor::{message_quote, TaskEditor, TaskRecovery};
use crate::task_lists::{TaskEvent, TaskEventKind};
use crate::ui_core::note_block_edit::BlockEdit;
use crate::ui_core::note_board::preview;

/// Seconds the pane waits after the last edit before it saves on its own.
const AUTOSAVE_IDLE: f64 = 1.0;
/// Tasks the "Sau việc" chooser offers.
const AFTER_ROWS: usize = 12;

/// Tab under a task's details: the user's comments or the recorded changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EventsTab {
    #[default]
    Comments,
    Activity,
}

impl EventsTab {
    pub const ALL: [(Self, &'static str); 2] = [(Self::Comments, "Bình luận"), (Self::Activity, "Hoạt động")];

    pub fn kind(self) -> TaskEventKind {
        match self {
            Self::Comments => TaskEventKind::Comment,
            Self::Activity => TaskEventKind::Activity,
        }
    }
}

/// What the autosave watches: the task, both time fields and the files.
type Form = (PersonalTask, String, String, Vec<NoteAttachment>);

struct Watched {
    form: Form,
    changed_at: f64,
    /// This form was handed to a save already.
    tried: bool,
}

/// Whether the pane saves on its own now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Autosave {
    Rest,
    /// Look again after this many seconds.
    After(f64),
    Now,
}

/// Put the blocks of a description into `text`; empty blocks alone do not count as one.
pub fn store_blocks(blocks: &[NoteBlock], text: &mut String) {
    let blank = |block: &NoteBlock| block.is_empty() && block.kind == BlockKind::Text;
    if !(text.is_empty() && blocks.iter().all(blank)) {
        *text = to_markdown(blocks);
    }
}

#[derive(Default)]
pub struct TaskDetail {
    pub editor: Option<TaskEditor>,
    /// Unsaved editors of accounts that went away.
    pub recovery: TaskRecovery,
    /// Tells one opening of the pane from the next; answers of the worker carry it.
    pub nonce: u64,
    /// Put the cursor in the title.
    pub focus_title: bool,
    /// "Bỏ thay đổi chưa lưu?" is asked.
    pub confirm_discard: bool,
    /// "Lần lưu trước chưa có kết quả" was closed for the current attempt.
    pub pending_dismissed: bool,
    /// Checklist line to focus.
    pub focus_check: Option<usize>,
    /// "Ẩn mục đã xong" of the checklist.
    pub hide_done: bool,
    description: Option<(u64, Vec<NoteBlock>)>,
    pub description_edit: BlockEdit,
    pub label_query: String,
    pub related_query: String,
    /// Search of the "Sau việc" chooser.
    pub after_query: String,
    /// Comments and activity of the task shown.
    pub events: Option<(i64, Vec<TaskEvent>)>,
    pub events_tab: EventsTab,
    pub comment_text: String,
    /// The task an unsent comment or subtask was typed for.
    typed_for: Option<i64>,
    /// The save on its way was started by the pane itself: it stays open after it.
    pub(super) autosaving: bool,
    /// "Lưu" was asked for while another job ran: it follows that job.
    pub(super) save_waits: bool,
    watched: Option<Watched>,
}

impl TaskDetail {
    /// Show `editor`.
    pub fn install(&mut self, editor: TaskEditor) {
        self.editor = Some(editor);
        self.nonce = self.nonce.wrapping_add(1);
        self.focus_title = true;
        self.save_waits = false;
        self.confirm_discard = false;
        self.pending_dismissed = false;
        self.focus_check = None;
        self.related_query.clear();
        self.label_query.clear();
    }

    /// Whether what is typed below the task belongs to `id`. If not, it is dropped.
    pub(super) fn wrote_for(&mut self, id: Option<i64>) -> bool {
        let same = id.is_some() && self.typed_for == id;
        self.typed_for = id;
        if !same {
            self.comment_text.clear();
            self.after_query.clear();
        }
        same
    }

    /// Close the pane; an unsaved editor waits in [`Self::recovery`].
    pub(super) fn put_aside(&mut self) {
        if let Some(editor) = self.editor.take() {
            self.recovery.retain(editor);
        }
        self.confirm_discard = false;
    }

    /// The account changes: put an unsaved editor aside for its owner.
    pub(super) fn leave_account(&mut self) {
        self.put_aside();
        self.after_query.clear();
        self.events = None;
        self.comment_text.clear();
        self.autosaving = false;
    }

    pub fn open_id(&self) -> Option<i64> {
        self.editor.as_ref().and_then(|editor| editor.task.id)
    }

    /// Whether the editor waits for the save with `token`.
    pub(super) fn sent(&self, token: &str) -> bool {
        let operation = self.editor.as_ref().and_then(|editor| editor.operation.as_ref());
        operation.is_some_and(|(sent, _)| sent == token)
    }

    /// Whether the open (already stored) task should be saved: its form changed and then stayed
    /// still for a moment, and nothing else is going on (`blocked`).
    pub(super) fn autosave(&mut self, editor: &TaskEditor, blocked: bool, now: f64) -> Autosave {
        let form = (editor.task.clone(), editor.start.clone(), editor.due.clone(), editor.file_candidates.clone());
        let watched = match self.watched.take() {
            Some(watched) if watched.form == form => watched,
            _ => Watched { form, changed_at: now, tried: false },
        };
        let watched = self.watched.insert(watched);
        let unready = editor.task.id.is_none() || !editor.dirty() || editor.saving() || self.confirm_discard;
        if blocked || unready || watched.tried {
            return Autosave::Rest;
        }
        let waited = now - watched.changed_at;
        if waited < AUTOSAVE_IDLE {
            return Autosave::After(AUTOSAVE_IDLE - waited);
        }
        watched.tried = true;
        Autosave::Now
    }

    /// The description of the open task as blocks, kept while it is edited. Write the changed
    /// blocks back with its editor.
    pub fn description(&mut self, text: &str) -> &mut Vec<NoteBlock> {
        let nonce = self.nonce;
        let kept = self.description.take().filter(|(owner, blocks)| *owner == nonce && to_markdown(blocks) == text);
        &mut self.description.insert(kept.unwrap_or_else(|| (nonce, from_markdown(text)))).1
    }

    /// Add a checklist line after `index`, or at the end, with the cursor in it.
    pub fn add_check(&mut self, items: &mut Vec<ChecklistItem>, after: Option<usize>) {
        let at = after.map_or(items.len(), |index| (index + 1).min(items.len()));
        items.insert(at, ChecklistItem::default());
        self.focus_check = Some(at);
    }

    /// Events of task `id` in the open tab, newest first; `None` while they are read.
    pub fn shown_events(&self, id: i64) -> Option<Vec<TaskEvent>> {
        let (_, events) = self.events.as_ref().filter(|(shown, _)| *shown == id)?;
        let kind = self.events_tab.kind();
        Some(events.iter().filter(|event| event.kind == kind).cloned().collect())
    }
}

/// Open tasks that task `own` can wait for besides `after` and that match `query`.
pub fn after_choices<'a>(
    own: Option<i64>,
    after: &[i64],
    query: &str,
    tasks: &'a [PersonalTask],
) -> Vec<&'a PersonalTask> {
    let query = query.trim().to_lowercase();
    tasks
        .iter()
        .filter(|task| task.id != own && task.id.is_some_and(|id| !after.contains(&id)))
        .filter(|task| !task.content.state.terminal())
        .filter(|task| own.is_none_or(|own| !task.content.after.contains(&own)))
        .filter(|task| task.content.title.to_lowercase().contains(&query))
        .take(AFTER_ROWS)
        .collect()
}

/// A new appointment at the next time of `reminder`, which `message` of conversation `thread` tells of.
///
/// # Errors
/// The message cannot be linked.
pub fn task_from_reminder(
    account: &str,
    thread: &str,
    message: &ChatMessage,
    reminder: &SharedReminder,
    now_ms: i64,
    threads: &[Thread],
) -> anyhow::Result<PersonalTask> {
    const LENGTH_MS: i64 = 60 * 60 * 1000;
    let mut task = task_from_message(account, thread, message, TaskKind::Appointment, threads)?;
    let start = reminder.next_ms(now_ms);
    let content = &mut task.content;
    if !reminder.title.is_empty() {
        content.title = preview(&reminder.title, 100);
    }
    content.description.clear();
    (content.start_at_ms, content.due_at_ms) = (Some(start), Some(start + LENGTH_MS));
    content.repeat = match reminder.repeat {
        Repeat::Never => TaskRepeat::Once,
        Repeat::Daily => TaskRepeat::Daily,
        Repeat::Weekly => TaskRepeat::Weekly,
        Repeat::Monthly => TaskRepeat::Monthly,
    };
    Ok(task)
}

/// A new task made from `message` of conversation `thread`.
///
/// # Errors
/// The message cannot be linked.
pub fn task_from_message(
    account: &str,
    thread: &str,
    message: &ChatMessage,
    kind: TaskKind,
    threads: &[Thread],
) -> anyhow::Result<PersonalTask> {
    let import = MessageImport::new(account, thread, message, is_attachment(message))?;
    let mut task = PersonalTask::new(account, kind)?;
    let subject = if import.is_file { &import.source.display_name } else { &import.text };
    task.content.title = preview(subject, 100);
    task.content.source_quote = Some(message_quote(subject));
    if let Some(id) = crate::chat::sidebar_sender_id(message) {
        task.related.push(RelatedParty { kind: RelatedKind::Person, id, display_name: message.sender.clone() });
    }
    if let Some(group) = threads.iter().find(|other| other.id == thread && other.is_group) {
        let (id, display_name) = (group.id.clone(), group.name.clone());
        task.related.push(RelatedParty { kind: RelatedKind::Group, id, display_name });
    }
    if import.is_file {
        task.attachments.push(NoteAttachment::Conversation { source: import.source.clone() });
    }
    task.content.description = import.text;
    task.content.source = Some(import.source);
    Ok(task)
}
