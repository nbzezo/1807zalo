use super::*;
use crate::personal_notes::NoteAttachment;

impl ZaloGuiApp {
    pub(super) fn clear_task_images(&mut self) {
        self.tasks_ui.data.files.clear_images();
        self.drop_task_pictures();
    }

    /// Drop the textures of the detail pane, which closed or shows another task.
    pub(super) fn drop_task_pictures(&mut self) {
        self.cancel_note_media();
        self.tasks_ui.previews.clear();
        self.tasks_ui.image_opener = None;
        self.clear_task_viewer();
    }

    pub(super) fn clear_task_viewer(&mut self) {
        if let Some((key, _)) = self.tasks_ui.image_view.take() {
            if self
                .acct.dialogs.image_viewer
                .as_ref()
                .is_some_and(|viewer| viewer.tex_key == key)
            {
                self.acct.dialogs.image_viewer = None;
            }
            self.sticker_textures.remove(&key);
            self.texture_lru.remove(&key);
        }
    }

    pub(in crate::gui) fn task_image_current(&self, account: &str, nonce: u64) -> bool {
        self.is_logged_in
            && !self.lock.locked
            && !self.account_switch_in_flight
            && account == self.user_uin
            && nonce == self.tasks_ui.data.detail.nonce
            && account == crate::account_manager::active_uin()
            && self.active_account_epoch == crate::account_manager::account_epoch()
            && self.tasks_ui.data.detail.editor
                .as_ref()
                .is_some_and(|editor| editor.task.account_id == account)
    }

