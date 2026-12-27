//! Files of the open note: adding, opening and removing them, their pictures, and those chosen in
//! the stored history.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    div, AnyElement, AppContext, ClickEvent, Context, Entity, IntoElement, ParentElement, Styled, Subscription, Window,
};

use super::file_chooser::{ChooserEvent, FileChooserView};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::accounts_dir;
use crate::app_core::attachments::{read_clipboard_file_list, PickMode};
use crate::app_core::desktop::{clipboard_has_image, open_external_url};
use crate::app_core::events::GuiEvent;
use crate::app_core::model::note_editor::Viewer;
use crate::app_core::model::notes::Notes;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::gpui_ui::components::button::TextButton;
use crate::gpui_ui::components::notice::section_header;
use crate::gpui_ui::components::tile::{AddFileTile, FileTile};
use crate::gpui_ui::pictures;
use crate::gpui_ui::text::TextRoleExt;
use crate::gpui_ui::theme::{palette, pt};
use crate::note_draft::NoteDraft;
use crate::note_image::MAX_PREVIEWS;
use crate::note_jobs::{self, NoteJob};
use crate::personal_notes::{NoteAttachment, PersonalNote};
use crate::store::db_path_for_account;
use crate::ui_core::file_kind::file_kind;
use crate::ui_core::lucide;
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::type_scale::TextRole;

const NOT_OPENED: &str = "Không thể mở hộp chọn tệp. Hãy thử lại.";
/// Room between two tiles, and the width that has room for two.
const TILE_GAP: f32 = 8.0;
const TWO_TILES: f32 = 300.0;

/// "Chọn tệp hội thoại", open for one opening of a note.
pub(super) struct NoteChooser {
    pub view: Entity<FileChooserView>,
    nonce: u64,
    _told: Subscription,
}

/// Hand `command` to the worker. Returns whether it will get there.
fn ask_worker(command: WorkerCmd) -> bool {
    WORKER_TX.get().is_some_and(|tx| tx.send(command).is_ok())
}

/// Remove the files copied for a note of another account than the one on screen.
fn clean_copies_of(account: String, draft: Box<NoteDraft>) {
    let db = db_path_for_account(&account);
    crate::store_jobs::shared().submit(db, "gpui::clean_note_files", move |store| {
        note_jobs::run(NoteJob::Cleanup { draft, closed_chooser: true }, store, &account, &accounts_dir());
        Ok(())
    });
}

/// Files that were picked for a note come while the login screen is shown: nobody takes them any
/// more. Gives back what is something else.
pub(in crate::gpui_ui) fn files_too_late(notes: &mut Notes, event: GuiEvent) -> Option<GuiEvent> {
    let GuiEvent::NoteAttachmentsPicked { task: false, account, nonce, items, errors } = event else {
        return Some(event);
    };
    let nobody = Viewer { account: String::new(), ready: false, locked: false };
    if let Some(draft) = notes.editor.files_picked(&nobody, &account, nonce, items, &errors, 0).abandoned {
        clean_copies_of(account, draft);
    }
    None
}

