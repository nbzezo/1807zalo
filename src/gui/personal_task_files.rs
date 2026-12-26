use super::*;
use crate::personal_notes::NoteAttachment;

#[derive(Default)]
pub(super) struct TaskFilesUi {
    pub previews_requested: bool,
    pub previews_loading: bool,
    pub preview_error: String,
    pub image_loading: Option<String>,
    pub file_loading: Option<String>,
    pub image_view: Option<(String, Id)>,
    pub image_opener: Option<Id>,
    pub requests: std::collections::HashSet<(String, u64)>,
    pub previews: HashMap<String, TextureHandle>,
    pub error: String,
    pub pending: HashMap<String, Vec<NoteAttachment>>,
    pub cleanup_warning: String,
}

impl ZaloGuiApp {
    pub(super) fn clear_task_images(&mut self) {
        self.cancel_note_media();
        self.tasks_ui.files.previews.clear();
        self.tasks_ui.files.previews_requested = false;
        self.tasks_ui.files.previews_loading = false;
        self.tasks_ui.files.preview_error.clear();
        self.tasks_ui.files.image_loading = None;
        self.tasks_ui.files.file_loading = None;
        self.tasks_ui.files.image_opener = None;
        self.clear_task_viewer();
    }

    pub(super) fn clear_task_viewer(&mut self) {
        if let Some((key, _)) = self.tasks_ui.files.image_view.take() {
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
            && nonce == self.tasks_ui.editor_nonce
            && account == crate::account_manager::active_uin()
            && self.active_account_epoch == crate::account_manager::account_epoch()
            && self
                .tasks_ui
                .editor
                .as_ref()
                .is_some_and(|editor| editor.task.account_id == account)
    }

    pub(super) fn request_task_previews(&mut self, task: &PersonalTask) {
        if self.tasks_ui.files.previews_requested || self.tasks_ui.files.previews_loading {
            return;
        }
        let paths: Vec<_> = task
            .attachments
            .iter()
            .filter_map(|file| match file {
                NoteAttachment::LocalCopy {
                    relative_path,
                    is_image: true,
                    ..
                } if !self.tasks_ui.files.previews.contains_key(relative_path) => {
                    Some(relative_path.clone())
                }
                _ => None,
            })
            .take(
                crate::note_image::MAX_PREVIEWS.saturating_sub(self.tasks_ui.files.previews.len()),
            )
            .collect();
        self.tasks_ui.files.previews_requested = true;
        if paths.is_empty() {
            return;
        }
        self.tasks_ui.files.previews_loading = WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::LoadNotePreviews {
                task: true,
                permit: self.notes_ui.data.editor.image_work.permit(),
                account: task.account_id.clone(),
                nonce: self.tasks_ui.editor_nonce,
                paths,
            })
            .is_ok()
        });
        if !self.tasks_ui.files.previews_loading {
            self.tasks_ui.files.preview_error = "Chưa tải được ảnh xem trước. Hãy thử lại.".into();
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
        if !self.task_image_current(&account, nonce) || !self.tasks_ui.files.previews_loading {
            return;
        }
        self.tasks_ui.files.previews_loading = false;
        let Some(editor) = self.tasks_ui.editor.as_ref() else {
            return;
        };
        for (relative, image) in images {
            if self.tasks_ui.files.previews.len() >= crate::note_image::MAX_PREVIEWS {
                break;
            }
            if editor.task.attachments.iter().any(|file| matches!(file, NoteAttachment::LocalCopy { relative_path, is_image: true, .. } if relative_path == &relative)) {
                self.tasks_ui.files.previews.insert(relative.clone(), ctx.load_texture(format!("task-file-{account}-{nonce}-{relative}"), egui_image(&image), TextureOptions::LINEAR));
            }
        }
        self.tasks_ui.files.preview_error = if failed {
            "Chưa tải được một số ảnh xem trước. Hãy kiểm tra tệp rồi thử lại.".into()
        } else {
            String::new()
        };
    }

    pub(in crate::gui) fn accept_task_image(
        &mut self,
        ctx: &egui::Context,
        account: String,
        nonce: u64,
        relative: String,
        image: Option<image::RgbaImage>,
    ) {
        if !self.task_image_current(&account, nonce)
            || self.tasks_ui.files.image_loading.as_deref() != Some(relative.as_str())
        {
            return;
        }
        self.tasks_ui.files.image_loading = None;
        let Some(title) = self.tasks_ui.editor.as_ref().and_then(|editor| {
            editor.task.attachments.iter().find_map(|file| match file {
                NoteAttachment::LocalCopy {
                    relative_path,
                    display_name,
                    is_image: true,
                } if relative_path == &relative => Some(display_name.clone()),
                _ => None,
            })
        }) else {
            return;
        };
        let Some(image) = image else {
            self.tasks_ui.files.error = "Không mở được ảnh. Tệp có thể bị thiếu, hỏng hoặc vượt giới hạn giải mã. Hãy thử lại.".into();
            return;
        };
        if self.acct.dialogs.image_viewer.is_some() {
            return;
        }
        let key = format!("task-view-{account}-{nonce}");
        self.sticker_textures.insert(
            key.clone(),
            ctx.load_texture(&key, egui_image(&image), TextureOptions::LINEAR),
        );
        let focus = self
            .tasks_ui
            .files
            .image_opener
            .take()
            .unwrap_or_else(|| Id::unique(("task_title", &account, nonce)));
        self.tasks_ui.files.image_view = Some((key.clone(), focus));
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
        if !self.task_image_current(&account, nonce)
            || self.tasks_ui.files.file_loading.as_deref() != Some(relative.as_str())
        {
            return;
        }
        self.tasks_ui.files.file_loading = None;
        if !self.tasks_ui.editor.as_ref().is_some_and(|editor| editor.task.attachments.iter().any(|file| matches!(file, NoteAttachment::LocalCopy { relative_path, .. } if relative_path == &relative))) { return; }
        let result = result.and_then(|path| {
            crate::app_core::desktop::open_external_url(&path.to_string_lossy())
                .map_err(|_| "Chưa mở được bản sao tệp. Hãy thử lại.".to_owned())
        });
        if let Err(error) = result {
            self.tasks_ui.files.error = error;
        }
    }

    pub(super) fn queue_task_file_cleanup(
        &mut self,
        account: &str,
        candidates: Vec<NoteAttachment>,
    ) {
        let pending = self
            .tasks_ui
            .files
            .pending
            .entry(account.into())
            .or_default();
        for file in candidates {
            if matches!(file, NoteAttachment::LocalCopy { .. }) && !pending.contains(&file) {
                pending.push(file);
            }
        }
        if pending.is_empty() {
            self.tasks_ui.files.pending.remove(account);
        }
    }

    pub(super) fn start_task_file_cleanup(&mut self) {
        if self.tasks_ui.editor.is_some() || !self.tasks_ui.files.requests.is_empty() {
            return;
        }
        let Some(candidates) = self.tasks_ui.files.pending.get(&self.user_uin).cloned() else {
            return;
        };
        let mut protected = self.note_live_files(&self.user_uin);
        protected.extend(self.tasks_ui.recovery.live_files(&self.user_uin));
        self.tasks_ui.files.cleanup_warning.clear();
        self.send_task_job(TaskJob::Cleanup {
            candidates,
            protected,
        });
        if !self.tasks_ui.loading {
            self.tasks_ui.files.cleanup_warning =
                "Chưa gửi được yêu cầu dọn tệp. Hãy thử lại.".into();
        }
    }

    pub(super) fn task_files_busy(&self) -> bool {
        self.tasks_ui
            .files
            .requests
            .contains(&(self.user_uin.clone(), self.tasks_ui.editor_nonce))
    }

    pub(super) fn pick_task_files(
        &mut self,
        mode: attachments::PickMode,
        paths: Option<Vec<std::path::PathBuf>>,
        clipboard_image: bool,
    ) -> bool {
        if self.task_files_busy()
            || self.tasks_ui.loading
            || self.lock.locked
            || !self.is_logged_in
            || self.account_switch_in_flight
        {
            return false;
        }
        let nonce = self.tasks_ui.editor_nonce;
        let account = self.user_uin.clone();
        if WORKER_TX.get().is_some_and(|tx| {
            tx.send(WorkerCmd::PickNoteAttachments {
                task: true,
                account: account.clone(),
                nonce,
                mode,
                paths,
                clipboard_image,
            })
            .is_ok()
        }) {
            self.tasks_ui.files.requests.insert((account, nonce));
            self.tasks_ui.files.error.clear();
            true
        } else {
            self.tasks_ui.files.error = "Chưa thêm được tệp. Hãy thử lại.".into();
            false
        }
    }

    pub(super) fn handle_task_file_input(
        &mut self,
        ctx: &egui::Context,
        editor: &crate::task_editor::TaskEditor,
    ) {
        if editor.operation.is_some()
            || self.tasks_ui.confirm_discard
            || self.task_files_busy()
            || self.tasks_ui.loading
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
        let requested = self
            .tasks_ui
            .files
            .requests
            .remove(&(account.clone(), nonce));
        let active = requested
            && self.is_logged_in
            && !self.lock.locked
            && !self.account_switch_in_flight
            && account == self.user_uin
            && nonce == self.tasks_ui.editor_nonce
            && self.tasks_ui.editor.as_ref().is_some_and(|editor| {
                editor.task.account_id == account && editor.operation.is_none()
            });
        if !active {
            self.queue_task_file_cleanup(
                &account,
                items.into_iter().map(|(file, _)| file).collect(),
            );
            return;
        }
        if let Some(editor) = self.tasks_ui.editor.as_mut() {
            let mut errors = errors;
            for (file, preview) in items {
                if let Err(error) = editor.add_attachment(file.clone()) {
                    errors.push(error.to_string());
                    continue;
                }
                if let (NoteAttachment::LocalCopy { relative_path, .. }, Some(image)) =
                    (file, preview)
                {
                    if self.tasks_ui.files.previews.len() < crate::note_image::MAX_PREVIEWS {
                        self.tasks_ui.files.previews.insert(
                            relative_path.clone(),
                            ctx.load_texture(
                                format!("task-file-{account}-{nonce}-{relative_path}"),
                                egui_image(&image),
                                TextureOptions::LINEAR,
                            ),
                        );
                    }
                }
            }
            self.tasks_ui.files.error = errors.join("\n");
        }
    }
}
