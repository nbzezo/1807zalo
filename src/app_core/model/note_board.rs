//! The board of personal notes: what is loaded, what narrows it, and the change behind each
//! button of a card.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use super::withheld::Withheld;

use crate::labels::{matches_any, Label};
use crate::note_filter::{keyboard_target, moved, KeyStep, NoteFilter};
use crate::note_jobs::{CardSaveToast, NoteJob, NoteJobDone};
use crate::note_reminders::ReminderStatus;
use crate::personal_notes::{search_pages, MessageSource, NoteColor, NoteView, PageHit, PersonalNote, PersonalNotes};
use crate::store::MessageStore;
use crate::ui_core::note_board::{contains, page_range, reminder_status_text};

/// Most results "Tìm trong mọi trang" lists.
const SEARCH_LIMIT: usize = 30;
pub const BUSY: &str = "Đang lưu thay đổi trước của ghi chú này. Hãy thử lại sau giây lát.";

/// What a card, its toolbar or the page tree asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardAction {
    Open,
    Restore,
    Unarchive,
    /// Delete for good, after a question.
    Delete,
    Pin,
    Archive,
    /// Move to the trash; undone from the toast.
    Trash,
    Color(NoteColor),
    /// Alt+arrow within the card's group.
    Move(KeyStep),
    /// Make the note a subpage of another one (`None`: a top page).
    Reparent(Option<i64>),
    /// Tick or untick the to-do block at this index.
    Check(usize),
}

/// What narrows the board. A change of it goes back to the first page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Narrowing {
    pub view: NoteView,
    pub query: String,
    pub labels: Vec<i64>,
    pub filter: NoteFilter,
}

impl Default for Narrowing {
    fn default() -> Self {
        Self { view: NoteView::All, query: String::new(), labels: Vec::new(), filter: NoteFilter::default() }
    }
}

impl Narrowing {
    /// Whether a search, label or filter hides some notes of the view.
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty() || !self.labels.is_empty() || self.filter.active_count() > 0
    }

    /// Show only notes with `label` too, or stop asking for it.
    pub fn toggle_label(&mut self, label: i64) {
        let active = self.labels.contains(&label);
        self.labels.retain(|id| *id != label);
        if !active {
            self.labels.push(label);
        }
    }
}

/// The notes of one view with the state of their reminders.
pub type BoardRead = (Vec<PersonalNote>, HashMap<i64, ReminderStatus>);

/// Read the notes of `view`, on any thread.
///
/// # Errors
/// Returns the SQLite error.
pub fn read_board(store: &MessageStore, account: &str, view: NoteView) -> Result<BoardRead> {
    let notes = PersonalNotes::new(&store.conn, account)?;
    let list = notes.list(view, "", &[])?;
    let mut reminders = HashMap::new();
    for id in list.iter().filter(|note| note.reminder.is_some()).filter_map(|note| note.id) {
        if let Some(status) = notes.reminder_status(id, &chrono::Local)? {
            reminders.insert(id, status);
        }
    }
    Ok((list, reminders))
}

/// Ctrl+P "Tìm trong mọi trang".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageSearch {
    pub query: String,
    /// The highlighted result.
    pub pick: usize,
}

impl PageSearch {
    pub fn hits(&self, notes: &[PersonalNote]) -> Vec<PageHit> {
        search_pages(notes, &self.query, SEARCH_LIMIT)
    }

    /// Move the highlight among `count` results.
    pub fn step(&mut self, step: isize, count: usize) {
        self.pick = self.pick.saturating_add_signed(step).min(count.saturating_sub(1));
    }
}

