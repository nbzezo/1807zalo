//! The note being written: its draft, files, reminder form and what the editor asks.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use image::RgbaImage;

use crate::labels::Label;
use crate::note_blocks::{insert_images, BlockKind, NoteBlock, MAX_BLOCKS};
use crate::note_draft::NoteDraft;
use crate::note_image::MAX_PREVIEWS;
use crate::note_image_work::ImageWork;
use crate::note_message::MessageImport;
use crate::personal_notes::{NoteAttachment, NoteReminder, NoteRepeat, PersonalNote, PersonalNotes};
use crate::personal_tasks::{PersonalTask, TaskKind};
use crate::store::MessageStore;
use crate::ui_core::note_block_edit::{push_block, BlockEdit};
use crate::ui_core::note_board::{preview, title_or_untitled};

const IMAGE_FAILED: &str = "Không mở được ảnh. Tệp có thể bị thiếu, hỏng hoặc vượt giới hạn 32 MB / bộ nhớ giải mã 64 MB. Hãy kiểm tra rồi thử mở lại.";
const PREVIEWS_FAILED: &str = "Chưa tải được một số ảnh xem trước. Hãy kiểm tra bản sao tệp rồi thử tải lại.";
pub const CLEANUP_NOT_OPENED: &str = "Chưa mở được dữ liệu để dọn tệp. Hãy thử lại.";

/// The account shown, for answers that may come after it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Viewer {
    pub account: String,
    /// Signed in, and not on the way to another account.
    pub ready: bool,
    pub locked: bool,
}

/// Where the cursor goes when the editor is drawn next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorFocus {
    Title,
    Body,
    /// The to-do with this position among the to-dos.
    Todo(usize),
    /// The block with this index.
    Block(usize),
}

/// A question the editor waits for an answer to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorAsk {
    DeleteForever,
    Discard,
}

/// What "Nhắc lịch" holds until "Áp dụng".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderForm {
    nonce: u64,
    pub input: String,
    pub repeat: NoteRepeat,
    pub error: String,
}

impl ReminderForm {
    fn of(note: &PersonalNote, nonce: u64) -> Self {
        let due = note.reminder.as_ref().and_then(|r| chrono::DateTime::from_timestamp_millis(r.due_at_ms));
        let input = due.map(|date| date.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string());
        Self {
            nonce,
            input: input.unwrap_or_else(|| "+15m".into()),
            repeat: note.reminder.as_ref().map_or(NoteRepeat::Once, |r| r.repeat),
            error: String::new(),
        }
    }

    /// The reminder typed; `None` with the reason in `error` when it cannot be read.
    pub fn apply(&mut self, now_ms: i64) -> Option<NoteReminder> {
        match crate::note_reminders::parse_reminder_input(&self.input, self.repeat, now_ms) {
            Ok(reminder) => {
                self.error.clear();
                Some(reminder)
            }
            Err(problem) => {
                self.error = problem.to_string();
                None
            }
        }
    }
}

/// A picture of the open note for the viewer.
#[derive(Debug, PartialEq, Eq)]
pub struct ShownPicture {
    pub title: String,
    /// "2 / 5 · ←/→ để chuyển ảnh"; empty for the only picture.
    pub place: String,
}

/// What became of the files the user picked.
#[derive(Default)]
pub struct Picked {
    pub previews: Vec<(String, RgbaImage)>,
    /// The note was closed meanwhile: the copies to remove.
    pub abandoned: Option<Box<NoteDraft>>,
}

#[derive(Default)]
pub struct NoteEditor {
    /// Drafts by account. A failed one stays with its owner, even when the session expires.
    pub drafts: HashMap<String, NoteDraft>,
    pub open: bool,
    /// Tells one opening of the editor from the next; answers of the worker carry it.
    pub nonce: u64,
    pub focus: Option<EditorFocus>,
    pub ask: Option<EditorAsk>,
    /// The note fills the page next to the page tree ("Toàn trang").
    pub full_page: bool,
    /// Started away from the board: the editor floats over whatever screen is showing.
    pub floating: bool,
    pub blocks: BlockEdit,
    pub image_work: ImageWork,
    /// The file dialog or copy that is running: its account and nonce.
    pub picking: Option<(String, u64)>,
    /// Editor whose pasted or dropped images go into the text as image blocks.
    pub images_into_text: Option<u64>,
    /// Attached images whose preview came, by relative path.
    pub previews: HashSet<String>,
    previews_requested: bool,
    pub previews_loading: bool,
    pub preview_error: String,
    pub file_error: String,
    pub image_loading: Option<String>,
    /// The image open in the viewer.
    pub image_current: Option<String>,
    pub file_loading: Option<String>,
    /// Text of "+ Thêm nhãn".
    pub new_label: String,
    /// Name confirmed there, for the frontend to look up or create.
    pub pending_label: Option<String>,
    reminder: Option<ReminderForm>,
}

