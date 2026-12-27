//! Policy and state of the background update: a silent check downloads the new version, and the
//! user installs it with one click. Transport and installation live in [`crate::updater`].

use std::path::{Path, PathBuf};

/// Background download failures of one version after which the update is announced the manual way.
pub const MAX_DOWNLOAD_FAILURES: u32 = 3;

/// Folder under the data directory that holds the downloaded package.
pub const STAGING_DIR: &str = "update_staging";

/// A release package that was downloaded and verified, waiting for the user's click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub version: String,
    pub asset_name: String,
    pub path: PathBuf,
    /// Published digest; the file is checked against it again right before installing.
    pub expected_sha256: String,
    /// The running executable can be replaced in place, so the app reopens by itself. Otherwise
    /// the package is an installer that the user has to go through.
    pub relaunches: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Downloading {
        version: String,
        done: u64,
        total: u64,
    },
    Ready(StagedUpdate),
    Installing(StagedUpdate),
    /// The executable was replaced; only the restart is left.
    Installed {
        version: String,
    },
}

/// What a finished update check found.
#[derive(Debug, Clone, Copy)]
pub struct CheckFacts<'a> {
    pub version: &'a str,
    pub has_update: bool,
    /// The release has a package for this platform with a published SHA-256.
    pub downloadable: bool,
    /// The check ran by itself (startup, timer) instead of on the user's request.
    pub silent: bool,
    /// The "Tự động cập nhật" setting.
    pub auto: bool,
    /// The version the user chose to skip; may be empty.
    pub skipped: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckPlan {
    /// Nothing to show or start.
    Quiet,
    /// Tell the user the manual way (dialog, toast, OS notification).
    Announce,
    /// Start the background download; [`UpdateFlow`] is already in [`Stage::Downloading`].
    Download,
    /// The user asked and the package is ready: show the card.
    ShowCard,
}

#[derive(Debug, Default)]
pub struct UpdateFlow {
    stage: Stage,
    card_open: bool,
    /// Why the last install attempt failed, shown on the card.
    error: String,
    failures: (String, u32),
}