/// What to do about a card action.
pub enum CardStep {
    Nothing,
    Say(&'static str),
    Warn(&'static str),
    /// Hand this to the store writer.
    Write(NoteJob),
}

/// What the user is told about a finished write.
#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    Nothing,
    Done(&'static str),
    /// Done, with "Hoàn tác" back to `before` unless the note changes after `after_revision`.
    Undoable {
        text: &'static str,
        before: Box<PersonalNote>,
        after_revision: i64,
    },
    Failed(String),
}

#[derive(Default)]
pub struct NoteBoard {
    account: String,
    pub loaded: bool,
    /// The notes to show; those of hidden conversations are left out until the PIN is entered.
    pub notes: Vec<PersonalNote>,
    withheld: Withheld<PersonalNote>,
    pub reminders: HashMap<i64, ReminderStatus>,
    pub narrow: Narrowing,
    /// "Danh sách" instead of "Lưới".
    pub list: bool,
    pub page: usize,
    pub error: String,
    pub search: Option<PageSearch>,
    /// Pages folded in the tree.
    pub folded: HashSet<i64>,
    /// The note "Xóa vĩnh viễn" asks about.
    pub delete_ask: Option<PersonalNote>,
    /// Notes with a write on its way. Another write or the editor on the same note waits, so none
    /// starts from the revision about to change.
    writing: HashSet<i64>,
}

impl NoteBoard {
    /// Show the notes of `account`. Returns whether they belong to another one than before.
    pub fn show_account(&mut self, account: &str) -> bool {
        if self.account == account {
            return false;
        }
        self.clear();
        self.account = account.to_owned();
        self.narrow.view = NoteView::All;
        true
    }

    /// Drop the notes and what was typed, for a session that ends.
    pub fn clear(&mut self) {
        self.account.clear();
        self.loaded = false;
        self.notes.clear();
        self.withheld.clear();
        self.reminders.clear();
        self.narrow.query.clear();
        self.narrow.labels.clear();
        self.page = 0;
        self.error.clear();
    }

    /// Show nothing of the conversations `threads`, which wait for their PIN.
    pub fn set_hidden(&mut self, threads: &HashSet<String>) {
        if self.withheld.set_threads(threads, &mut self.notes) {
            let withheld = &self.withheld;
            self.delete_ask.take_if(|note| withheld.covers(note));
        }
    }

    /// What a note put inside note `id` inherits from it.
    pub(super) fn sources_of(&self, id: Option<i64>) -> Vec<MessageSource> {
        let around = self.notes.iter().find(|note| id.is_some() && note.id == id);
        around.map(|note| note.sources().cloned().collect()).unwrap_or_default()
    }

    /// Whether `note` must not be shown before the PIN is entered.
    pub fn is_hidden(&self, note: &PersonalNote) -> bool {
        self.withheld.covers(note)
    }

    pub(super) fn hidden_threads(&self) -> &HashSet<String> {
        self.withheld.threads()
    }

    /// Stop asking for labels that are gone from `catalog`.
    pub fn keep_labels(&mut self, catalog: &[Label]) {
        self.narrow.labels.retain(|id| catalog.iter().any(|label| label.id == *id));
    }

    /// [`read_board`] came back.
    pub fn came(&mut self, read: Result<BoardRead>) {
        self.loaded = true;
        self.withheld.clear();
        match read {
            Ok((notes, reminders)) => {
                self.notes = notes;
                self.reminders = reminders;
                self.error.clear();
            }
            Err(error) => {
                self.notes.clear();
                self.reminders.clear();
                self.error = format!("Không thể tải ghi chú: {error}");
            }
        }
        self.withheld.take_out(&mut self.notes);
    }

    pub fn show_view(&mut self, view: NoteView) {
        self.narrow.view = view;
        self.loaded = false;
    }

    /// Cards of every page, in order. A subpage stays inside its parent until something narrows
    /// the board.
    pub fn cards(&self) -> Vec<&PersonalNote> {
        let narrow = &self.narrow;
        let query = narrow.query.trim().to_lowercase();
        let ids: HashSet<i64> = self.notes.iter().filter_map(|note| note.id).collect();
        self.notes
            .iter()
            .filter(|note| narrow.is_active() || note.parent_id.is_none_or(|parent| !ids.contains(&parent)))
            .filter(|note| matches_any(&note.label_ids, &narrow.labels) && narrow.filter.matches(note))
            .filter(|note| contains(note, &query))
            .collect()
    }

    /// The page shown among `count` cards.
    pub fn page_range(&mut self, count: usize) -> std::ops::Range<usize> {
        page_range(&mut self.page, count)
    }

    /// Whether cards can be put in order: nothing narrows the main view.
    pub fn sortable(&self) -> bool {
        self.narrow.view == NoteView::All && !self.narrow.is_active()
    }

    pub fn reminder_text(&self, note: &PersonalNote) -> Option<String> {
        self.reminders.get(&note.id?).map(|status| reminder_status_text(*status))
    }

    /// Whether the note sits among the pinned ones; `None` when it is not loaded.
    pub fn is_pinned(&self, id: i64) -> Option<bool> {
        self.notes.iter().find(|note| note.id == Some(id)).map(|note| note.pinned)
    }

    /// The answers to the writes on their way will not come.
    pub fn forget_writes(&mut self) {
        self.writing.clear();
    }

    /// `note` was written: its card has the new revision while the board is read again.
    pub fn stored(&mut self, note: &PersonalNote) {
        self.withheld.put_back(&mut self.notes);
        if let Some(card) = self.notes.iter_mut().find(|card| card.id.is_some() && card.id == note.id) {
            card.clone_from(note);
        }
        self.withheld.take_out(&mut self.notes);
        self.loaded = false;
    }

    /// Whether no write of the note is on its way.
    pub fn is_free(&self, id: Option<i64>) -> bool {
        id.is_none_or(|id| !self.writing.contains(&id))
    }

    /// The write behind `action` on `note`; `open` is the note open in the editor.
    pub fn card_action(&mut self, action: CardAction, note: PersonalNote, open: Option<i64>, now_ms: i64) -> CardStep {
        let Some(id) = note.id else {
            return CardStep::Nothing;
        };
        if open == Some(id) {
            return CardStep::Say("Ghi chú này đang mở trong ngăn soạn. Hãy thao tác ở đó.");
        }
        let mut changed = note.clone();
        let mut toast = CardSaveToast::None;
        match action {
            CardAction::Open | CardAction::Move(_) => return CardStep::Nothing,
            CardAction::Delete => {
                self.delete_ask = Some(note);
                return CardStep::Nothing;
            }
            CardAction::Restore => {
                changed.deleted_at_ms = None;
                toast = CardSaveToast::Restored;
            }
            CardAction::Unarchive => {
                changed.archived = false;
                toast = CardSaveToast::Unarchived;
            }
            CardAction::Pin => changed.pinned = !note.pinned,
            CardAction::Archive => {
                changed.archived = true;
                toast = CardSaveToast::Archived;
            }
            CardAction::Trash => {
                changed.deleted_at_ms = Some(now_ms);
                toast = CardSaveToast::Trashed;
            }
            CardAction::Color(color) => changed.color = color,
            CardAction::Reparent(parent) => changed.parent_id = parent,
            CardAction::Check(index) => {
                let mut blocks = note.content_blocks();
                let Some(block) = blocks.get_mut(index) else {
                    return CardStep::Nothing;
                };
                block.checked = !block.checked;
                changed.set_blocks(blocks);
            }
        }
        self.write(id, NoteJob::CardSave { before: Box::new(note), changed: Box::new(changed), toast, now_ms })
    }

    /// "Hoàn tác" of a card action: the note as it was, its reminder included.
    pub fn undo(&mut self, before: PersonalNote, after_revision: i64, open: Option<i64>, now_ms: i64) -> CardStep {
        match before.id {
            None => CardStep::Nothing,
            Some(id) if open == Some(id) => CardStep::Say("Ghi chú này đang mở trong ngăn soạn. Hãy thao tác ở đó."),
            Some(id) => self.write(id, NoteJob::Undo { before: Box::new(before), after_revision, now_ms }),
        }
    }

    /// The answer to [`Self::delete_ask`] is yes.
    pub fn delete_forever(&mut self) -> CardStep {
        match self.delete_ask.take() {
            Some(note) => match note.id {
                Some(id) => self.write(id, NoteJob::DeleteForever { note: Box::new(note) }),
                None => CardStep::Nothing,
            },
            None => CardStep::Nothing,
        }
    }

    fn write(&mut self, id: i64, job: NoteJob) -> CardStep {
        if self.writing.insert(id) {
            CardStep::Write(job)
        } else {
            CardStep::Warn(BUSY)
        }
    }

    /// Put card `dragged` in the place of card `target` of the same group.
    pub fn drop_on(&mut self, dragged: i64, target: i64) -> Option<NoteJob> {
        let pinned = self.is_pinned(dragged)?;
        if self.is_pinned(target) != Some(pinned) {
            return None;
        }
        self.withheld.put_back(&mut self.notes);
        let order = self.order_after(pinned, dragged, target);
        self.withheld.take_out(&mut self.notes);
        order.map(|ids_top_first| NoteJob::Order { ids_top_first })
    }

    /// Put `dragged` in the place of `target` among all notes that are `pinned` or not.
    fn order_after(&mut self, pinned: bool, dragged: i64, target: i64) -> Option<Vec<i64>> {
        let ids: Vec<i64> = self.notes.iter().filter(|note| note.pinned == pinned).filter_map(|note| note.id).collect();
        let from = ids.iter().position(|id| *id == dragged)?;
        let to = ids.iter().position(|id| *id == target)?;
        let order = moved(&ids, from, to);
        let place = |note: &PersonalNote| order.iter().position(|id| Some(*id) == note.id).unwrap_or(usize::MAX);
        self.notes.sort_by_key(|note| (!note.pinned, if note.pinned == pinned { place(note) } else { 0 }));
        Some(order)
    }

    /// Alt+arrow on card `id` of a board with `columns`. Gives back the write and the new place
    /// in the group, counted from 1.
    pub fn move_by_key(&mut self, id: i64, step: KeyStep, columns: usize) -> Option<(NoteJob, usize)> {
        let pinned = self.is_pinned(id)?;
        let shown: Vec<i64> =
            self.cards().into_iter().filter(|note| note.pinned == pinned).filter_map(|note| note.id).collect();
        let from = shown.iter().position(|other| *other == id)?;
        let to = keyboard_target(from, shown.len(), columns, step)?;
        self.drop_on(id, shown[to]).map(|job| (job, to + 1))
    }

    /// A write is back. `current`: it is of the account shown. The caller keeps the draft of a
    /// cleanup; see [`super::notes::Notes::job_came`].
    pub fn job_came(&mut self, done: NoteJobDone, current: bool) -> Told {
        let settled = match &done {
            NoteJobDone::CardSaved { before, .. } => before.id,
            NoteJobDone::Undone { note_id, .. } => Some(*note_id),
            NoteJobDone::DeletedForever { draft, .. } => draft.note.id,
            NoteJobDone::Ordered(_) | NoteJobDone::Cleaned { .. } => None,
        };
        if let Some(id) = settled {
            self.writing.remove(&id);
        }
        if !current {
            return Told::Nothing;
        }
        match done {
            NoteJobDone::Cleaned { .. } => Told::Nothing,
            NoteJobDone::CardSaved { before, toast, saved: Ok(saved) } => {
                self.stored(&saved);
                let undoable = |text| Told::Undoable { text, before, after_revision: saved.revision };
                match toast {
                    CardSaveToast::None => Told::Nothing,
                    CardSaveToast::Restored => Told::Done("Đã khôi phục ghi chú."),
                    CardSaveToast::Unarchived => Told::Done("Đã bỏ lưu trữ ghi chú."),
                    CardSaveToast::Archived => undoable("Đã lưu trữ ghi chú."),
                    CardSaveToast::Trashed => undoable("Đã chuyển ghi chú vào thùng rác."),
                }
            }
            NoteJobDone::CardSaved { saved: Err(error), .. } => {
                Told::Failed(format!("Chưa cập nhật được ghi chú: {error}"))
            }
            NoteJobDone::DeletedForever { result: Ok(()), .. } => {
                self.loaded = false;
                Told::Nothing
            }
            NoteJobDone::DeletedForever { result: Err(error), .. } => Told::Failed(format!("Không thể xóa: {error}")),
            NoteJobDone::Undone { note_id, result } => {
                self.withheld.put_back(&mut self.notes);
                self.notes.retain(|note| note.id != Some(note_id));
                self.withheld.take_out(&mut self.notes);
                self.loaded = false;
                match result {
                    Ok(()) => Told::Done("Đã hoàn tác."),
                    Err(error) => Told::Failed(format!("Chưa hoàn tác được: {error}")),
                }
            }
            NoteJobDone::Ordered(result) => {
                self.loaded = false;
                result.map_or_else(|error| Told::Failed(format!("Chưa lưu được thứ tự: {error}")), |()| Told::Nothing)
            }
        }
    }
}