/// Relative paths of the images attached to `note`.
fn image_paths(note: &PersonalNote) -> impl Iterator<Item = &String> {
    note.attachments.iter().filter_map(|attachment| match attachment {
        NoteAttachment::LocalCopy { relative_path, is_image: true, .. } => Some(relative_path),
        _ => None,
    })
}

/// Save `draft` of `account` and remove the file copies it no longer needs.
fn flush(draft: &mut NoteDraft, account: &str, store: Result<MessageStore>, root: &Path, now_ms: i64) -> bool {
    let result = store.and_then(|store| {
        let notes = PersonalNotes::new(&store.conn, account)?;
        draft.flush_with_files(account, &notes, root, now_ms)
    });
    if let Err(error) = &result {
        draft.error = Some(format!("Chưa lưu được ghi chú: {error}"));
    }
    result.is_ok()
}

/// Label of the catalog called `name`, in any case.
pub fn label_named(catalog: &[Label], name: &str) -> Option<i64> {
    let key = name.trim().to_lowercase();
    catalog.iter().find(|label| label.name.trim().to_lowercase() == key).map(|label| label.id)
}

/// "Tạo công việc từ ghi chú": a new task with the title, text, checklist, labels and source. Without a
/// source of its own, the note passes on that of a file, a quote or the note around it.
///
/// # Errors
/// The account cannot own tasks.
pub fn task_from(note: &PersonalNote) -> Result<PersonalTask> {
    let mut task = PersonalTask::new(&note.account_id, TaskKind::Work)?;
    let title = note.title.trim();
    task.content.title = if title.is_empty() { preview(note.body.trim(), 100) } else { title.to_owned() };
    task.content.description.clone_from(&note.body);
    task.content.checklist.clone_from(&note.checklist);
    task.content.source = note.sources().next().cloned();
    task.label_ids.clone_from(&note.label_ids);
    Ok(task)
}

impl NoteEditor {
    pub fn draft(&self, account: &str) -> Option<&NoteDraft> {
        self.drafts.get(account)
    }

    /// Whether the editor shows a note of `account`.
    pub fn shows_note_of(&self, account: &str) -> bool {
        self.open && self.drafts.contains_key(account)
    }

    /// Whether the note open in the editor, or waiting there to be saved, is `id`.
    pub fn holds(&self, account: &str, id: Option<i64>) -> bool {
        id.is_some() && self.draft(account).is_some_and(|draft| draft.note.id == id)
    }

    /// Whether an answer for `nonce` of `account` is still for the note on screen.
    pub fn is_current(&self, viewer: &Viewer, account: &str, nonce: u64) -> bool {
        viewer.ready && viewer.account == account && self.open && self.nonce == nonce
    }

    /// Show `note` with the cursor in its title. Gives back the draft it takes the place of.
    pub fn show(&mut self, account: &str, note: PersonalNote) -> Option<NoteDraft> {
        self.stop_media();
        self.forget_previews();
        self.file_error.clear();
        self.blocks = BlockEdit::default();
        self.open = true;
        self.focus = Some(EditorFocus::Title);
        self.ask = None;
        self.nonce = self.nonce.wrapping_add(1);
        self.drafts.insert(account.to_owned(), NoteDraft::new(note))
    }

    /// Close the editor. Gives back the draft when everything in it is saved.
    pub fn close(&mut self, account: &str) -> Option<NoteDraft> {
        self.stop_media();
        self.forget_previews();
        self.open = false;
        self.ask = None;
        if self.draft(account)?.dirty {
            return None;
        }
        self.drafts.remove(account)
    }

    /// Hide the editor behind the task editor; the draft stays.
    pub fn suspend(&mut self) {
        self.stop_media();
        self.forget_previews();
        self.open = false;
    }

