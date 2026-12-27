//! Account-owned autosave state; failed commits never replace the user's draft.
use crate::note_files::NoteFiles;
use crate::personal_notes::{title_without_icon, NoteAttachment, PersonalNote, PersonalNotes};
use anyhow::{bail, Result};

pub const AUTOSAVE_DELAY_MS: u64 = 650;

#[derive(Clone)]
pub struct NoteDraft {
    pub note: PersonalNote,
    pub dirty: bool,
    pub error: Option<String>,
    edited_at_ms: u64,
    file_candidates: Vec<NoteAttachment>,
    pub cleanup_warning: Option<String>,
    /// The title as it was last taken from the text, without the icon. `None` once the user gave the
    /// note one of their own.
    text_title: Option<String>,
}

impl NoteDraft {
    pub fn new(note: PersonalNote) -> Self {
        Self {
            file_candidates: note.attachments.clone(),
            cleanup_warning: None,
            text_title: Some(title_without_icon(&note.title).to_owned())
                .filter(|title| title.is_empty() || note.is_titled_by_text()),
            note,
            dirty: false,
            error: None,
            edited_at_ms: 0,
        }
    }

    pub fn add_attachment(&mut self, attachment: NoteAttachment, now_ms: u64) {
        self.file_candidates.push(attachment.clone());
        self.note.attachments.push(attachment);
        self.changed(now_ms);
    }

    /// Keep candidates after cleanup errors so retry never repeats a committed save.
    pub fn cleanup_files(&mut self, notes: &PersonalNotes<'_>, root: &std::path::Path) {
        if self.dirty {
            return;
        }
        if !self
            .file_candidates
            .iter()
            .any(|a| matches!(a, NoteAttachment::LocalCopy { .. }))
        {
            self.cleanup_warning = None;
            return;
        }
        let result = NoteFiles::new(root, &self.note.account_id)
            .and_then(|files| files.cleanup_candidates(notes, &self.file_candidates));
        match result {
            Ok(errors) if errors.is_empty() => {
                self.file_candidates = self.note.attachments.clone();
                self.cleanup_warning = None;
            }
            Ok(_) | Err(_) => {
                self.cleanup_warning = Some(
                    "Đã lưu nội dung nhưng chưa dọn được một số bản sao tệp. Hãy thử dọn lại."
                        .into(),
                )
            }
        }
    }

    pub fn flush_with_files(
        &mut self,
        account: &str,
        notes: &PersonalNotes<'_>,
        root: &std::path::Path,
        now_ms: i64,
    ) -> Result<()> {
        for attachment in &self.note.attachments {
            if !self.file_candidates.contains(attachment) {
                self.file_candidates.push(attachment.clone());
            }
        }
        self.flush(account, |note| notes.save(note, now_ms))?;
        self.cleanup_files(notes, root);
        Ok(())
    }

    /// Call only after explicit discard or successful permanent deletion.
    pub fn discard_files(&mut self, notes: &PersonalNotes<'_>, root: &std::path::Path) {
        self.note.attachments.clear();
        self.dirty = false;
        self.cleanup_files(notes, root);
    }

    /// Take over `done`, the copy of this draft that was stored in the background as `sent`. What
    /// was typed meanwhile stays, and is still to be saved.
    pub fn take_saved(&mut self, sent: &PersonalNote, done: Self) {
        if self.note == *sent {
            *self = done;
            return;
        }
        for attachment in done.file_candidates {
            if !self.file_candidates.contains(&attachment) {
                self.file_candidates.push(attachment);
            }
        }
        self.cleanup_warning = done.cleanup_warning;
        if !done.dirty {
            self.note.id = done.note.id;
            self.note.revision = done.note.revision;
            self.note.created_at_ms = done.note.created_at_ms;
            self.note.updated_at_ms = done.note.updated_at_ms;
        }
    }

    /// Let the title follow the text until the user types one. Clearing that one hands the title back
    /// to the text, from the next change on: the user may be about to type another.
    fn follow_text(&mut self) {
        let title = title_without_icon(&self.note.title);
        match self.text_title.as_deref() {
            Some(given) if given == title => {
                self.note.title_by_text();
                self.text_title = Some(title_without_icon(&self.note.title).to_owned());
            }
            _ => self.text_title = title.is_empty().then(String::new),
        }
    }

    pub fn changed(&mut self, now_ms: u64) {
        self.follow_text();
        self.dirty = true;
        self.error = None;
        self.edited_at_ms = now_ms;
    }

    pub fn due(&self, now_ms: u64) -> bool {
        self.dirty
            && self.error.is_none()
            && now_ms.saturating_sub(self.edited_at_ms) >= AUTOSAVE_DELAY_MS
    }

    pub fn flush(
        &mut self,
        account: &str,
        save: impl FnOnce(&PersonalNote) -> Result<PersonalNote>,
    ) -> Result<()> {
        if self.note.account_id != account {
            bail!("Bản nháp thuộc tài khoản khác");
        }
        if !self.dirty {
            return Ok(());
        }
        match save(&self.note) {
            Ok(committed) => {
                self.note = committed;
                self.dirty = false;
                self.error = None;
                Ok(())
            }
            Err(error) => {
                self.error = Some(format!("Chưa lưu được ghi chú: {error}"));
                Err(error)
            }
        }
    }
}
