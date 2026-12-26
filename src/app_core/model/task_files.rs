//! Files of the open task: previews, the image or file being opened, picks on their way and
//! copies left to remove.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use image::RgbaImage;

use crate::note_image::MAX_PREVIEWS;
use crate::personal_notes::NoteAttachment;
use crate::personal_tasks::PersonalTask;
use crate::task_editor::TaskEditor;

#[derive(Default)]
pub struct TaskFiles {
    /// Attached images whose preview came, by relative path.
    pub previews: HashSet<String>,
    previews_requested: bool,
    pub previews_loading: bool,
    pub preview_error: String,
    pub image_loading: Option<String>,
    pub file_loading: Option<String>,
    /// Picks and copies on their way, by account and opening of the editor.
    requests: HashSet<(String, u64)>,
    pub error: String,
    /// Copies to remove, by account.
    pending: HashMap<String, Vec<NoteAttachment>>,
    pub cleanup_warning: String,
}

fn image_paths(task: &PersonalTask) -> impl Iterator<Item = &String> {
    task.attachments.iter().filter_map(|file| match file {
        NoteAttachment::LocalCopy { relative_path, is_image: true, .. } => Some(relative_path),
        _ => None,
    })
}

fn is_copy(file: &NoteAttachment, path: &str) -> bool {
    matches!(file, NoteAttachment::LocalCopy { relative_path, .. } if relative_path == path)
}

impl TaskFiles {
    /// Forget the previews and what is being opened.
    pub fn clear_images(&mut self) {
        self.previews.clear();
        self.previews_requested = false;
        self.previews_loading = false;
        self.preview_error.clear();
        self.image_loading = None;
        self.file_loading = None;
    }

    /// Previews of `task` to ask the worker for.
    pub fn previews_to_load(&mut self, task: &PersonalTask) -> Option<Vec<String>> {
        if self.previews_requested || self.previews_loading {
            return None;
        }
        self.previews_requested = true;
        let paths: Vec<_> = image_paths(task)
            .filter(|path| !self.previews.contains(*path))
            .take(MAX_PREVIEWS.saturating_sub(self.previews.len()))
            .cloned()
            .collect();
        self.previews_loading = !paths.is_empty();
        self.previews_loading.then_some(paths)
    }

    pub fn previews_not_sent(&mut self) {
        self.previews_loading = false;
        self.preview_error = "Chưa tải được ảnh xem trước. Hãy thử lại.".into();
    }

    pub fn retry_previews(&mut self) {
        self.previews_requested = false;
    }

    /// The worker answered [`Self::previews_to_load`]. Gives back the previews to keep.
    pub fn previews_came(
        &mut self,
        task: &PersonalTask,
        images: Vec<(String, RgbaImage)>,
        failed: bool,
    ) -> Vec<(String, RgbaImage)> {
        if !std::mem::take(&mut self.previews_loading) {
            return Vec::new();
        }
        self.preview_error = if failed {
            "Chưa tải được một số ảnh xem trước. Hãy kiểm tra tệp rồi thử lại.".into()
        } else {
            String::new()
        };
        let attached: HashSet<&String> = image_paths(task).collect();
        let mut kept = Vec::new();
        for (path, image) in images {
            if self.previews.len() < MAX_PREVIEWS && attached.contains(&path) {
                self.previews.insert(path.clone());
                kept.push((path, image));
            }
        }
        kept
    }

    /// The worker opened the image asked for as [`Self::image_loading`], or failed (`ok`). Gives
    /// back its name.
    pub fn image_came(&mut self, task: &PersonalTask, path: &str, ok: bool) -> Option<String> {
        if self.image_loading.as_deref() != Some(path) {
            return None;
        }
        self.image_loading = None;
        let name = task.attachments.iter().find_map(|file| match file {
            NoteAttachment::LocalCopy { display_name, is_image: true, .. } if is_copy(file, path) => {
                Some(display_name.clone())
            }
            _ => None,
        })?;
        if !ok {
            self.error = "Không mở được ảnh. Tệp có thể bị thiếu, hỏng hoặc vượt giới hạn giải mã. Hãy thử lại.".into();
        }
        ok.then_some(name)
    }