impl Workspace {
    /// Take an answer about the notes. Gives back what is none.
    pub(super) fn note_event(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<GuiEvent> {
        let (viewer, clock) = (self.note_viewer(), self.notes.clock(cx));
        let editor = &mut self.notes.data.editor;
        match event {
            GuiEvent::NoteAttachmentsPicked { task: false, account, nonce, items, errors } => {
                let picked = editor.files_picked(&viewer, &account, nonce, items, &errors, clock);
                self.keep_note_pictures(picked.previews);
                match picked.abandoned {
                    Some(draft) if account == self.account.uin => {
                        self.queue_note_job(NoteJob::Cleanup { draft, closed_chooser: true }, cx);
                    }
                    Some(draft) => clean_copies_of(account, draft),
                    None => {}
                }
                self.save_note_soon(cx);
            }
            GuiEvent::NotePreviewsLoaded { task: false, permit, account, nonce, images, failed } => {
                if !permit.is_cancelled() {
                    let kept = editor.previews_came(&viewer, &account, nonce, images, failed);
                    self.keep_note_pictures(kept);
                }
            }
            GuiEvent::NoteImageLoaded { task: false, permit, account, nonce, relative, image } => {
                if !permit.is_cancelled() {
                    let shown = editor.image_came(&viewer, &account, nonce, &relative, image.is_some());
                    if let (Some(shown), Some(image)) = (shown, image) {
                        editor.image_current = Some(relative);
                        self.view_note_picture(shown.title, shown.place, image, cx);
                    }
                }
            }
            GuiEvent::NoteFileResolved { task: false, permit, account, nonce, relative, result } => {
                let path = editor.file_came(&viewer, &account, nonce, &relative, result);
                if path
                    .is_some_and(|path| !permit.is_cancelled() && open_external_url(&path.to_string_lossy()).is_err())
                {
                    editor.file_error = "Chưa mở được bản sao tệp. Hãy thử lại.".into();
                }
            }
            event => return Some(event),
        }
        cx.notify();
        None
    }

    fn keep_note_pictures(&mut self, images: Vec<(String, image::RgbaImage)>) {
        self.notes.previews.extend(images.into_iter().map(|(path, image)| (path, pictures::drawable(image))));
    }

    /// Give back the memory of the pictures of the open note.
    pub(super) fn forget_note_pictures(&mut self, cx: &mut Context<Self>) {
        for (_, picture) in self.notes.previews.drain() {
            cx.drop_image(picture, None);
        }
        self.notes.data.editor.image_loading = None;
    }

    /// Ask for the small pictures the open note still lacks.
    pub(super) fn load_note_previews(&mut self) {
        let account = self.account.uin.clone();
        let Some(draft) = self.open_draft().cloned() else { return };
        let editor = &mut self.notes.data.editor;
        let Some(paths) = editor.previews_to_load(&draft) else { return };
        let (permit, nonce) = (editor.image_work.permit(), editor.nonce);
        if !ask_worker(WorkerCmd::LoadNotePreviews { task: false, permit, account, nonce, paths }) {
            editor.previews_not_sent();
        }
    }

    /// Open the file dialog for the open note, or say `failure` in the editor.
    pub(super) fn pick_note_files(&mut self, mode: PickMode, failure: &str, cx: &mut Context<Self>) {
        self.ask_for_files(mode, None, false, failure);
        cx.notify();
    }

    fn ask_for_files(
        &mut self,
        mode: PickMode,
        paths: Option<Vec<PathBuf>>,
        clipboard_image: bool,
        failure: &str,
    ) -> bool {
        let editor = &mut self.notes.data.editor;
        let (account, nonce) = (self.account.uin.clone(), editor.nonce);
        let ask = WorkerCmd::PickNoteAttachments {
            task: false,
            account: account.clone(),
            nonce,
            mode,
            paths,
            clipboard_image,
        };
        let sent = ask_worker(ask);
        if sent {
            editor.picking = Some((account, nonce));
            editor.file_error.clear();
        } else {
            editor.file_error = failure.into();
        }
        sent
    }

    /// Whether files can be dropped or pasted into the open note.
    fn note_takes_files(&self) -> bool {
        self.notes.data.editor.picking.is_none()
            && self.shows_note()
            && self.open_draft().is_some_and(|draft| draft.note.deleted_at_ms.is_none())
    }

    /// Files were dropped or pasted: their pictures also go into the text.
    pub(super) fn add_note_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !paths.is_empty() {
            self.add_files_to_text(Some(paths), false, cx);
        }
    }

    fn add_files_to_text(&mut self, paths: Option<Vec<PathBuf>>, clipboard_image: bool, cx: &mut Context<Self>) {
        if !self.note_takes_files() {
            return;
        }
        let paths = paths.or_else(|| Some(Vec::new()));
        if self.ask_for_files(PickMode::Files, paths, clipboard_image, "Chưa thêm được tệp vào ghi chú. Hãy thử lại.")
        {
            self.notes.data.editor.images_into_text = Some(self.notes.data.editor.nonce);
        }
        cx.notify();
    }

    /// Ctrl+V outside the text fields of the open note: files, or the picture on the clipboard.
    /// Returns whether the note takes it.
    pub fn paste_into_note(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.note_takes_files() {
            return false;
        }
        let nonce = self.notes.data.editor.nonce;
        let text = cx.read_from_clipboard().and_then(|item| item.text()).filter(|text| !text.is_empty());
        let has_text = text.is_some();
        let read = cx.background_spawn(async move {
            let files = read_clipboard_file_list();
            // Off Windows only trying tells whether there is a picture.
            let picture = files.is_empty() && (clipboard_has_image() || !cfg!(target_os = "windows") && !has_text);
            (files, picture)
        });
        cx.spawn(async move |view, cx| {
            let (files, picture) = read.await;
            let _ = view.update(cx, |view, cx| {
                if view.notes.data.editor.nonce != nonce {
                    return;
                }
                if picture || !files.is_empty() {
                    view.add_files_to_text(Some(files), picture, cx);
                } else if text.is_some() {
                    view.notes.pasted_text = text;
                    cx.notify();
                }
            });
        })
        .detach();
        true
    }