    pub(super) fn request_task_previews(&mut self, task: &PersonalTask) {
        let nonce = self.tasks_ui.data.detail.nonce;
        let files = &mut self.tasks_ui.data.files;
        let Some(paths) = files.previews_to_load(task) else { return; };
        let cmd = WorkerCmd::LoadNotePreviews { task: true, permit: self.notes_ui.data.editor.image_work.permit(), account: task.account_id.clone(), nonce, paths };
        if !WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok()) {
            files.previews_not_sent();
        }
    }

    fn keep_task_previews(&mut self, ctx: &egui::Context, images: Vec<(String, image::RgbaImage)>) {
        let (account, nonce) = (&self.user_uin, self.tasks_ui.data.detail.nonce);
        for (relative, image) in images {
            let texture = ctx.load_texture(format!("task-file-{account}-{nonce}-{relative}"), egui_image(&image), TextureOptions::LINEAR);
            self.tasks_ui.previews.insert(relative, texture);
        }
    }

    pub(in crate::gui) fn accept_task_previews(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        images: Vec<(String, image::RgbaImage)>,
        failed: bool,
    ) {
        if !self.task_image_current(&account, nonce) {
            return;
        }
        let Some(editor) = self.tasks_ui.data.detail.editor.as_ref() else {
            return;
        };
        let kept = self.tasks_ui.data.files.previews_came(&editor.task, images, failed);
        self.keep_task_previews(ctx, kept);
    }

    pub(in crate::gui) fn accept_task_image(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<image::RgbaImage>,
    ) {
        if !self.task_image_current(&account, nonce) {
            return;
        }
        let Some(editor) = self.tasks_ui.data.detail.editor.as_ref() else {
            return;
        };
        let title = self.tasks_ui.data.files.image_came(&editor.task, &relative, image.is_some());
        let (Some(title), Some(image)) = (title, image) else { return; };
        if self.acct.dialogs.image_viewer.is_some() {
            return;
        }
        let key = format!("task-view-{account}-{nonce}");
        self.sticker_textures.insert(
            key.clone(),
            ctx.load_texture(&key, egui_image(&image), TextureOptions::LINEAR),
        );
        let focus = self.tasks_ui.image_opener
            .take()
            .unwrap_or_else(|| Id::unique(("task_title", &account, nonce)));
        self.tasks_ui.image_view = Some((key.clone(), focus));
        self.acct.dialogs.image_viewer = Some(ImageViewerModal {
            tex_key: key.clone(),
            hd_tex_key: None,
            full_url: String::new(),
            title: title.clone(),
            sender: String::new(),
            time: String::new(),
            placing: Placing::default(),
            gallery: vec![GalleryPhoto {
                tex_key: key,
                thumb_url: String::new(),
                full_url: String::new(),
                title,
                sender: String::new(),
                time: String::new(),
            }],
            gallery_index: 0,
        });
    }

    pub(in crate::gui) fn accept_resolved_note_file(
        &mut self,
        task: bool,
        account: String,
        nonce: u64,
        relative: String,
        result: Result<std::path::PathBuf, String>,
    ) {
        if !task {
            self.accept_resolved_local_note(account, nonce, relative, result);
            return;
        }
        if !self.task_image_current(&account, nonce) {
            return;
        }
        let Some(editor) = self.tasks_ui.data.detail.editor.as_ref() else {
            return;
        };
        let files = &mut self.tasks_ui.data.files;
        let Some(path) = files.file_came(&editor.task, &relative, result) else { return; };
        if crate::app_core::desktop::open_external_url(&path.to_string_lossy()).is_err() {
            files.error = "Chưa mở được bản sao tệp. Hãy thử lại.".into();
        }
    }

    pub(super) fn start_task_file_cleanup(&mut self) {
        let in_notes = self.note_live_files(&self.user_uin);
        let Some(job) = self.tasks_ui.data.cleanup_job(&self.user_uin, in_notes) else { return; };
        self.send_task_job(job);
        if !self.tasks_ui.data.loading {
            self.tasks_ui.data.files.cleanup_warning = "Chưa gửi được yêu cầu dọn tệp. Hãy thử lại.".into();
        }
    }

    pub(super) fn task_files_busy(&self) -> bool {
        self.tasks_ui.data.is_picking(&self.user_uin)
    }

    pub(super) fn pick_task_files(
        &mut self,
        mode: attachments::PickMode,
        paths: Option<Vec<std::path::PathBuf>>,
        clipboard_image: bool,
    ) -> bool {
        if self.task_files_busy()
            || self.tasks_ui.data.loading
            || self.lock.locked
            || !self.is_logged_in
            || self.account_switch_in_flight
        {
            return false;
        }
        let nonce = self.tasks_ui.data.detail.nonce;
        let cmd = WorkerCmd::PickNoteAttachments { task: true, account: self.user_uin.clone(), nonce, mode, paths, clipboard_image };
        let sent = WORKER_TX.get().is_some_and(|tx| tx.send(cmd).is_ok());
        self.tasks_ui.data.files.pick_started(&self.user_uin, nonce, sent);
        sent
    }

    pub(super) fn handle_task_file_input(
        &mut self,
        ctx: &egui::Context,
        editor: &crate::task_editor::TaskEditor,
    ) {
        if editor.operation.is_some()
            || self.tasks_ui.data.detail.confirm_discard
            || self.task_files_busy()
            || self.tasks_ui.data.loading
        {
            return;
        }
        let mut paths: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        let paste = paths.is_empty() && is_clipboard_paste_triggered(ctx);
        if paste {
            paths = attachments::read_clipboard_file_list();
        }
        let clipboard_image = paste && paths.is_empty() && clipboard_has_image();
        if paths.is_empty() && !clipboard_image {
            return;
        }
        if self.pick_task_files(attachments::PickMode::Files, Some(paths), clipboard_image) {
            if paste {
                ctx.input_mut(|i| {
                    i.events
                        .retain(|event| !matches!(event, egui::Event::Paste(_)))
                });
            } else {
                ctx.input_mut(|i| i.raw.dropped_files.clear());
            }
        }
    }

    pub(in crate::gui) fn accept_task_attachments(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        items: Vec<(NoteAttachment, Option<image::RgbaImage>)>,
        errors: Vec<String>,
    ) {
        let current = self.task_image_current(&account, nonce);
        let data = &mut self.tasks_ui.data;
        let editor = data.detail.editor.as_mut().filter(|_| current);
        let previews = data.files.picked(&account, nonce, editor, items, errors);
        self.keep_task_previews(ctx, previews);
    }
}