    /// The worker found the copy asked for as [`Self::file_loading`]. Gives back the path to open.
    pub fn file_came(&mut self, task: &PersonalTask, path: &str, result: Result<PathBuf, String>) -> Option<PathBuf> {
        if self.file_loading.as_deref() != Some(path) {
            return None;
        }
        self.file_loading = None;
        if !task.attachments.iter().any(|file| is_copy(file, path)) {
            return None;
        }
        result.map_err(|error| self.error = error).ok()
    }

    /// Take attachment `index` off `task`.
    pub fn remove(&mut self, task: &mut PersonalTask, index: usize) {
        if index >= task.attachments.len() {
            return;
        }
        if let NoteAttachment::LocalCopy { relative_path, .. } = task.attachments.remove(index) {
            self.previews.remove(&relative_path);
        }
    }

    /// Whether files are being picked or copied for opening `nonce` of the editor.
    pub fn is_picking(&self, account: &str, nonce: u64) -> bool {
        self.requests.contains(&(account.to_owned(), nonce))
    }

    /// Whether files are being picked or copied for any task.
    pub fn any_picking(&self) -> bool {
        !self.requests.is_empty()
    }

    /// The file dialog or copy for `nonce` started, or could not (`sent`).
    pub fn pick_started(&mut self, account: &str, nonce: u64, sent: bool) {
        if sent {
            self.requests.insert((account.to_owned(), nonce));
            self.error.clear();
        } else {
            self.error = "Chưa thêm được tệp. Hãy thử lại.".into();
        }
    }

    /// The files picked for `nonce` were copied: attach them to `editor`, or queue the copies for
    /// removal when that task is not open any more (`None`). Gives back the previews.
    pub fn picked(
        &mut self,
        account: &str,
        nonce: u64,
        editor: Option<&mut TaskEditor>,
        items: Vec<(NoteAttachment, Option<RgbaImage>)>,
        mut errors: Vec<String>,
    ) -> Vec<(String, RgbaImage)> {
        let requested = self.requests.remove(&(account.to_owned(), nonce));
        let Some(editor) = editor.filter(|editor| requested && editor.operation.is_none()) else {
            self.queue_cleanup(account, items.into_iter().map(|(file, _)| file).collect());
            return Vec::new();
        };
        let mut previews = Vec::new();
        for (file, image) in items {
            if let Err(error) = editor.add_attachment(file.clone()) {
                errors.push(error.to_string());
                continue;
            }
            if let (NoteAttachment::LocalCopy { relative_path, .. }, Some(image)) = (file, image) {
                if self.previews.len() < MAX_PREVIEWS {
                    self.previews.insert(relative_path.clone());
                    previews.push((relative_path, image));
                }
            }
        }
        self.error = errors.join("\n");
        previews
    }

    /// Remove the copies among `files` later, unless something still uses them then.
    pub fn queue_cleanup(&mut self, account: &str, files: Vec<NoteAttachment>) {
        let pending = self.pending.entry(account.to_owned()).or_default();
        for file in files {
            if matches!(file, NoteAttachment::LocalCopy { .. }) && !pending.contains(&file) {
                pending.push(file);
            }
        }
        if pending.is_empty() {
            self.pending.remove(account);
        }
    }

    /// The copies of `account` to remove.
    pub fn to_clean(&self, account: &str) -> Option<&Vec<NoteAttachment>> {
        self.pending.get(account)
    }

    /// The notice about copies that are left, if any.
    pub fn cleanup_notice(&self, account: &str) -> Option<&str> {
        if !self.cleanup_warning.is_empty() {
            Some(&self.cleanup_warning)
        } else {
            self.to_clean(account).map(|_| "Còn bản sao tệp chưa dọn. Dữ liệu đã lưu được giữ nguyên.")
        }
    }

    /// The worker looked at `files`; `all` were removed or are still used.
    pub(super) fn cleaned(&mut self, account: &str, files: &[NoteAttachment], all: bool) {
        if !all {
            self.cleanup_warning = "Chưa dọn được một số bản sao tệp. Bấm Thử dọn tệp lại.".into();
            return;
        }
        if let Some(pending) = self.pending.get_mut(account) {
            pending.retain(|file| !files.contains(file));
            if pending.is_empty() {
                self.pending.remove(account);
            }
        }
        self.cleanup_warning.clear();
    }
}
