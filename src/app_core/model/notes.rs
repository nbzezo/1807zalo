//! Personal notes: the board, the editor, the message or file on its way into a note, reminders
//! and desktop notes, with the rules that join them.

use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;

use super::note_board::{CardAction, CardStep, NoteBoard, Told};
use super::note_editor::NoteEditor;
use super::note_files::FileChooser;
use super::note_reminders::{ReminderPopup, Reminders};
use super::note_saving::SaveState;
use super::note_saving::Saves;
use super::note_stickies::Stickies;
use super::withheld::FromConversation;
use crate::note_draft::NoteDraft;
use crate::note_history::{HistoryRequest, HistorySelection, HistoryWork};
use crate::note_jobs::NoteJobDone;
use crate::note_message::{ImportRecovery, MessageImport};
use crate::note_reminder_work::{ReminderPreview, ReminderRequest};
use crate::note_reminders::{NoteReminderClaim, ReminderStatus, ReminderTarget};
use crate::personal_notes::{NoteView, PersonalNote, PersonalNotes};
use crate::store::MessageStore;
use crate::ui_core::navigation::Page;
use crate::ui_core::note_board::contains;

/// Most notes "Thêm vào ghi chú" lists.
pub const IMPORT_ROWS: usize = 48;
const DISCARD_NOT_OPENED: &str = "Chưa mở được dữ liệu để bỏ bản nháp. Hãy thử lại.";

/// "Thêm vào ghi chú": a message waiting for the note it goes into.
pub struct NoteImport {
    pub import: MessageImport,
    notes: Vec<PersonalNote>,
    pub query: String,
    pub error: String,
    /// Put the cursor in the text.
    pub focus: bool,
    pub initial_text: String,
    /// "Bỏ phần nội dung vừa sửa?" is asked.
    pub asks_discard: bool,
    pub nonce: u64,
    editor_was_open: bool,
    pub previous_page: Page,
}

/// How the user leaves "Thêm vào ghi chú".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// Close it; edited text asks first.
    Close,
    /// Close it and drop the edited text.
    Discard,
}

impl NoteImport {
    pub fn is_edited(&self) -> bool {
        self.import.text != self.initial_text
    }

    /// The notes to choose from that match the search.
    pub fn matches(&self) -> Vec<&PersonalNote> {
        let query = self.query.trim().to_lowercase();
        self.notes.iter().filter(|note| contains(note, &query)).collect()
    }

    /// The note `id` of those to choose from.
    pub fn target(&self, id: Option<i64>) -> Option<&PersonalNote> {
        self.notes.iter().find(|note| note.id == id)
    }

    /// Whether it closes now; otherwise it asks about the edited text.
    pub fn leave(&mut self, how: Leave) -> bool {
        self.asks_discard = how == Leave::Close && self.is_edited();
        !self.asks_discard
    }
}

/// Notes a message can be added to: the board and the archive.
///
/// # Errors
/// Returns the SQLite error.
pub fn read_import_targets(store: &MessageStore, account: &str) -> Result<Vec<PersonalNote>> {
    let notes = PersonalNotes::new(&store.conn, account)?;
    let mut list = notes.list(NoteView::All, "", &[])?;
    list.extend(notes.list(NoteView::Archive, "", &[])?);
    Ok(list)
}

#[derive(Default)]
pub struct Notes {
    pub board: NoteBoard,
    pub editor: NoteEditor,
    pub import: Option<NoteImport>,
    pub import_recovery: ImportRecovery,
    /// Notes of hidden conversations that could not be stored.
    aside: Vec<NoteDraft>,
    import_nonce: u64,
    pub chooser: Option<FileChooser>,
    pub history_work: HistoryWork,
    pub reminders: Reminders,
    pub stickies: Stickies,
    /// Drafts whose file copies could not be removed yet.
    pub cleanup: Vec<NoteDraft>,
    pub(super) saves: Saves,
}

/// Store what [`Notes::were_wiped`] gave back.
///
/// # Errors
/// The first note that could not be stored.
pub fn store_anew(notes: &PersonalNotes<'_>, typed: &[PersonalNote], now_ms: i64) -> Result<()> {
    typed.iter().try_for_each(|note| notes.save(note, now_ms).map(drop))
}

impl Notes {
    /// Keep a draft that is done only while it has file copies left to remove.
    pub(super) fn retire(&mut self, draft: Option<NoteDraft>) {
        self.cleanup.extend(draft.filter(|draft| draft.cleanup_warning.is_some()));
    }

