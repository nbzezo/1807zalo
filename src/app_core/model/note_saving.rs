//! Saving the open note away from the UI thread, for a frontend that never waits for the disk.
//!
//! A copy of the draft goes to the store; the draft stays in the editor and may change meanwhile.
//! The copy comes back through a slot kept with the notes, so a save is not lost, nor done twice,
//! when the screen that asked for it closes first.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use super::note_board::CardStep;
use super::notes::Notes;
use crate::note_draft::NoteDraft;
use crate::note_jobs::NoteJob;
use crate::personal_notes::{PersonalNote, PersonalNotes};
use crate::store::MessageStore;

type Slot = Arc<Mutex<Option<NoteDraft>>>;

struct Running {
    sent: PersonalNote,
    done: Slot,
}

/// Drafts on their way to the store, by account.
#[derive(Default)]
pub struct Saves(HashMap<String, Running>);

/// How the draft of an account is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    /// Nothing is left to save.
    Saved,
    /// A copy is being stored.
    Running,
    /// Changed since the last save.
    Unsaved,
    /// The last save did not work.
    Failed,
}

/// One draft to store. Dropped without having run, it reports a failure.
pub struct SaveJob {
    draft: Option<NoteDraft>,
    done: Slot,
}

impl SaveJob {
    pub fn run(mut self, store: &MessageStore, root: PathBuf, now_ms: i64) {
        // The draft stays here until it is stored, so that a panic gives it back as well.
        let Some(draft) = self.draft.as_mut() else { return };
        let account = draft.note.account_id.clone();
        let saved = PersonalNotes::new(&store.conn, &account)
            .and_then(|notes| draft.flush_with_files(&account, &notes, &root, now_ms));
        if let Err(error) = saved {
            draft.error = Some(format!("Chưa lưu được ghi chú: {error}"));
        }
        if let Some(draft) = self.draft.take() {
            self.finish(draft);
        }
    }

    fn finish(&self, draft: NoteDraft) {
        *self.done.lock().unwrap_or_else(PoisonError::into_inner) = Some(draft);
    }
}

impl Drop for SaveJob {
    fn drop(&mut self) {
        if let Some(mut draft) = self.draft.take() {
            draft.error = Some("Chưa lưu được ghi chú: chưa mở được dữ liệu trên máy.".into());
            self.finish(draft);
        }
    }
}

impl Notes {
    /// The job that stores the draft of `account` and removes the file copies it no longer needs.
    /// `None` without a draft, and while an earlier job is still running.
    pub fn save_job(&mut self, account: &str) -> Option<SaveJob> {
        if self.saves.0.contains_key(account) {
            return None;
        }
        let draft = self.editor.draft(account)?.clone();
        let done = Slot::default();
        self.saves.0.insert(account.to_owned(), Running { sent: draft.note.clone(), done: done.clone() });
        Some(SaveJob { draft: Some(draft), done })
    }

    /// Take back the copies that were stored since. A failure opens the editor on its draft.
    pub fn settle_saves(&mut self) {
        let finished = |running: &Running| running.done.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mut back = Vec::new();
        self.saves.0.retain(|account, running| match finished(running) {
            Some(done) => {
                back.push((account.clone(), running.sent.clone(), done));
                false
            }
            None => true,
        });
        for (account, sent, done) in back {
            if done.dirty {
                self.editor.open = true;
            } else {
                self.board.stored(&done.note);
            }
            match self.editor.drafts.get_mut(&account) {
                Some(draft) => draft.take_saved(&sent, done),
                None => self.retire(Some(done)),
            }
        }
    }

    /// The accounts with a draft that is not stored yet.
    pub fn unsaved_accounts(&self) -> Vec<String> {
        let drafts = self.editor.drafts.iter().filter(|(_, draft)| draft.dirty).map(|(account, _)| account);
        let mut accounts: Vec<_> = drafts.chain(self.saves.0.keys()).cloned().collect();
        accounts.sort();
        accounts.dedup();
        accounts
    }

    pub fn save_state(&self, account: &str) -> SaveState {
        if self.saves.0.contains_key(account) {
            return SaveState::Running;
        }
        match self.editor.draft(account) {
            Some(draft) if draft.dirty && draft.error.is_some() => SaveState::Failed,
            Some(draft) if draft.dirty => SaveState::Unsaved,
            _ => SaveState::Saved,
        }
    }

    /// "Bỏ thay đổi": drop the draft of `account`. Gives back the job that removes the files only
    /// it had.
    pub fn discard_job(&mut self, account: &str) -> Option<NoteJob> {
        let mut draft = self.editor.drafts.remove(account)?;
        draft.note.attachments.clear();
        draft.dirty = false;
        Some(NoteJob::Cleanup { draft: Box::new(draft), closed_chooser: false })
    }

    /// The write that deletes the open note, which is in the trash, for good. The draft stays until
    /// [`Self::open_deleted`].
    pub fn delete_open_job(&mut self, account: &str) -> CardStep {
        self.board.delete_ask = self.editor.draft(account).map(|draft| draft.note.clone());
        self.board.delete_forever()
    }

    /// The note `id` was deleted for good, or why not. Returns whether it was the open one, which
    /// then is gone or says why not.
    pub fn open_deleted(&mut self, account: &str, id: Option<i64>, result: &Result<(), String>) -> bool {
        if !self.editor.holds(account, id) {
            return false;
        }
        match result {
            Ok(()) => {
                self.editor.drafts.remove(account);
                self.close_editor(account);
            }
            Err(error) => {
                if let Some(draft) = self.editor.drafts.get_mut(account) {
                    draft.error = Some(format!("Không thể xóa: {error}"));
                }
            }
        }
        true
    }

    /// Hand the notes over to the next screen: what it was waiting for from the store will not
    /// come to it.
    pub fn leave_screen(&mut self) {
        self.leave_account();
        self.board.forget_writes();
    }
}
