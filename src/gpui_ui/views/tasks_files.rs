//! Files of the open task: the grid of tiles, adding and removing them, and looking at one.

use gpui::{div, App, AppContext, ClipboardEntry, Context, Div, ParentElement, RenderImage, Styled, Window};

use super::file_chooser::{ChooserEvent, FileChooserView};
use super::workspace::{Workspace, WorkspaceEvent};
use crate::account_manager::active_uin;
use crate::app_core::attachments::{read_clipboard_file_list, PickMode};
use crate::app_core::desktop::open_external_url;
use crate::app_core::events::GuiEvent;
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::gpui_ui::components::notice::section_header;
use crate::gpui_ui::components::tile::{AddFileTile, FileTile};
use crate::gpui_ui::pictures;
use crate::gpui_ui::theme::pt;
use crate::personal_notes::NoteAttachment;
use crate::ui_core::file_kind::file_kind;
use crate::ui_core::navigation::Page;
use crate::ui_core::photo_viewer::GalleryPhoto;

const GAP: f32 = 8.0;
/// Width from which two tiles are side by side.
const TWO_TILES: f32 = 300.0;

type Picture = std::sync::Arc<RenderImage>;

/// The text on the clipboard. Text copied with a picture of it is text; copied files also have
/// one, their paths, which does not count.
pub(super) fn copied_text(cx: &App) -> Option<String> {
    let item = cx.read_from_clipboard()?;
    let has_files = item.entries().iter().any(|entry| matches!(entry, ClipboardEntry::ExternalPaths(_)));
    item.text().filter(|text| !has_files && !text.is_empty())
}

impl Workspace {
    /// Drop the pictures of the pane, which closed or shows another task.
    pub(super) fn drop_task_pictures(&mut self) {
        self.tasks.images.reset();
        self.tasks.previews.clear();
        self.tasks.chooser = None;
    }

    /// Whether an answer about files is for the pane on screen.
    fn is_open_task(&self, account: &str, nonce: u64) -> bool {
        let shown = self.open_editor().is_some_and(|editor| editor.task.account_id == account);
        shown
            && !self.stored_only
            && !self.switching
            && account == self.account.uin
            && account == active_uin()
            && nonce == self.tasks.data.detail.nonce
    }

    /// Ask for the previews that are missing.
    pub(super) fn request_task_previews(&mut self) {
        let data = &mut self.tasks.data;
        let Some(editor) = &data.detail.editor else { return };
        let Some(paths) = data.files.previews_to_load(&editor.task) else { return };
        let (account, nonce) = (editor.task.account_id.clone(), data.detail.nonce);
        let permit = self.tasks.images.permit();
        if !send_command(WorkerCmd::LoadNotePreviews { task: true, permit, account, nonce, paths }) {
            data.files.previews_not_sent();
        }
    }

    fn keep_task_previews(&mut self, previews: Vec<(String, image::RgbaImage)>) {
        let kept = previews.into_iter().map(|(path, image)| (path, pictures::drawable(image)));
        self.tasks.previews.extend(kept);
    }