    /// The account changed to `account`: show the draft it left behind, if there is one.
    pub fn resume(&mut self, account: &str) {
        self.image_work.reset();
        self.file_loading = None;
        self.ask = None;
        self.open = self.drafts.contains_key(account);
        self.focus = self.open.then_some(EditorFocus::Title);
        self.nonce = self.nonce.wrapping_add(1);
    }

    /// The session ends; drafts stay with their owners.
    pub fn leave_account(&mut self) {
        self.suspend();
        self.reminder = None;
        self.file_error.clear();
    }

    /// Drop the images and files that are on their way.
    pub fn stop_media(&mut self) {
        self.image_work.reset();
        self.image_loading = None;
        self.file_loading = None;
        self.previews_requested = false;
        self.previews_loading = false;
    }

    fn forget_previews(&mut self) {
        self.previews.clear();
        self.preview_error.clear();
    }

    /// Whether an image or a file is on its way.
    pub fn media_running(&self) -> bool {
        self.image_loading.is_some() || self.file_loading.is_some() || self.previews_loading
    }

    /// Save the draft of `account`, which has one. On failure the editor opens on it.
    pub fn save(&mut self, account: &str, store: Result<MessageStore>, root: &Path, now_ms: i64) -> bool {
        let saved = self.drafts.get_mut(account).is_none_or(|draft| flush(draft, account, store, root, now_ms));
        self.open |= !saved;
        saved
    }

    /// Save the drafts of every account before the app closes.
    pub fn save_all(&mut self, open: impl Fn(&str) -> Result<MessageStore>, root: &Path, now_ms: i64) -> bool {
        let mut saved = true;
        for (account, draft) in &mut self.drafts {
            saved &= flush(draft, account, open(account), root, now_ms);
        }
        saved
    }

    /// Turn the wish for the cursor into one for the block editor; the title is left to the
    /// frontend.
    pub fn focus_blocks(&mut self, blocks: &[NoteBlock]) {
        match self.focus {
            None | Some(EditorFocus::Title) => return,
            Some(EditorFocus::Body) => self.blocks.focus_end(0),
            Some(EditorFocus::Block(at)) if at < blocks.len() => self.blocks.show(at),
            Some(EditorFocus::Block(_)) => {}
            Some(EditorFocus::Todo(position)) => {
                let mut todos = blocks.iter().enumerate().filter(|(_, block)| block.kind == BlockKind::Todo);
                if let Some((at, _)) = todos.nth(position) {
                    self.blocks.focus_end(at);
                }
            }
        }
        self.focus = None;
    }

    /// "Thêm việc cần làm": an empty to-do at the end of `note`, with the cursor in it.
    pub fn add_todo(&mut self, note: &mut PersonalNote) {
        let mut blocks = note.content_blocks();
        let at = push_block(&mut blocks, NoteBlock::new(BlockKind::Todo, ""));
        note.set_blocks(blocks);
        self.blocks.focus_end(at);
    }

    /// "Trích vào ghi chú đang mở": the message at the end of the open note. Gives back what the
    /// user is told.
    pub fn quote(&mut self, import: MessageImport, now_ms: u64) -> String {
        let open = self.open;
        let Some(draft) = self.drafts.get_mut(&import.account).filter(|_| open) else {
            return "Chưa có ghi chú nào đang mở.".into();
        };
        if draft.note.deleted_at_ms.is_some() {
            return "Ghi chú đang ở thùng rác. Khôi phục để sửa tiếp.".into();
        }
        let mut blocks = draft.note.content_blocks();
        if blocks.len() >= MAX_BLOCKS {
            return "Ghi chú đã quá dài, không thêm được khối mới.".into();
        }
        let mut block = NoteBlock::new(BlockKind::Message, import.text.trim());
        block.source = Some(import.source);
        let at = push_block(&mut blocks, block);
        draft.note.set_blocks(blocks);
        draft.changed(now_ms);
        self.blocks.scroll_to = Some(at);
        format!("Đã trích tin nhắn vào “{}”.", preview(&title_or_untitled(&draft.note), 40))
    }

    /// Give the open note `label`.
    pub fn attach_label(&mut self, account: &str, label: i64, now_ms: u64) {
        let Some(draft) = self.drafts.get_mut(account).filter(|draft| !draft.note.label_ids.contains(&label)) else {
            return;
        };
        draft.note.label_ids.push(label);
        draft.changed(now_ms);
    }