    fn open_note_file(&mut self, relative: String, cx: &mut Context<Self>) {
        let editor = &mut self.notes.data.editor;
        if editor.file_loading.is_none() {
            let (permit, account, nonce) = (editor.image_work.permit(), self.account.uin.clone(), editor.nonce);
            let ask = WorkerCmd::ResolveNoteFile { task: false, permit, account, nonce, relative: relative.clone() };
            if ask_worker(ask) {
                editor.file_loading = Some(relative);
            } else {
                editor.file_error = "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.".into();
            }
        }
        cx.notify();
    }

    /// Show an attached picture large.
    pub(super) fn open_note_image(&mut self, relative: String, cx: &mut Context<Self>) {
        let editor = &mut self.notes.data.editor;
        if editor.image_loading.is_none() {
            let (permit, account, nonce) = (editor.image_work.permit(), self.account.uin.clone(), editor.nonce);
            let ask = WorkerCmd::LoadNoteImage { task: false, permit, account, nonce, relative: relative.clone() };
            if ask_worker(ask) {
                editor.image_loading = Some(relative);
                editor.file_error.clear();
            } else {
                editor.file_error = "Chưa mở được ảnh. Hãy thử lại.".into();
            }
        }
        cx.notify();
    }

    /// ← or → in the viewer. Returns whether it shows a picture of a note.
    pub fn step_note_image(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if self.notes.viewed.is_none() {
            return false;
        }
        if let Some(next) = self.notes.data.editor.image_beside(&self.account.uin, step) {
            self.open_note_image(next, cx);
        }
        true
    }

    fn view_note_picture(&mut self, title: String, place: String, picture: image::RgbaImage, cx: &mut Context<Self>) {
        let relative = self.notes.data.editor.image_current.clone().unwrap_or_default();
        let key = format!("note-view-{}-{}-{relative}", self.account.uin, self.notes.data.editor.nonce);
        pictures::loaded(key.clone(), picture, cx);
        self.notes.viewed = Some(key.clone());
        let photo = GalleryPhoto {
            tex_key: key,
            thumb_url: String::new(),
            full_url: String::new(),
            title,
            sender: place,
            time: String::new(),
        };
        cx.emit(WorkspaceEvent::ShowPhoto(Rc::new([photo]), 0));
    }

    /// The viewer does not show `key` any more.
    pub fn note_picture_closed(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.notes.viewed.as_deref() == Some(key) {
            self.notes.viewed = None;
            self.notes.fields.focus_editor();
            cx.notify();
        }
        pictures::drop_picture(key, cx);
    }

    /// The app is being locked, or another account comes: nothing that is on its way is shown.
    pub(super) fn stop_note_media(&mut self) {
        self.notes.data.editor.stop_media();
        self.notes.viewed = None;
    }

