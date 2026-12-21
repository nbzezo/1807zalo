//! Personal-note writes of the GUI that run on the store writer thread.
//!
//! A [`NoteJob`] runs in the database of the account it names and gives back a
//! [`NoteJobDone`] carrying everything the GUI needs to react (the saved note for the undo
//! toast, the draft whose file copies still need a cleanup). Drafts move into the job and come
//! back in the outcome; [`LostJob`] keeps a copy only to report a job that never ran.

use std::path::Path;

use anyhow::{anyhow, bail, Result};

use crate::note_draft::NoteDraft;
use crate::personal_notes::{PersonalNote, PersonalNotes};
use crate::store::MessageStore;

/// Which toast a card save shows when it is back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardSaveToast {
    None,
    Restored,
    Unarchived,
    Archived,
    Trashed,
}

/// One personal-note write.
pub enum NoteJob {
    /// Store a card change (`changed`) of the note that read `before`.
    CardSave { before: Box<PersonalNote>, changed: Box<PersonalNote>, toast: CardSaveToast, now_ms: i64 },
    /// Put `before` back unless the note changed after `after_revision`.
    Undo { before: Box<PersonalNote>, after_revision: i64, now_ms: i64 },
    /// New top-first order of one board group.
    Order { ids_top_first: Vec<i64> },
    /// Delete a note from the trash, then its file copies.
    DeleteForever { note: Box<PersonalNote> },
    /// Remove the file copies a draft left behind. `closed_chooser`: the copies come from a
    /// file pick whose note was closed meanwhile (nothing was saved), which a failure says.
    Cleanup { draft: Box<NoteDraft>, closed_chooser: bool },
}

/// The outcome of one [`NoteJob`]; errors are the user-facing text of the old messages.
pub enum NoteJobDone {
    CardSaved { before: Box<PersonalNote>, toast: CardSaveToast, saved: Result<Box<PersonalNote>, String> },
    Undone { note_id: i64, result: Result<(), String> },
    Ordered(Result<(), String>),
    /// `draft` holds the copies still to clean when `cleanup_warning` is set.
    DeletedForever { draft: Box<NoteDraft>, result: Result<(), String> },
    Cleaned { draft: Box<NoteDraft> },
}

/// Run `job` for `account` against `store`, with note files under `files_root`.
pub fn run(job: NoteJob, store: &MessageStore, account: &str, files_root: &Path) -> NoteJobDone {
    let notes = PersonalNotes::new(&store.conn, account);
    match job {
        NoteJob::CardSave { before, changed, toast, now_ms } => {
            let saved = notes.and_then(|notes| notes.save(&changed, now_ms)).map(Box::new).map_err(|e| e.to_string());
            NoteJobDone::CardSaved { before, toast, saved }
        }
        NoteJob::Undo { before, after_revision, now_ms } => {
            let note_id = before.id.unwrap_or_default();
            let result = notes.and_then(|notes| undo(&notes, *before, after_revision, now_ms));
            NoteJobDone::Undone { note_id, result: result.map_err(|e| e.to_string()) }
        }
        NoteJob::Order { ids_top_first } => {
            NoteJobDone::Ordered(notes.and_then(|notes| notes.set_order(&ids_top_first)).map_err(|e| e.to_string()))
        }
        NoteJob::DeleteForever { note } => {
            let mut draft = Box::new(NoteDraft::new((*note).clone()));
            let result = (|| -> Result<()> {
                let notes = notes?;
                let id = note.id.ok_or_else(|| anyhow!("Ghi chú chưa được lưu"))?;
                notes.delete_permanently(id, note.revision)?;
                draft.discard_files(&notes, files_root);
                Ok(())
            })();
            NoteJobDone::DeletedForever { draft, result: result.map_err(|e| e.to_string()) }
        }
        NoteJob::Cleanup { mut draft, closed_chooser } => {
            match notes {
                Ok(notes) => draft.cleanup_files(&notes, files_root),
                Err(_) => draft.cleanup_warning = Some(cleanup_retry_warning().into()),
            }
            if closed_chooser && draft.cleanup_warning.is_some() {
                draft.cleanup_warning = Some(cleanup_retry_warning().into());
            }
            NoteJobDone::Cleaned { draft }
        }
    }
}

fn undo(notes: &PersonalNotes<'_>, before: PersonalNote, after_revision: i64, now_ms: i64) -> Result<()> {
    let id = before.id.ok_or_else(|| anyhow!("Ghi chú chưa được lưu"))?;
    let current = notes.load(id)?.ok_or_else(|| anyhow!("Ghi chú không còn tồn tại"))?;
    if current.revision != after_revision {
        bail!("Ghi chú đã thay đổi sau thao tác này");
    }
    let mut restored = before;
    restored.revision = current.revision;
    notes.save(&restored, now_ms)?;
    Ok(())
}

/// Warning kept on a draft whose cleanup could not run, or whose copies came from a closed
/// file pick.
pub fn cleanup_retry_warning() -> &'static str {
    "Chưa dọn được bản sao từ lượt chọn tệp đã đóng. Hãy thử dọn lại."
}

/// The draft to keep for a later "Thử dọn tệp lại" when a cleanup job could not run at all:
/// the copy taken before it was queued, marked with [`cleanup_retry_warning`].
pub fn draft_kept_after_failed_job(mut fallback: NoteDraft) -> NoteDraft {
    fallback.cleanup_warning = Some(cleanup_retry_warning().into());
    fallback
}

/// What a [`NoteJob`] reports when it never ran (the database did not open or the job failed
/// on the writer): taken before the job is queued, since the job owns its draft.
pub struct LostJob(LostKind);

enum LostKind {
    CardSave { before: Box<PersonalNote>, toast: CardSaveToast },
    Undo { note_id: i64 },
    Order,
    DeleteForever { note: Box<PersonalNote> },
    Cleanup { draft: Box<NoteDraft> },
}

impl LostJob {
    pub fn of(job: &NoteJob) -> Self {
        Self(match job {
            NoteJob::CardSave { before, toast, .. } => LostKind::CardSave { before: before.clone(), toast: *toast },
            NoteJob::Undo { before, .. } => LostKind::Undo { note_id: before.id.unwrap_or_default() },
            NoteJob::Order { .. } => LostKind::Order,
            NoteJob::DeleteForever { note } => LostKind::DeleteForever { note: note.clone() },
            NoteJob::Cleanup { draft, .. } => LostKind::Cleanup { draft: draft.clone() },
        })
    }

    /// The outcome to apply instead, with `error` as the failure. A cleanup draft is kept for
    /// a later retry.
    pub fn into_done(self, error: String) -> NoteJobDone {
        match self.0 {
            LostKind::CardSave { before, toast } => NoteJobDone::CardSaved { before, toast, saved: Err(error) },
            LostKind::Undo { note_id } => NoteJobDone::Undone { note_id, result: Err(error) },
            LostKind::Order => NoteJobDone::Ordered(Err(error)),
            LostKind::DeleteForever { note } => {
                NoteJobDone::DeletedForever { draft: Box::new(NoteDraft::new(*note)), result: Err(error) }
            }
            LostKind::Cleanup { draft } => {
                NoteJobDone::Cleaned { draft: Box::new(draft_kept_after_failed_job(*draft)) }
            }
        }
    }
}
