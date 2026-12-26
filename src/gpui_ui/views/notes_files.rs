//! Files of the open note: adding, opening and removing them, their pictures, and "Chọn tệp hội
//! thoại", which attaches a file of the stored history.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, AnyElement, AppContext, ClickEvent, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::FocusTrapElement;

use super::notes_editor::over_all;
use super::notes_fields::Field;
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::accounts_dir;
use crate::app_core::attachments::{read_clipboard_file_list, PickMode};
use crate::app_core::desktop::{clipboard_has_image, open_external_url};
use crate::app_core::events::GuiEvent;
use crate::app_core::model::note_editor::Viewer;
use crate::app_core::model::note_files::{file_detail, FileChooser};
use crate::app_core::model::notes::Notes;
use crate::app_core::worker::{WorkerCmd, WORKER_TX};
use crate::gpui_ui::components::avatar::person;
use crate::gpui_ui::components::button::{Button, IconButton, TextButton};
use crate::gpui_ui::components::field::TextField;
use crate::gpui_ui::components::notice::{empty_state, section_header, Notice, Tone};
use crate::gpui_ui::components::pager::Pager;
use crate::gpui_ui::components::paint::spinner;
use crate::gpui_ui::components::press::Press;
use crate::gpui_ui::components::tile::{AddFileTile, FileTile};
use crate::gpui_ui::pictures;
use crate::gpui_ui::scrolling::{self, BAR_ROOM};
use crate::gpui_ui::text::{written, TextRoleExt};
use crate::gpui_ui::theme::{palette, popup_shadow, pt, view_size};
use crate::note_draft::NoteDraft;
use crate::note_history::HistoryJob;
use crate::note_image::MAX_PREVIEWS;
use crate::note_jobs::{self, NoteJob};
use crate::personal_notes::{NoteAttachment, PersonalNote};
use crate::store::db_path_for_account;
use crate::ui_core::file_kind::file_kind;
use crate::ui_core::lucide;
use crate::ui_core::note_board::{page_range, PAGE_SIZE};
use crate::ui_core::photo_viewer::GalleryPhoto;
use crate::ui_core::type_scale::TextRole;