impl UpdateFlow {
    pub fn stage(&self) -> &Stage {
        &self.stage
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    /// The package waiting for a click, if it is `version`.
    pub fn ready(&self, version: &str) -> Option<&StagedUpdate> {
        match &self.stage {
            Stage::Ready(staged) if staged.version == version => Some(staged),
            _ => None,
        }
    }

    /// A background download or an install is running, so no other update may start.
    pub fn is_busy(&self) -> bool {
        matches!(self.stage, Stage::Downloading { .. } | Stage::Installing(_) | Stage::Installed { .. })
    }

    pub fn card_visible(&self) -> bool {
        match self.stage {
            Stage::Ready(_) => self.card_open,
            Stage::Installing(_) => true,
            _ => false,
        }
    }

    pub fn open_card(&mut self) {
        self.card_open = true;
    }

    /// "Để sau": the package stays ready and the title bar pill reopens the card.
    pub fn close_card(&mut self) {
        self.card_open = false;
    }

    /// Decide what to do with a finished check, and enter [`Stage::Downloading`] when it says so.
    pub fn on_check(&mut self, facts: &CheckFacts<'_>) -> CheckPlan {
        if matches!(self.stage, Stage::Installing(_) | Stage::Installed { .. }) {
            return CheckPlan::Quiet;
        }
        if !facts.has_update {
            if matches!(self.stage, Stage::Ready(_)) {
                self.reset();
            }
            return CheckPlan::Quiet;
        }
        if self.ready(facts.version).is_some() {
            if facts.silent {
                return CheckPlan::Quiet;
            }
            self.open_card();
            return CheckPlan::ShowCard;
        }
        if !facts.silent {
            return CheckPlan::Announce;
        }
        if facts.version == facts.skipped || matches!(self.stage, Stage::Downloading { .. }) {
            return CheckPlan::Quiet;
        }
        let gave_up = self.failures.0 == facts.version && self.failures.1 >= MAX_DOWNLOAD_FAILURES;
        if !facts.auto || !facts.downloadable || gave_up {
            return CheckPlan::Announce;
        }
        self.reset();
        self.stage = Stage::Downloading { version: facts.version.to_owned(), done: 0, total: 0 };
        CheckPlan::Download
    }

    pub fn on_progress(&mut self, version: &str, done: u64, total: u64) {
        if let Stage::Downloading { version: current, done: d, total: t } = &mut self.stage {
            if current == version {
                (*d, *t) = (done, total);
            }
        }
    }

    /// Take the result of the background download of `version`. A result nobody waits for (the
    /// setting was turned off meanwhile) is ignored. Returns whether it was used.
    pub fn on_staged(&mut self, version: &str, result: Result<StagedUpdate, String>) -> bool {
        if !matches!(&self.stage, Stage::Downloading { version: current, .. } if current == version) {
            return false;
        }
        match result {
            Ok(staged) => {
                self.stage = Stage::Ready(staged);
                self.card_open = true;
                self.failures = Default::default();
            }
            Err(_) => {
                self.stage = Stage::Idle;
                if self.failures.0 != version {
                    self.failures = (version.to_owned(), 0);
                }
                self.failures.1 += 1;
            }
        }
        true
    }

    /// The user clicked install: hand out the package once.
    pub fn begin_install(&mut self) -> Option<StagedUpdate> {
        let Stage::Ready(staged) = &self.stage else {
            return None;
        };
        let staged = staged.clone();
        self.error.clear();
        self.stage = Stage::Installing(staged.clone());
        Some(staged)
    }

    /// The executable was replaced; the app is about to restart.
    pub fn on_installed(&mut self, version: &str) {
        self.reset();
        self.stage = Stage::Installed { version: version.to_owned() };
    }

    /// The installer was opened (`Ok`) or the install failed (`Err`): the package stays ready.
    pub fn on_install_ended(&mut self, result: Result<(), String>) {
        let Stage::Installing(staged) = &self.stage else {
            return;
        };
        self.stage = Stage::Ready(staged.clone());
        self.card_open = result.is_err();
        self.error = result.err().unwrap_or_default();
    }

    /// Forget a download or a ready package (version skipped, or the setting turned off).
    pub fn cancel(&mut self) {
        if !matches!(self.stage, Stage::Installing(_) | Stage::Installed { .. }) {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.card_open = false;
        self.error.clear();
    }

    /// Text of the title bar pill, or `None` when the background update has nothing to show.
    pub fn pill_text(&self) -> Option<String> {
        Some(match &self.stage {
            Stage::Idle => return None,
            Stage::Downloading { done, total, .. } => match percent(*done, *total) {
                Some(pct) => format!("Đang tải bản mới… {pct}%"),
                None => "Đang tải bản mới…".to_owned(),
            },
            Stage::Ready(_) => "Bản mới đã sẵn sàng".to_owned(),
            Stage::Installing(staged) => format!("Đang cài v{}…", staged.version),
            Stage::Installed { version } => format!("Đã cài v{version}, chờ mở lại"),
        })
    }
}

/// Whole percent of a transfer, or `None` while its size is unknown.
pub fn percent(done: u64, total: u64) -> Option<u64> {
    (total > 0).then(|| (done.min(total) as u128 * 100 / total as u128) as u64)
}

/// Title, text and main button of the update card. It promises a relaunch only when the app can
/// really replace itself.
pub fn card_text(staged: &StagedUpdate, installing: bool) -> (String, &'static str, &'static str) {
    let version = &staged.version;
    match (installing, staged.relaunches) {
        (false, true) => (
            format!("Bản cập nhật v{version} đã sẵn sàng"),
            "Đã tải xong và kiểm tra tệp. Bấm để cài, ứng dụng sẽ tự mở lại sau khoảng 10 giây. Ghi chú đang soạn được lưu trước khi cài.",
            INSTALL_LABEL,
        ),
        (false, false) => (
            format!("Bản cập nhật v{version} đã sẵn sàng"),
            "Đã tải xong và kiểm tra tệp. Bấm để mở bộ cài rồi làm theo hướng dẫn. Cài xong, hãy tự mở lại ứng dụng.",
            "Mở bộ cài",
        ),
        (true, true) => (
            format!("Đang cài v{version}…"),
            "Ứng dụng sẽ đóng rồi tự mở lại. Không cần đăng nhập lại.",
            INSTALL_LABEL,
        ),
        (true, false) => (format!("Đang mở bộ cài v{version}…"), "Làm theo hướng dẫn của bộ cài.", "Mở bộ cài"),
    }
}

/// Main button when the app replaces and reopens itself.
pub const INSTALL_LABEL: &str = "Cập nhật và mở lại";

/// Where the package of a release is kept under `root`.
///
/// # Errors
/// Rejects a version or asset name that is not a plain file name.
pub fn staged_path(root: &Path, version: &str, asset_name: &str) -> Result<PathBuf, String> {
    let name = format!("{version}-{asset_name}");
    crate::updater::validate_asset_name(asset_name)?;
    crate::updater::validate_asset_name(&name)?;
    Ok(root.join(STAGING_DIR).join(name))
}

/// Read a kept package back and check it with the same rules as a fresh download.
///
/// # Errors
/// Returns the read error or the failed integrity check.
pub fn read_staged(path: &Path, asset_name: &str, expected_sha256: &str) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Đọc gói cập nhật đã tải thất bại: {e}"))?;
    crate::updater::verify_asset_integrity(asset_name, &bytes, Some(expected_sha256))?;
    Ok(bytes)
}

/// Keep verified package bytes at `path` and drop packages of other versions.
///
/// # Errors
/// Returns filesystem errors; a partly written file is never left under `path`.
pub fn keep_package(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("Đường dẫn cập nhật thiếu thư mục")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Không tạo được thư mục cập nhật: {e}"))?;
    clear_packages(dir, Some(path));
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)
        .and_then(|()| std::fs::rename(&part, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Không lưu được gói cập nhật: {e}")
        })
}

/// Delete the files in the staging folder `dir`, except `keep`.
pub fn clear_packages(dir: &Path, keep: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if Some(path.as_path()) != keep && path.is_file() {
            let _ = std::fs::remove_file(path);
        }
    }
}