    /// "Tệp đính kèm" with a tile for each file and one that adds more.
    pub(super) fn note_files(&self, note: &PersonalNote, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if note.attachments.is_empty() {
            return Vec::new();
        }
        let pal = palette(cx);
        let editor = &self.notes.data.editor;
        let mut parts =
            vec![section_header("Tệp đính kèm", Some(note.attachments.len()), false, cx).into_any_element()];
        let is_image = |file: &&NoteAttachment| matches!(file, NoteAttachment::LocalCopy { is_image: true, .. });
        if note.attachments.iter().filter(is_image).count() > MAX_PREVIEWS {
            let text = format!("Chỉ hiện tối đa {MAX_PREVIEWS} ảnh xem trước. Bấm từng ảnh để xem lớn.");
            let line = div().role_text(TextRole::Caption).text_color(pal.text_muted).child(text);
            parts.push(line.into_any_element());
        }
        if editor.can_retry_previews(note) {
            let again = TextButton::new("note-previews-again", Some(lucide::REFRESH), "Tải lại ảnh xem trước");
            let again = again.enabled(!editor.previews_loading).on_click(cx.listener(|view, _, _, cx| {
                view.notes.data.editor.retry_previews();
                view.load_note_previews();
                cx.notify();
            }));
            parts.push(div().flex().child(again).into_any_element());
        }
        let columns = if width >= TWO_TILES { 2.0 } else { 1.0 };
        let tile_width = ((width - TILE_GAP * (columns - 1.0)) / columns).floor();
        let tiles = note.attachments.iter().enumerate().map(|(index, file)| {
            let tile = match file {
                NoteAttachment::Conversation { source } => {
                    let (name, source) = (source.display_name.clone(), source.clone());
                    let open =
                        cx.listener(move |view, _: &ClickEvent, _, cx| view.open_note_source(source.clone(), cx));
                    let detail = "Tệp trong hội thoại · Mở";
                    FileTile::new(("note-file", index), file_kind(&name, false), name, detail, open)
                }
                NoteAttachment::LocalCopy { relative_path, display_name, is_image } => {
                    let (relative, is_image) = (relative_path.clone(), *is_image);
                    let detail = if is_image { "Ảnh · Xem lớn" } else { "Mở tệp" };
                    let open = cx.listener(move |view, _: &ClickEvent, _, cx| {
                        if is_image {
                            view.open_note_image(relative.clone(), cx);
                        } else {
                            view.open_note_file(relative.clone(), cx);
                        }
                    });
                    let kind = file_kind(display_name, is_image);
                    FileTile::new(("note-file", index), kind, display_name.clone(), detail, open)
                        .picture(self.notes.previews.get(relative_path).cloned())
                }
            };
            let remove = cx.listener(move |view, _: &ClickEvent, _, cx| view.remove_note_file(index, cx));
            div().w(pt(tile_width)).child(tile.on_remove(remove)).into_any_element()
        });
        let tiles: Vec<_> = tiles.collect();
        let add = cx.listener(|view, _: &ClickEvent, _, cx| view.pick_note_files(PickMode::Files, NOT_OPENED, cx));
        let add = AddFileTile::new("note-file-more", "Thêm hoặc kéo thả tệp", add)
            .enabled(editor.picking.is_none())
            .hint("Chọn tệp, kéo tệp vào ngăn này hoặc dán ảnh bằng Ctrl+V.");
        let grid = div().flex().flex_wrap().w_full().gap(pt(TILE_GAP)).children(tiles);
        parts.push(grid.child(div().w(pt(tile_width)).child(add)).into_any_element());
        parts
    }

    fn remove_note_file(&mut self, index: usize, cx: &mut Context<Self>) {
        self.change_note(|note, editor| editor.remove_attachment(note, index), cx);
        let kept = &self.notes.data.editor.previews;
        let gone: Vec<_> = self.notes.previews.keys().filter(|path| !kept.contains(*path)).cloned().collect();
        for path in gone {
            if let Some(picture) = self.notes.previews.remove(&path) {
                cx.drop_image(picture, None);
            }
        }
    }

    /// "Tệp trong hội thoại…".
    pub(super) fn choose_conversation_file(&mut self, cx: &mut Context<Self>) {
        self.notes.chooser_wanted = true;
        cx.notify();
    }

    /// Whether a file of a conversation is being chosen for the open note.
    pub(super) fn chooses_note_file(&self) -> bool {
        let (editor, over) = (&self.notes.data.editor, self.notes.data.import.is_some());
        self.notes.chooser.as_ref().is_some_and(|chooser| editor.open && editor.nonce == chooser.nonce && !over)
    }

    /// The window that chooses a file for the open note, for tests.
    pub fn note_file_chooser(&self) -> Option<&Entity<FileChooserView>> {
        self.notes.chooser.as_ref().map(|chooser| &chooser.view)
    }

    /// Open the chooser that was asked for, and drop the one of a note that is not open any more.
    pub(super) fn follow_note_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chooses_note_file() {
            self.notes.chooser = None;
        }
        let editor = &self.notes.data.editor;
        let (open, nonce) = (editor.open && self.notes.data.import.is_none(), editor.nonce);
        if !std::mem::take(&mut self.notes.chooser_wanted) || !open {
            return;
        }
        let view = self.new_file_chooser(nonce, window, cx);
        let told = cx.subscribe(&view, move |view, chooser, event: &ChooserEvent, cx| match event {
            ChooserEvent::Closed => view.close_note_chooser(cx),
            ChooserEvent::Chosen(selection) => {
                let (uin, clock) = (view.account.uin.clone(), view.notes.clock(cx));
                let selection = selection.as_ref().clone();
                match view.notes.data.attach_history(&uin, nonce, selection, &view.data.threads, clock) {
                    Ok(()) => {
                        view.save_note_soon(cx);
                        view.close_note_chooser(cx);
                    }
                    Err(error) => chooser.update(cx, |chooser, cx| chooser.refuse(error.to_string(), cx)),
                }
            }
        });
        self.notes.chooser = Some(NoteChooser { view, nonce, _told: told });
    }

    pub(super) fn close_note_chooser(&mut self, cx: &mut Context<Self>) {
        self.notes.chooser = None;
        self.notes.fields.focus_editor();
        cx.notify();
    }
}