const NOT_OPENED: &str = "Không thể mở hộp chọn tệp. Hãy thử lại.";
/// Room between two tiles, and the width that has room for two.
const TILE_GAP: f32 = 8.0;
const TWO_TILES: f32 = 300.0;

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
            GuiEvent::NoteHistory { request, result } if !self.notes.data.chooses_for_task() => {
                if self.notes.data.accepts_history(&request, &self.account.uin) {
                    self.note_history_came(result, cx);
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

    fn note_history_catalog(&self, cx: &gpui::App) -> HistoryJob {
        let threads = self.data.threads.iter();
        let loaded = threads.map(|thread| (thread.id.clone(), thread.name.clone())).collect();
        HistoryJob::Catalog { loaded, locked: self.locked_threads(cx) }
    }

    /// "Tệp trong hội thoại…".
    pub(super) fn choose_conversation_file(&mut self, cx: &mut Context<Self>) {
        let chooser = FileChooser::new(false, &self.account.uin, self.notes.data.editor.nonce);
        self.notes.data.chooser = Some(chooser);
        self.read_note_history(Some(self.note_history_catalog(cx)), cx);
    }

    /// Have the worker look into the stored history.
    pub(super) fn read_note_history(&mut self, job: Option<HistoryJob>, cx: &mut Context<Self>) {
        let data = &mut self.notes.data;
        if let (Some(job), Some(chooser)) = (job, data.chooser.as_mut()) {
            let request = data.history_work.begin(&chooser.account, chooser.nonce);
            let sent = ask_worker(WorkerCmd::NoteHistory { request, job: job.clone() });
            chooser.started(job, sent);
        }
        cx.notify();
    }

    fn note_history_came(&mut self, result: Result<crate::note_history::HistoryReply, String>, cx: &mut Context<Self>) {
        self.notes.data.history_work.cancel();
        let Some(chooser) = self.notes.data.chooser.as_mut() else { return };
        let nonce = chooser.nonce;
        let Some(selection) = chooser.came(result) else { return };
        let (uin, clock) = (self.account.uin.clone(), self.notes.clock(cx));
        match self.notes.data.attach_history(&uin, nonce, selection, &self.data.threads, clock) {
            Ok(()) => {
                self.save_note_soon(cx);
                self.close_note_chooser(cx);
            }
            Err(error) => {
                if let Some(chooser) = self.notes.data.chooser.as_mut() {
                    chooser.error = error.to_string();
                }
            }
        }
    }

    pub(super) fn close_note_chooser(&mut self, cx: &mut Context<Self>) {
        self.notes.data.close_chooser();
        self.notes.fields.focus_editor();
        cx.notify();
    }

    /// Stop looking into the history, and say why where the files are chosen.
    pub(super) fn interrupt_note_history(&mut self, reason: &str) {
        self.notes.data.history_work.cancel();
        if let Some(chooser) = self.notes.data.chooser.as_mut() {
            chooser.interrupt(reason);
        }
    }

    fn change_chooser(&mut self, change: impl FnOnce(&mut FileChooser) -> Option<HistoryJob>, cx: &mut Context<Self>) {
        self.notes.data.history_work.cancel();
        let job = self.notes.data.chooser.as_mut().and_then(change);
        self.read_note_history(job, cx);
    }

    pub(super) fn file_name_typed(&mut self, text: String, cx: &mut Context<Self>) {
        self.change_chooser(
            |chooser| {
                chooser.file_query = text;
                chooser.file_query_changed()
            },
            cx,
        );
    }

    /// "Chọn tệp hội thoại" over the page.
    pub(super) fn note_chooser(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let chooser = self.notes.data.chooser.as_ref().filter(|chooser| !chooser.task)?;
        let pal = palette(cx);
        let (screen_w, screen_h) = view_size(window);
        let width = (screen_w - 32.0).clamp(320.0, 720.0);
        let height = (screen_h - 64.0).clamp(240.0, 488.0);
        let close = Self::on_click(cx, |view, _, cx| view.close_note_chooser(cx));
        let close = || {
            let close = close.clone();
            move |event: &ClickEvent, window: &mut Window, cx: &mut gpui::App| close(event, window, cx)
        };
        let again = cx.listener(|view, _, _, cx| {
            let catalog = view.note_history_catalog(cx);
            view.change_chooser(|chooser| chooser.reload(catalog), cx);
        });
        let title = div().flex_1().role_text(TextRole::Title).strong().child("Chọn tệp hội thoại");
        let again = IconButton::new("chooser-again", lucide::REFRESH, "Tải lại danh sách").on_click(again);
        let cross = IconButton::new("chooser-close", lucide::X, "Đóng (Esc)").on_click(close());
        let header = div().flex().flex_none().items_start().gap(pt(8.0)).child(title);
        let header = header.child(again.enabled(!chooser.loading)).child(cross);
        let error = (!chooser.error.is_empty()).then(|| {
            let notice = Notice::new("chooser-error", Tone::Danger, chooser.error.clone());
            match chooser.retry().cloned() {
                None => notice,
                Some(job) => {
                    let retry = cx.listener(move |view, _, _, cx| view.read_note_history(Some(job.clone()), cx));
                    notice.action(Button::secondary("chooser-retry", "Thử lại").on_click(retry))
                }
            }
        });
        let inner = width - 32.0;
        let left = (inner * 0.36).max(180.0);
        let threads = self.chooser_threads(chooser, left, window, cx);
        let files = self.chooser_files(chooser, window, cx);
        let body = div().flex().flex_1().min_h_0().gap(pt(8.0)).child(threads);
        let body = body.child(div().flex_none().w(pt(1.0)).h_full().bg(pal.border)).child(files);
        let picked = chooser.selected.filter(|_| chooser.history.is_some());
        let told = if picked.is_some() {
            "Đã chọn 1 tệp"
        } else {
            "Tìm trong lịch sử lưu trên máy, không tải từ máy chủ. Thiếu tệp thì đồng bộ rồi tải lại."
        };
        let told =
            div().flex_1().min_w_0().truncate().role_text(TextRole::Caption).text_color(pal.text_muted).child(told);
        let attach = cx.listener(|view, _, _, cx| {
            let chooser = view.notes.data.chooser.as_ref();
            let job = chooser.and_then(|chooser| chooser.attach(chooser.selected?));
            view.read_note_history(job, cx);
        });
        let attach = Button::primary("chooser-attach", "Đính kèm")
            .enabled(picked.is_some() && !chooser.loading)
            .on_click(attach);
        let footer = div().flex().flex_none().items_center().gap(pt(8.0)).child(told);
        let footer = footer.child(Button::secondary("chooser-cancel", "Hủy").on_click(close())).child(attach);
        let card = div()
            .id("note-chooser")
            .role(gpui::accesskit::Role::Dialog)
            .aria_label("Chọn tệp hội thoại")
            .flex()
            .flex_col()
            .w(pt(width))
            .h(pt(height))
            .p(pt(15.0))
            .gap(pt(8.0))
            .bg(pal.bg_elevated)
            .border(pt(1.0))
            .border_color(pal.border)
            .rounded(pt(12.0))
            .shadow(popup_shadow(&pal, window))
            .text_color(pal.text_primary)
            .occlude()
            .child(header)
            .children(error)
            .child(body)
            .child(div().flex_none().h(pt(1.0)).bg(pal.border))
            .child(footer);
        let veil = div().id("chooser-veil").absolute().inset_0().bg(pal.scrim).occlude().on_click(close());
        let focus = &self.notes.dialog_focus;
        let layer = div().absolute().inset_0().flex().items_center().justify_center().track_focus(focus);
        Some(over_all(layer.child(veil).child(card).focus_trap("chooser-focus", focus)))
    }

    fn chooser_threads(&self, chooser: &FileChooser, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let found = chooser.matching_threads();
        let mut page = chooser.page;
        let range = page_range(&mut page, found.len());
        let search = TextField::new(self.notes.fields.state(Field::Threads), "Tìm hội thoại chứa tệp").search();
        let none = (found.is_empty() && !chooser.loading).then(|| {
            let text = "Chưa có hội thoại phù hợp. Hãy đồng bộ hoặc đổi từ tìm kiếm.";
            div().role_text(TextRole::Label).text_color(pal.text_muted).child(text)
        });
        let pager = (found.len() > PAGE_SIZE).then(|| {
            let step = cx.listener(move |view: &mut Self, by: &isize, _, cx| {
                if let Some(chooser) = view.notes.data.chooser.as_mut() {
                    chooser.page = page.saturating_add_signed(*by);
                }
                cx.notify();
            });
            Pager::new("chooser-pager", range.clone(), found.len(), move |by, window, cx| step(&by, window, cx))
        });
        let rows: Vec<_> = found[range]
            .iter()
            .map(|(id, name)| {
                let on = chooser.thread.as_deref() == Some(id.as_str());
                let row = ChooserRow { id: format!("chooser-thread-{id}").into(), name: name.clone(), file: None };
                let id = id.clone();
                let pick = cx.listener(move |view, _: &ClickEvent, _, cx| {
                    if !on {
                        view.change_chooser(|chooser| chooser.choose_thread(&id), cx);
                    }
                });
                row.render(on, !chooser.loading, pick, window, cx)
            })
            .collect();
        let list = self.chooser_list("chooser-threads", 0, rows, window, cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(pt(width))
            .h_full()
            .gap(pt(8.0))
            .child(search)
            .children(none)
            .children(pager)
            .child(list)
    }

    fn chooser_files(&self, chooser: &FileChooser, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pal = palette(cx);
        let column = div().flex().flex_col().flex_1().min_w_0().h_full().gap(pt(8.0));
        if chooser.thread.is_none() {
            let hint = "Tệp trong hội thoại đó sẽ hiện ở đây.";
            return column.child(empty_state(lucide::FOLDER_OPEN, "Chọn một hội thoại", hint, cx));
        }
        let search = TextField::new(self.notes.fields.state(Field::Files), "Tìm tên tệp hội thoại").search();
        let reading = chooser.loading.then(|| {
            let line = div().flex().flex_none().items_center().gap(pt(8.0)).role_text(TextRole::Label);
            let turn = spinner("chooser-reading", 14.0, pal.text_secondary);
            line.text_color(pal.text_secondary).child(turn).child("Đang đọc lịch sử tệp…")
        });
        let column = column.child(search).children(reading);
        let Some(page) = &chooser.history else { return column };
        let mut rows: Vec<AnyElement> = Vec::new();
        if page.files.is_empty() {
            let text = if page.next.is_some() {
                "Chưa gặp tệp phù hợp ở phần lịch sử này."
            } else {
                "Không còn tệp phù hợp. Hãy đổi tên tìm kiếm hoặc đồng bộ lịch sử."
            };
            rows.push(div().role_text(TextRole::Label).text_color(pal.text_muted).child(text).into_any_element());
        }
        for (index, file) in page.files.iter().enumerate() {
            let name = file.source.display_name.clone();
            let about = Some((file_kind(&name, false), file_detail(file)));
            let row = ChooserRow { id: format!("chooser-file-{index}").into(), name, file: about };
            let pick = cx.listener(move |view, event: &ClickEvent, _, cx| {
                let Some(chooser) = view.notes.data.chooser.as_mut() else { return };
                chooser.selected = Some(index);
                let job = (event.click_count() == 2).then(|| chooser.attach(index)).flatten();
                view.read_note_history(job, cx);
            });
            rows.push(row.render(chooser.selected == Some(index), !chooser.loading, pick, window, cx));
        }
        if page.next.is_some() {
            let older = cx.listener(|view, _, _, cx| {
                let job = view.notes.data.chooser.as_mut().and_then(FileChooser::older_files);
                view.read_note_history(job, cx);
            });
            let more = TextButton::new("chooser-older", None, "Tìm tiếp phần cũ hơn");
            rows.push(div().flex().child(more.enabled(!chooser.loading).on_click(older)).into_any_element());
        }
        column.child(self.chooser_list("chooser-files", 1, rows, window, cx))
    }

    fn chooser_list(
        &self,
        id: &'static str,
        scroll: usize,
        rows: Vec<AnyElement>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let scroll = &self.notes.chooser_scrolls[scroll];
        let list = div().id(id).flex().flex_col().size_full().gap(pt(8.0)).overflow_y_scroll();
        let overflows = scroll.max_offset().y > gpui::px(0.0);
        let list = list.when(overflows, |list| list.pr(pt(BAR_ROOM))).track_scroll(scroll).children(rows);
        div().relative().flex_1().min_h_0().child(list).child(scrolling::bar(scroll, window, cx))
    }
}

/// A conversation, or a file with its kind and where it came from.
struct ChooserRow {
    id: SharedString,
    name: String,
    file: Option<(String, String)>,
}

impl ChooserRow {
    fn render(
        self,
        on: bool,
        enabled: bool,
        pick: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> AnyElement {
        let pal = palette(cx);
        let line =
            |role, ink: Hsla, text: String| div().truncate().role_text(role).text_color(ink).child(written(text));
        let height = if self.file.is_some() { 46.0 } else { 36.0 };
        let fill = if on { pal.bg_selected } else { pal.bg_elevated };
        let (mark, detail) = match self.file {
            None => (person(&self.name, 24.0, fill).into_any_element(), None),
            Some((kind, detail)) => {
                let badge = div().flex().flex_none().items_center().justify_center().size(pt(32.0)).rounded(pt(6.0));
                let badge = badge.bg(pal.bg_input_track).role_text(TextRole::Caption).strong();
                let badge = badge.text_color(pal.text_secondary).child(kind);
                (badge.into_any_element(), Some(line(TextRole::Caption, pal.text_muted, detail)))
            }
        };
        let gap = if detail.is_some() { 10.0 } else { 8.0 };
        let name = line(TextRole::Body, pal.text_primary, self.name.clone());
        let words = div().flex().flex_col().flex_1().min_w_0().child(name).children(detail);
        Press::new(self.id, self.name)
            .enabled(enabled)
            .radius(8.0)
            .toggle(gpui::accesskit::Role::Button, on)
            .on_click(Some(Rc::new(pick)))
            .render(window, cx)
            .w_full()
            .h(pt(height))
            .px(pt(8.0))
            .gap(pt(gap))
            .when(on, |row| row.bg(pal.bg_selected))
            .when(!on, |row| row.hover(|style| style.bg(pal.bg_hover)))
            .child(mark)
            .child(words)
            .into_any_element()
    }
}