    /// The reminder form of the open note `note`.
    pub fn reminder_form(&mut self, note: &PersonalNote) -> &mut ReminderForm {
        let nonce = self.nonce;
        let form = self.reminder.take().filter(|form| form.nonce == nonce);
        self.reminder.insert(form.unwrap_or_else(|| ReminderForm::of(note, nonce)))
    }

    /// When the open note reminds, as typed so far; `None` before its form was asked for.
    pub fn reminder_text(&self) -> Option<&str> {
        self.reminder.as_ref().filter(|form| form.nonce == self.nonce).map(|form| form.input.as_str())
    }

    /// Previews of `draft` to ask the worker for; `None` when there is nothing to ask.
    pub fn previews_to_load(&mut self, draft: &NoteDraft) -> Option<Vec<String>> {
        if self.previews_requested || self.previews_loading {
            return None;
        }
        self.previews_requested = true;
        let paths: Vec<_> = image_paths(&draft.note)
            .filter(|path| !self.previews.contains(*path))
            .take(MAX_PREVIEWS.saturating_sub(self.previews.len()))
            .cloned()
            .collect();
        self.previews_loading = !paths.is_empty();
        self.previews_loading.then_some(paths)
    }

    pub fn previews_not_sent(&mut self) {
        self.previews_loading = false;
        self.preview_error = "Chưa tải được ảnh xem trước. Hãy thử tải lại.".into();
    }

    /// Whether "Tải lại ảnh xem trước" is offered.
    pub fn can_retry_previews(&self, note: &PersonalNote) -> bool {
        !self.preview_error.is_empty()
            && self.previews.len() < MAX_PREVIEWS
            && image_paths(note).any(|path| !self.previews.contains(path))
    }

    pub fn retry_previews(&mut self) {
        self.previews_requested = false;
    }

    /// The worker answered [`Self::previews_to_load`]. Gives back the previews to keep.
    pub fn previews_came(
        &mut self,
        viewer: &Viewer,
        account: &str,
        nonce: u64,
        images: Vec<(String, RgbaImage)>,
        failed: bool,
    ) -> Vec<(String, RgbaImage)> {
        if !self.is_current(viewer, account, nonce) {
            return Vec::new();
        }
        let Some(draft) = self.drafts.get(account) else {
            return Vec::new();
        };
        self.previews_loading = false;
        self.preview_error = if failed { PREVIEWS_FAILED.into() } else { String::new() };
        let attached: HashSet<&String> = image_paths(&draft.note).collect();
        let mut kept = Vec::new();
        for (path, image) in images {
            if self.previews.len() >= MAX_PREVIEWS {
                break;
            }
            if attached.contains(&path) {
                self.previews.insert(path.clone());
                kept.push((path, image));
            }
        }
        kept
    }

    /// The worker opened the image asked for as [`Self::image_loading`], or failed (`ok`).
    pub fn image_came(
        &mut self,
        viewer: &Viewer,
        account: &str,
        nonce: u64,
        path: &str,
        ok: bool,
    ) -> Option<ShownPicture> {
        if !self.is_current(viewer, account, nonce) || self.image_loading.as_deref() != Some(path) {
            return None;
        }
        self.image_loading = None;
        let note = &self.drafts.get(account).filter(|draft| draft.note.deleted_at_ms.is_none())?.note;
        let title = note.attachments.iter().find_map(|attachment| match attachment {
            NoteAttachment::LocalCopy { relative_path, display_name, is_image: true } if relative_path == path => {
                Some(display_name.clone())
            }
            _ => None,
        })?;
        if !ok {
            self.file_error = IMAGE_FAILED.into();
            return None;
        }
        let count = image_paths(note).count();
        let position = image_paths(note).position(|other| other == path).map_or(1, |index| index + 1);
        let place =
            if count > 1 { format!("{position} / {count} · ←/→ để chuyển ảnh") } else { String::new() };
        Some(ShownPicture { title, place })
    }

    /// The image `step` places after the one in the viewer.
    pub fn image_beside(&self, account: &str, step: isize) -> Option<String> {
        let images: Vec<_> = image_paths(&self.draft(account)?.note).collect();
        let current = self.image_current.as_ref()?;
        let index = images.iter().position(|path| *path == current)?;
        images.get(index.checked_add_signed(step)?).map(|path| (*path).clone())
    }

