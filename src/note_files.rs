//! Owned note copies. Cleanup is candidate-based, never a directory sweep.
use crate::personal_notes::{NoteAttachment, PersonalNote, PersonalNotes};
use anyhow::{bail, Context, Result};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};

pub struct NoteFiles {
    root: PathBuf,
    account: String,
}

/// A cleanup failure must not turn a successful database commit into a failed save.
pub struct FileCommit<T> {
    pub committed: T,
    pub cleanup_errors: Vec<String>,
}

fn reject_link(metadata: &fs::Metadata) -> Result<()> {
    if metadata.file_type().is_symlink() {
        bail!("Không dùng liên kết trong thư mục tệp ghi chú");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            bail!("Không dùng điểm chuyển hướng trong thư mục tệp ghi chú");
        }
    }
    Ok(())
}

// shortcut: trusted directories must stay stable during I/O; use relative directory handles for hostile concurrent replacements.
fn checked_directory(path: &Path) -> Result<()> {
    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let metadata =
            fs::symlink_metadata(ancestor).context("Không đọc được thư mục tệp ghi chú")?;
        reject_link(&metadata)?;
        if !metadata.is_dir() {
            bail!("Thư mục tệp ghi chú không hợp lệ");
        }
    }
    Ok(())
}

impl NoteFiles {
    /// `accounts_root` is an existing trusted data directory, injectable in tests.
    pub fn new(accounts_root: &Path, account: &str) -> Result<Self> {
        if !crate::account_manager::is_safe_uin(account) {
            bail!("Mã tài khoản không hợp lệ");
        }
        let base = std::path::absolute(accounts_root)?;
        if base.components().any(|c| matches!(c, Component::ParentDir)) {
            bail!("Thư mục tệp ghi chú không hợp lệ");
        }
        checked_directory(&base)?;
        let mut root = base;
        for part in [account, "note_files"] {
            root.push(part);
            match fs::create_dir(&root) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error).context("Không tạo được thư mục tệp ghi chú"),
            }
            checked_directory(&root)?;
        }
        Ok(Self {
            root,
            account: account.to_owned(),
        })
    }

    fn owned_path(&self, relative: &str) -> Result<PathBuf> {
        // Only generated flat names are owned; legacy/untrusted metadata cannot delete files.
        let (stem, extension) = relative.split_once('.').unwrap_or((relative, ""));
        if stem.len() != 32
            || !stem.bytes().all(|b| b.is_ascii_hexdigit())
            || extension.len() > 16
            || !extension.bytes().all(|b| b.is_ascii_alphanumeric())
            || relative.ends_with('.')
        {
            bail!("Đường dẫn bản sao ghi chú không hợp lệ");
        }
        checked_directory(&self.root)?;
        Ok(self.root.join(relative))
    }

    pub fn resolve(&self, relative: &str) -> Result<PathBuf> {
        let path = self.owned_path(relative)?;
        let metadata = fs::symlink_metadata(&path).context("Không tìm thấy bản sao tệp ghi chú")?;
        reject_link(&metadata)?;
        if !metadata.is_file() {
            bail!("Bản sao tệp ghi chú không hợp lệ");
        }
        Ok(path)
    }

    /// Blocking I/O: invoke from the existing attachment worker, not a render frame.
    pub fn copy_from(&self, source: &Path, is_image: bool) -> Result<NoteAttachment> {
        let metadata = fs::symlink_metadata(source).context("Không đọc được tệp đã chọn")?;
        reject_link(&metadata)?;
        if !metadata.is_file() {
            bail!("Hãy chọn một tệp thông thường");
        }
        if let Some(parent) = std::path::absolute(source)?.parent() {
            checked_directory(parent)?;
        }
        let display_name = source
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .context("Tên tệp không hợp lệ")?
            .to_owned();
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random)
            .map_err(|_| anyhow::anyhow!("Không tạo được mã tệp ghi chú"))?;
        let mut relative: String = random.iter().map(|b| format!("{b:02x}")).collect();
        if let Some(ext) = source.extension().and_then(|e| e.to_str()).filter(|e| {
            !e.is_empty() && e.len() <= 16 && e.bytes().all(|b| b.is_ascii_alphanumeric())
        }) {
            relative.push('.');
            relative.push_str(ext);
        }
        let destination = self.owned_path(&relative)?;
        let mut input_options = fs::OpenOptions::new();
        input_options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            input_options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            input_options.custom_flags(libc::O_NOFOLLOW);
        }
        let mut input = input_options
            .open(source)
            .context("Không mở được tệp đã chọn")?;
        reject_link(&input.metadata()?)?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)
            .context("Không tạo được bản sao tệp ghi chú")?;
        let copied = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
        drop(output);
        if let Err(error) = copied {
            let _ = fs::remove_file(&destination);
            return Err(error).context("Chưa sao chép được tệp. Hãy thử lại");
        }
        Ok(NoteAttachment::LocalCopy {
            relative_path: relative,
            display_name,
            is_image,
        })
    }

    fn guard(&self, notes: &PersonalNotes<'_>) -> Result<()> {
        if self.account != notes.account() {
            bail!("Tệp ghi chú thuộc tài khoản khác");
        }
        if !notes.is_autocommit() {
            bail!("Hãy hoàn tất giao dịch trước khi dọn tệp ghi chú");
        }
        Ok(())
    }

    /// Candidates come from the previous committed note or an explicitly discarded draft.
    /// Never pass every file on disk: another unsaved draft may still own a copy.
    pub fn cleanup_candidates(
        &self,
        notes: &PersonalNotes<'_>,
        candidates: &[NoteAttachment],
    ) -> Result<Vec<String>> {
        self.cleanup_candidates_except(notes, candidates, &[])
    }

    /// Live drafts protect copies independently of the latest committed snapshot.
    pub fn cleanup_candidates_except(
        &self,
        notes: &PersonalNotes<'_>,
        candidates: &[NoteAttachment],
        protected: &[NoteAttachment],
    ) -> Result<Vec<String>> {
        self.guard(notes)?;
        let mut referenced = notes.local_copy_paths()?;
        for attachment in protected {
            if let NoteAttachment::LocalCopy { relative_path, .. } = attachment {
                referenced.insert(relative_path.clone());
            }
        }
        let candidates: HashSet<_> = candidates
            .iter()
            .filter_map(|attachment| match attachment {
                NoteAttachment::LocalCopy { relative_path, .. } => Some(relative_path),
                _ => None,
            })
            .collect();
        let mut errors = Vec::new();
        for relative in candidates {
            if referenced.contains(relative) {
                continue;
            }
            let result = (|| -> Result<()> {
                let path = self.owned_path(relative)?;
                match fs::symlink_metadata(&path) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                    Err(error) => return Err(error.into()),
                    Ok(metadata) => {
                        reject_link(&metadata)?;
                        if !metadata.is_file() {
                            bail!("Bản sao tệp ghi chú không hợp lệ");
                        }
                    }
                }
                fs::remove_file(path).context("Chưa dọn được bản sao không còn dùng")
            })();
            if let Err(error) = result {
                errors.push(error.to_string());
            }
        }
        Ok(errors)
    }

    pub fn save(
        &self,
        notes: &PersonalNotes<'_>,
        draft: &PersonalNote,
        now_ms: i64,
    ) -> Result<FileCommit<PersonalNote>> {
        self.guard(notes)?;
        let previous = draft.id.map(|id| notes.load(id)).transpose()?.flatten();
        let committed = notes.save(draft, now_ms)?;
        let candidates = previous.map(|note| note.attachments).unwrap_or_default();
        let cleanup_errors = self
            .cleanup_candidates(notes, &candidates)
            .unwrap_or_else(|e| vec![e.to_string()]);
        Ok(FileCommit {
            committed,
            cleanup_errors,
        })
    }

    pub fn delete_permanently(
        &self,
        notes: &PersonalNotes<'_>,
        id: i64,
        revision: i64,
    ) -> Result<FileCommit<()>> {
        self.guard(notes)?;
        let previous = notes.load(id)?.context("Không tìm thấy ghi chú")?;
        notes.delete_permanently(id, revision)?;
        let cleanup_errors = self
            .cleanup_candidates(notes, &previous.attachments)
            .unwrap_or_else(|e| vec![e.to_string()]);
        Ok(FileCommit {
            committed: (),
            cleanup_errors,
        })
    }
}