    /// The worker did something with files of a task.
    pub(super) fn task_files_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) {
        match event {
            GuiEvent::NotePreviewsLoaded { permit, account, nonce, images, failed, .. } => {
                if permit.is_cancelled() || !self.is_open_task(&account, nonce) {
                    return;
                }
                let data = &mut self.tasks.data;
                let Some(editor) = &data.detail.editor else { return };
                let kept = data.files.previews_came(&editor.task, images, failed);
                self.keep_task_previews(kept);
            }
            GuiEvent::NoteImageLoaded { permit, account, nonce, relative, image, .. } => {
                if permit.is_cancelled() || !self.is_open_task(&account, nonce) {
                    return;
                }
                let data = &mut self.tasks.data;
                let Some(editor) = &data.detail.editor else { return };
                let title = data.files.image_came(&editor.task, &relative, image.is_some());
                let (Some(title), Some(image)) = (title, image) else { return };
                let key = format!("task-view-{account}-{nonce}");
                pictures::drop_picture(&key, cx);
                pictures::loaded(key.clone(), image, cx);
                let photo = GalleryPhoto {
                    tex_key: key,
                    thumb_url: String::new(),
                    full_url: String::new(),
                    title,
                    sender: String::new(),
                    time: String::new(),
                };
                cx.emit(WorkspaceEvent::ShowPhoto(std::iter::once(photo).collect(), 0));
            }
            GuiEvent::NoteFileResolved { permit, account, nonce, relative, result, .. } => {
                if permit.is_cancelled() || !self.is_open_task(&account, nonce) {
                    return;
                }
                let data = &mut self.tasks.data;
                let Some(editor) = &data.detail.editor else { return };
                let Some(path) = data.files.file_came(&editor.task, &relative, result) else { return };
                if open_external_url(&path.to_string_lossy()).is_err() {
                    data.files.error = "Chưa mở được bản sao tệp. Hãy thử lại.".into();
                }
            }
            GuiEvent::NoteAttachmentsPicked { account, nonce, items, errors, .. } => {
                let current = self.is_open_task(&account, nonce);
                let data = &mut self.tasks.data;
                let editor = data.detail.editor.as_mut().filter(|_| current);
                let previews = data.files.picked(&account, nonce, editor, items, errors);
                self.keep_task_previews(previews);
            }
            _ => {}
        }
    }

    /// Remove copies nothing uses any more.
    pub(super) fn clean_task_files(&mut self, cx: &mut Context<Self>) {
        let uin = self.account.uin.clone();
        let Some(job) = self.tasks.data.cleanup_job(&uin, Vec::new()) else { return };
        self.send_task_job(job, cx);
        if !self.tasks.data.loading {
            self.tasks.data.files.cleanup_warning = "Chưa gửi được yêu cầu dọn tệp. Hãy thử lại.".into();
        }
    }

    /// Whether files can be added to the open task now.
    pub(super) fn may_add_task_files(&self) -> bool {
        let data = &self.tasks.data;
        self.open_editor().is_some_and(|editor| editor.operation.is_none())
            && !data.loading
            && !data.detail.confirm_discard
            && !data.is_picking(&self.account.uin)
            && !self.stored_only
            && !self.switching
            && !self.wiping
    }

    /// Have files copied for the open task: `paths`, the picture on the clipboard, or what is picked
    /// in a dialog.
    pub(super) fn pick_task_files(
        &mut self,
        mode: PickMode,
        paths: Option<Vec<std::path::PathBuf>>,
        clipboard_image: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.may_add_task_files() {
            return;
        }
        let (account, nonce) = (self.account.uin.clone(), self.tasks.data.detail.nonce);
        let owner = account.clone();
        let sent =
            send_command(WorkerCmd::PickNoteAttachments { task: true, account, nonce, mode, paths, clipboard_image });
        self.tasks.data.files.pick_started(&owner, nonce, sent);
        cx.notify();
    }

    /// Files were dropped on the pane.
    pub(super) fn add_task_files(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if !paths.is_empty() {
            self.pick_task_files(PickMode::Files, Some(paths), false, cx);
        }
    }

    /// Ctrl+V while a task is open: take files or a picture. Text is left to the field with the
    /// cursor. Returns whether there was anything but text.
    pub fn paste_into_task(&mut self, cx: &mut Context<Self>) -> bool {
        if self.page() != Page::Tasks || !self.may_add_task_files() || !self.tasks.pane_shown {
            return false;
        }
        if cx.read_from_clipboard().is_none() || copied_text(cx).is_some() {
            return false;
        }
        let nonce = self.tasks.data.detail.nonce;
        let files = cx.background_executor().spawn(async move { read_clipboard_file_list() });
        cx.spawn(async move |view, cx| {
            let files = files.await;
            let _ = view.update(cx, |view, cx| {
                if view.tasks.data.detail.nonce == nonce {
                    let picture = files.is_empty();
                    view.pick_task_files(PickMode::Files, Some(files), picture, cx);
                }
            });
        })
        .detach();
        true
    }

    fn open_task_file(&mut self, relative: &str, is_image: bool, cx: &mut Context<Self>) {
        let permit = self.tasks.images.permit();
        let (account, nonce) = (self.account.uin.clone(), self.tasks.data.detail.nonce);
        let relative = relative.to_owned();
        let files = &mut self.tasks.data.files;
        let (slot, command, refused) = if is_image {
            let command = WorkerCmd::LoadNoteImage { task: true, permit, account, nonce, relative: relative.clone() };
            (&mut files.image_loading, command, "Chưa gửi được yêu cầu mở ảnh. Hãy thử lại.")
        } else {
            let command = WorkerCmd::ResolveNoteFile { task: true, permit, account, nonce, relative: relative.clone() };
            (&mut files.file_loading, command, "Chưa gửi được yêu cầu mở tệp. Hãy thử lại.")
        };
        if slot.is_some() {
            return;
        }
        if send_command(command) {
            *slot = Some(relative);
        } else {
            files.error = refused.into();
        }
        cx.notify();
    }

    /// "Tệp đính kèm" as tiles, two to a row, with one that adds more.
    pub(super) fn pane_files(&self, width: f32, _: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let files = &self.open_editor()?.task.attachments;
        if files.is_empty() {
            return None;
        }
        let across = if width >= TWO_TILES { 2.0 } else { 1.0 };
        let tile_width = ((width - GAP * (across - 1.0)) / across).floor();
        let tiles = files.iter().enumerate().map(|(at, file)| {
            let tile = match file {
                NoteAttachment::Conversation { source } => {
                    let (name, target) = (source.display_name.clone(), source.clone());
                    let open = cx.listener(move |view, _, _, cx| view.leave_pane_for(target.clone(), cx));
                    FileTile::new(("task-file", at), file_kind(&name, false), name, "Tệp trong hội thoại", open)
                }
                NoteAttachment::LocalCopy { relative_path, display_name, is_image } => {
                    let (path, is_image) = (relative_path.clone(), *is_image);
                    let detail = if is_image { "Ảnh · Xem lớn" } else { "Mở tệp" };
                    let open = cx.listener(move |view, _, _, cx| view.open_task_file(&path, is_image, cx));
                    let kind = file_kind(display_name, is_image);
                    let picture: Option<Picture> = self.tasks.previews.get(relative_path).cloned();
                    FileTile::new(("task-file", at), kind, display_name.clone(), detail, open).picture(picture)
                }
            };
            let tile = tile.on_remove(cx.listener(move |view, _, _, cx| {
                let data = &mut view.tasks.data;
                if let Some(editor) = data.detail.editor.as_mut().filter(|editor| editor.operation.is_none()) {
                    data.files.remove(&mut editor.task, at);
                }
                cx.notify();
            }));
            div().w(pt(tile_width)).child(tile)
        });
        let add = AddFileTile::new("task-file-add", "Thêm hoặc kéo thả tệp", {
            cx.listener(|view, _, _, cx| view.pick_task_files(PickMode::Files, None, false, cx))
        });
        let add = div().w(pt(tile_width)).child(add.enabled(self.may_add_task_files()));
        let grid = div().flex().flex_wrap().gap(pt(GAP)).children(tiles).child(add);
        let title = section_header("Tệp đính kèm", Some(files.len()), false, cx);
        Some(div().flex().flex_col().gap(pt(GAP)).child(title).child(grid))
    }

    /// Choose a file of a conversation in the history on this machine.
    pub(super) fn choose_sent_file(&mut self, cx: &mut Context<Self>) {
        if !self.may_add_task_files() {
            return;
        }
        self.tasks.chooser_wanted = true;
        cx.notify();
    }

    /// Open the chooser that was asked for, where a window is at hand.
    pub(super) fn follow_file_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.tasks.chooser_wanted) {
            return;
        }
        let nonce = self.tasks.data.detail.nonce;
        let loaded = self.data.threads.iter().map(|thread| (thread.id.clone(), thread.name.clone())).collect();
        let (account, locked) = (self.account.uin.clone(), self.locked_threads(cx));
        let chooser = cx.new(|cx| FileChooserView::new(true, account, nonce, (loaded, locked), window, cx));
        let told = cx.subscribe_in(&chooser, window, |view, chooser, event: &ChooserEvent, _, cx| match event {
            ChooserEvent::Closed => {
                view.tasks.chooser = None;
                cx.notify();
            }
            ChooserEvent::Chosen(selection) => {
                let uin = view.account.uin.clone();
                let nonce = view.tasks.data.detail.nonce;
                let import = selection.as_ref().clone().validate_live(&uin, nonce, &view.data.threads);
                let added = import.and_then(|import| {
                    let editor = view.tasks.data.detail.editor.as_mut();
                    let editor = editor.ok_or_else(|| anyhow::anyhow!("Không còn bản nháp công việc."))?;
                    editor.add_attachment(NoteAttachment::Conversation { source: import.source })
                });
                match added {
                    Ok(()) => view.tasks.chooser = None,
                    Err(error) => {
                        let error = error.to_string();
                        chooser.update(cx, |chooser, cx| chooser.refuse(error, cx));
                    }
                }
                cx.notify();
            }
        });
        self.tasks.chooser = Some((chooser, told));
        cx.notify();
    }

    /// The worker read the history of files. Gives the event back when no chooser here asked for it.
    pub fn task_history_came(&mut self, event: GuiEvent, cx: &mut Context<Self>) -> Option<GuiEvent> {
        let GuiEvent::NoteHistory { request, result } = event else { return Some(event) };
        let chooser = self.tasks.chooser.as_ref().map(|(chooser, _)| chooser.clone());
        match chooser.filter(|chooser| chooser.read(cx).awaits(&request)) {
            Some(chooser) => {
                chooser.update(cx, |chooser, cx| chooser.came(result, cx));
                None
            }
            None => Some(GuiEvent::NoteHistory { request, result }),
        }
    }
}