    /// Show the board of `account`, with the draft it left behind.
    pub fn show_account(&mut self, account: &str) {
        if self.board.show_account(account) {
            self.editor.resume(account);
        }
    }

    /// Show nothing of the conversations `threads`, which wait for their PIN. A message of them on its
    /// way into a note is put aside. Returns whether the open note is one of theirs; the caller stores
    /// and closes it.
    pub fn set_hidden(&mut self, account: &str, threads: &HashSet<String>) -> bool {
        self.board.set_hidden(threads);
        if let Some(pending) = self.import.take_if(|pending| threads.contains(&pending.import.source.thread_id)) {
            self.end_import(&pending);
            self.import_recovery.retain(pending.import, pending.initial_text);
        }
        if let Some(pending) = self.import.as_mut() {
            pending.notes.retain(|note| !note.is_from(threads));
        }
        let Some(draft) = self.editor.draft(account) else {
            let shown = |draft: &NoteDraft| draft.note.account_id == account && !self.board.is_hidden(&draft.note);
            if let Some(at) = self.aside.iter().position(shown) {
                let draft = self.aside.remove(at);
                self.editor.drafts.insert(account.to_owned(), draft);
            }
            return false;
        };
        if !self.board.is_hidden(&draft.note) {
            return false;
        }
        let open = self.editor.open;
        if self.save_state(account) == SaveState::Failed {
            self.aside.extend(self.editor.drafts.remove(account));
        }
        open
    }

    /// Whether something typed waits where the user does not see it: for its account or for the PIN.
    pub fn holds_unseen(&self) -> bool {
        self.import_recovery.has_pending() || !self.aside.is_empty()
    }

    /// Whether the draft of `account` must not be shown before the PIN is entered.
    pub fn draft_is_hidden(&self, account: &str) -> bool {
        self.editor.draft(account).is_some_and(|draft| self.board.is_hidden(&draft.note))
    }

    /// The conversations that wait for their PIN.
    pub fn hidden_threads(&self) -> &HashSet<String> {
        self.board.hidden_threads()
    }

    /// A message `account` left on its way into a note, unless it waits for the PIN. One that did
    /// comes back once the page is shown (`on_page`).
    pub fn recovered_import(&mut self, account: &str, on_page: bool) -> Option<(MessageImport, String)> {
        let hidden = self.board.hidden_threads();
        self.import_recovery.take_shown(account, on_page, |import| hidden.contains(&import.source.thread_id))
    }

    /// The session ends. Drafts and an edited message stay for their owner.
    pub fn leave_account(&mut self) {
        self.reminders.leave_account();
        self.close_chooser();
        if let Some(pending) = self.import.take() {
            self.import_recovery.retain(pending.import, pending.initial_text);
        }
        self.editor.leave_account();
        self.board.clear();
    }

    /// The stored notes of `account` were deleted. Only what was typed and not stored yet is left, as
    /// a new note. Gives back those that were typed on the desktop, for [`store_anew`].
    #[must_use]
    pub fn were_wiped(&mut self, account: &str) -> Vec<PersonalNote> {
        self.settle_saves();
        for draft in self.aside.iter_mut().filter(|draft| draft.note.account_id == account) {
            draft.note.begin_anew();
            draft.error = None;
        }
        let typed = self.editor.drafts.get_mut(account).filter(|draft| draft.dirty);
        let open = typed.as_ref().and_then(|draft| draft.note.id);
        if let Some(draft) = typed {
            draft.note.begin_anew();
            draft.error = None;
        } else {
            self.editor.drafts.remove(account);
        }
        self.stickies.were_wiped(account, open)
    }

    pub fn close_chooser(&mut self) {
        self.history_work.cancel();
        self.chooser = None;
    }

    /// Whether the file chooser is open for a task.
    pub fn chooses_for_task(&self) -> bool {
        self.chooser.as_ref().is_some_and(|chooser| chooser.task)
    }

    /// Open `note` in the editor. The draft open before is saved already; when it is this very
    /// note and `note` was read before that save, the draft stays.
    pub fn edit(&mut self, account: &str, mut note: PersonalNote) {
        self.close_chooser();
        let same = |draft: &NoteDraft| draft.note.account_id == account && draft.note.id == note.id;
        if let Some(at) = self.aside.iter().position(same).filter(|_| note.id.is_some()) {
            let kept = self.aside.remove(at);
            let previous = self.editor.show(account, note);
            self.editor.drafts.insert(account.to_owned(), kept);
            return self.retire(previous);
        }
        if note.id.is_none() && note.inherited.is_empty() {
            note.inherited = self.board.sources_of(note.parent_id);
        }
        let newer = |draft: &&NoteDraft| draft.note.id == note.id && draft.note.revision > note.revision;
        let note = self.editor.draft(account).filter(newer).map_or(note.clone(), |draft| draft.note.clone());
        let previous = self.editor.show(account, note);
        self.retire(previous);
    }