    /// The worker found the copy of the file asked for as [`Self::file_loading`]. Gives back the
    /// path to open.
    pub fn file_came(
        &mut self,
        viewer: &Viewer,
        account: &str,
        nonce: u64,
        path: &str,
        result: Result<PathBuf, String>,
    ) -> Option<PathBuf> {
        if viewer.locked || !self.is_current(viewer, account, nonce) || self.file_loading.as_deref() != Some(path) {
            return None;
        }
        self.file_loading = None;
        let note = &self.drafts.get(account).filter(|draft| draft.note.deleted_at_ms.is_none())?.note;
        let named = |file: &NoteAttachment| matches!(file, NoteAttachment::LocalCopy { relative_path, .. } if relative_path == path);
        if !note.attachments.iter().any(named) {
            return None;
        }
        result.map_err(|error| self.file_error = error).ok()
    }

    /// The files picked, dropped or pasted for `nonce` were copied: attach them, or give the
    /// copies back when that note is closed.
    pub fn files_picked(
        &mut self,
        viewer: &Viewer,
        account: &str,
        nonce: u64,
        items: Vec<(NoteAttachment, Option<RgbaImage>)>,
        errors: &[String],
        now_ms: u64,
    ) -> Picked {
        if self.picking.as_ref().is_some_and(|(owner, picked)| owner == account && *picked == nonce) {
            self.picking = None;
        }
        let into_text = self.images_into_text.take() == Some(nonce);
        let current = self.is_current(viewer, account, nonce);
        let Some(draft) = self.drafts.get_mut(account).filter(|draft| current && draft.note.deleted_at_ms.is_none())
        else {
            return Picked { abandoned: abandoned_copies(account, items), ..Picked::default() };
        };
        let mut picked = Picked::default();
        let mut images = Vec::new();
        for (attachment, image) in items {
            if let NoteAttachment::LocalCopy { relative_path, is_image, .. } = &attachment {
                if *is_image && into_text {
                    images.push(relative_path.clone());
                }
                if let Some(image) = image.filter(|_| self.previews.len() < MAX_PREVIEWS) {
                    self.previews.insert(relative_path.clone());
                    picked.previews.push((relative_path.clone(), image));
                }
            }
            draft.add_attachment(attachment, now_ms);
        }
        if !images.is_empty() {
            let mut blocks = draft.note.content_blocks();
            if let Some(last) = insert_images(&mut blocks, self.blocks.current, images) {
                if blocks.get(last + 1).is_none() {
                    blocks.push(NoteBlock::default());
                }
                draft.note.set_blocks(blocks);
                self.blocks.focus = Some((last + 1, Some(0)));
                self.blocks.scroll_to = Some(last);
            }
        }
        self.file_error = errors.join("\n");
        picked
    }

    /// Take attachment `index` off `note`.
    pub fn remove_attachment(&mut self, note: &mut PersonalNote, index: usize) {
        if index >= note.attachments.len() {
            return;
        }
        if let NoteAttachment::LocalCopy { relative_path, .. } = note.attachments.remove(index) {
            self.previews.remove(&relative_path);
        }
    }

    /// Tell the block editor which images `note` still has.
    pub fn list_images(&mut self, note: &PersonalNote) {
        self.blocks.files = image_paths(note).cloned().collect();
    }

    /// "Thử dọn tệp lại" in the editor.
    pub fn clean_files(&mut self, draft: &mut NoteDraft, store: Result<MessageStore>, root: &Path) {
        let cleaned = store.and_then(|store| {
            draft.cleanup_files(&PersonalNotes::new(&store.conn, &draft.note.account_id.clone())?, root);
            Ok(())
        });
        if cleaned.is_err() {
            self.file_error = CLEANUP_NOT_OPENED.into();
        }
    }
}

/// A draft that owns only `items`, so a cleanup removes their copies. They belong to one
/// finished request, never to a live draft.
fn abandoned_copies(account: &str, items: Vec<(NoteAttachment, Option<RgbaImage>)>) -> Option<Box<NoteDraft>> {
    let mut draft = NoteDraft::new(PersonalNote::new(account).ok()?);
    for (attachment, _) in items {
        draft.add_attachment(attachment, 0);
    }
    draft.note.attachments.clear();
    draft.dirty = false;
    Some(Box::new(draft))
}