    /// Close the editor; a draft that is not saved stays for later.
    pub fn close_editor(&mut self, account: &str) {
        let draft = self.editor.close(account);
        self.retire(draft);
    }

    /// The task editor takes the place of the note editor.
    pub fn suspend_editor(&mut self) {
        self.editor.suspend();
        self.close_chooser();
    }

    /// The draft of `account` became a task.
    pub fn drop_draft(&mut self, account: &str) {
        let draft = self.editor.drafts.remove(account);
        self.retire(draft);
    }

    /// Save the draft of `account`. A failure opens the editor on it.
    pub fn save(&mut self, account: &str, store: Result<MessageStore>, root: &Path, now_ms: i64) -> bool {
        let saved = self.editor.save(account, store, root, now_ms);
        if saved {
            self.board.loaded = false;
        }
        saved
    }

    /// "Bỏ thay đổi": drop the draft with the files it copied. Returns whether it is gone.
    pub fn discard(&mut self, account: &str, store: Result<MessageStore>, root: &Path) -> bool {
        let dropped = store.and_then(|store| {
            let notes = PersonalNotes::new(&store.conn, account)?;
            if let Some(mut draft) = self.editor.drafts.remove(account) {
                draft.discard_files(&notes, root);
                self.retire(Some(draft));
            }
            Ok(())
        });
        if dropped.is_err() {
            self.editor.file_error = DISCARD_NOT_OPENED.into();
        }
        dropped.is_ok()
    }

    /// Delete the open note, which is in the trash, for good. Returns whether it is gone.
    pub fn delete_open(&mut self, account: &str, store: Result<MessageStore>, root: &Path) -> bool {
        let Some(mut draft) = self.editor.drafts.remove(account) else {
            return false;
        };
        let deleted = store.and_then(|store| {
            let id = draft.note.id.ok_or_else(|| anyhow::anyhow!("Ghi chú chưa được lưu"))?;
            let notes = PersonalNotes::new(&store.conn, account)?;
            notes.delete_permanently(id, draft.note.revision)?;
            draft.discard_files(&notes, root);
            Ok(())
        });
        match deleted {
            Ok(()) => {
                self.retire(Some(draft));
                self.board.loaded = false;
                true
            }
            Err(error) => {
                draft.error = Some(format!("Không thể xóa: {error}"));
                self.editor.drafts.insert(account.to_owned(), draft);
                false
            }
        }
    }

    fn open_note(&self, account: &str) -> Option<i64> {
        self.editor.draft(account).and_then(|draft| draft.note.id)
    }

    /// The write behind a button of the card of `note`.
    pub fn card_action(&mut self, account: &str, action: CardAction, note: PersonalNote, now_ms: i64) -> CardStep {
        let open = self.open_note(account);
        self.board.card_action(action, note, open, now_ms)
    }

    /// "Hoàn tác" of a card action.
    pub fn undo(&mut self, before: PersonalNote, after_revision: i64, now_ms: i64) -> CardStep {
        let open = self.open_note(&before.account_id);
        self.board.undo(before, after_revision, open, now_ms)
    }

    /// Page `id` was dropped on `parent` (`None`: the top level) in the tree.
    pub fn move_page(&mut self, account: &str, id: i64, parent: Option<i64>, now: u64, now_ms: i64) -> CardStep {
        if let Some(parent) = parent {
            self.board.folded.remove(&parent);
        }
        if let Some(draft) = self.editor.drafts.get_mut(account).filter(|draft| draft.note.id == Some(id)) {
            draft.note.parent_id = parent;
            draft.note.inherited = self.board.sources_of(parent);
            draft.changed(now);
            return CardStep::Nothing;
        }
        let Some(note) = self.board.notes.iter().find(|note| note.id == Some(id)).cloned() else {
            return CardStep::Nothing;
        };
        self.card_action(account, CardAction::Reparent(parent), note, now_ms)
    }

    /// A write of the board is back. `current`: it is of the account shown. File copies left to
    /// remove are kept whichever account is open.
    pub fn job_came(&mut self, done: NoteJobDone, current: bool) -> Told {
        if let NoteJobDone::Cleaned { draft } | NoteJobDone::DeletedForever { draft, result: Ok(()) } = &done {
            let draft = NoteDraft::clone(draft);
            self.retire(Some(draft));
        }
        self.board.job_came(done, current)
    }

    /// Open "Thêm vào ghi chú" with `import`, over the notes page.
    pub fn begin_import(
        &mut self,
        import: MessageImport,
        initial_text: String,
        targets: Result<Vec<PersonalNote>>,
        previous_page: Page,
    ) {
        self.close_chooser();
        let error = if targets.is_err() {
            "Chưa tải được danh sách ghi chú. Đóng và thử lại để chọn ghi chú có sẵn.".into()
        } else {
            String::new()
        };
        self.import_nonce = self.import_nonce.wrapping_add(1);
        self.import = Some(NoteImport {
            import,
            notes: targets.unwrap_or_default(),
            query: String::new(),
            error,
            focus: true,
            initial_text,
            asks_discard: false,
            nonce: self.import_nonce,
            editor_was_open: self.editor.open,
            previous_page,
        });
        self.editor.open = true;
    }

    /// `pending` was closed without a note.
    pub fn end_import(&mut self, pending: &NoteImport) {
        self.editor.open = pending.editor_was_open;
    }

    /// Whether an edited message keeps the user on the notes page; the dialog then asks about it.
    pub fn import_holds(&mut self) -> bool {
        let Some(pending) = self.import.as_mut().filter(|pending| pending.is_edited()) else {
            return false;
        };
        pending.asks_discard = true;
        pending.error =
            "Chọn ghi chú để lưu nội dung vừa sửa, hoặc bấm Bỏ thay đổi rồi thực hiện lại thao tác rời đi.".into();
        self.editor.open = true;
        true
    }

    /// Whether an answer about the stored files is for the chooser on screen.
    pub fn accepts_history(&self, request: &HistoryRequest, account: &str) -> bool {
        self.chooser.as_ref().is_some_and(|chooser| {
            chooser.account == request.account && self.history_work.accepts(request, account, chooser.nonce)
        })
    }

    /// Attach the file chosen in the history to the open note.
    ///
    /// # Errors
    /// Why the file cannot be attached.
    pub fn attach_history(
        &mut self,
        account: &str,
        nonce: u64,
        selection: HistorySelection,
        threads: &[crate::chat::Thread],
        now_ms: u64,
    ) -> Result<()> {
        let import = selection.validate_live(account, nonce, threads)?;
        let draft = self
            .editor
            .drafts
            .get_mut(account)
            .ok_or_else(|| anyhow::anyhow!("Không còn bản nháp. Hãy mở lại ghi chú."))?;
        let before = draft.note.clone();
        import.apply(&mut draft.note)?;
        if draft.note != before {
            draft.changed(now_ms);
        }
        Ok(())
    }

    /// The due reminders came. Shows the first one if `may_show`, and gives back those that were
    /// shown before and only need their receipt written.
    pub fn reminders_came(
        &mut self,
        request: &ReminderRequest,
        pending: Vec<ReminderPreview>,
        may_show: bool,
        now: f64,
    ) -> Vec<NoteReminderClaim> {
        let mut receipts = Vec::new();
        for preview in pending {
            let claim = &preview.claim;
            let status = ReminderStatus::Pending(claim.claimed_at_ms);
            if claim.target == ReminderTarget::Note
                && self.board.notes.iter().any(|note| note.id == Some(claim.item_id))
                && self.board.reminders.insert(claim.item_id, status) != Some(status)
            {
                self.board.loaded = false;
            }
            if !self.reminders.needs_display(claim) {
                receipts.push(preview.claim);
            } else if may_show && self.reminders.popup.is_none() && self.reminders.work.activation(request).is_none() {
                self.reminders.popup = Some(ReminderPopup { request: request.clone(), preview, shown_at: now });
            }
        }
        receipts
    }

    /// The receipt of a reminder is written: its note shows the next one.
    pub fn reminder_acknowledged(&mut self, claim: &NoteReminderClaim) {
        if claim.target == ReminderTarget::Note {
            self.board.reminders.remove(&claim.item_id);
            self.board.loaded = false;
        }
    }

    /// What a reminder is about is open: leave the dialogs it was opened over.
    pub fn reminder_opened(&mut self) {
        self.import = None;
        self.close_chooser();
        self.reminders.finish();
    }
}
