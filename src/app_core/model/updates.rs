//! Newer releases: whether one is known, its download, and what the screens say about both.

use crate::app_core::events::UpdateCheckResult;
use crate::app_core::settings::AppSettings;
use crate::app_core::worker::{send_command, WorkerCmd};
use crate::release_notes::{CachedRelease, UpdateNotices};
use crate::storage_manager::format_bytes;
use crate::update_flow::{card_text, CheckFacts, CheckPlan, Stage, StagedUpdate, UpdateFlow};

/// Starting again would end the call.
pub const CALL_FIRST: &str = "Đang có cuộc gọi. Hãy kết thúc cuộc gọi rồi thử lại.";
const RESTART_AFTER_CALL: &str = "Kết thúc cuộc gọi rồi bấm Cập nhật để khởi động lại.";
/// Version of the running app.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const CHECKING: &str = "Đang kiểm tra bản cập nhật mới…";
pub const INSTALLS_AFTER: &str = "Ứng dụng sẽ tự động cập nhật và khởi động lại sau khi tải xong.";
pub const PAGE_NOT_OPENED: &str = "Chưa mở được trang phát hành. Hãy thử lại.";
pub const NO_CHECKSUM: &str = "Thiếu mã xác thực SHA-256; chưa thể tự cập nhật.";
pub const CHECKED_FIRST: &str = "Ứng dụng sẽ xác thực tệp trước khi cài và khởi động lại.";
pub const NOTES_NOT_KEPT: &str = "Chưa lưu ghi chú cho phiên bản đang dùng. Hãy kiểm tra cập nhật khi có kết nối mạng.";
pub const NO_NOTES: &str = "Chưa có mô tả cho phiên bản này. Có thể xem trang phát hành trên GitHub.";

pub const INSTALLER_OPENED: &str = "Đã mở bộ cài. Cài xong, hãy mở lại ứng dụng.";

const NOT_SENT: &str = "Chưa gửi được yêu cầu cập nhật. Hãy thử lại.";
const MB: f64 = 1024.0 * 1024.0;

/// State of the search for updates, which every account shares.
#[derive(Default)]
pub struct Updates {
    pub checking: bool,
    pub downloading: bool,
    /// Bytes that came, and all of them.
    pub progress: Option<(u64, u64)>,
    pub status: String,
    /// The newest release, also when it is the running one.
    pub info: Option<UpdateCheckResult>,
    /// The window about the new release is open.
    pub open: bool,
    /// It opened by itself, so it waits until the user stops typing.
    pub waits: bool,
    pub banner_hidden: bool,
    /// The window about the running release was asked for.
    pub notes_open: bool,
    notices: UpdateNotices,
    /// The update that downloads in the background and waits for a click.
    pub flow: UpdateFlow,
}

/// The card about a release that is ready to be installed.
#[derive(Debug, PartialEq, Eq)]
pub struct ReadyCard {
    pub title: String,
    pub text: &'static str,
    pub install: &'static str,
    /// Why installing it did not work, or empty.
    pub error: String,
    pub installing: bool,
}

/// What the user learns from an answer.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Told {
    pub text: Option<String>,
    /// Tell the system about the new release too.
    pub announce: bool,
    /// The settings changed and have to be stored.
    pub store_settings: bool,
}

impl Updates {
    /// A release newer than the running one.
    pub fn newer(&self) -> Option<&UpdateCheckResult> {
        self.info.as_ref().filter(|info| info.has_update)
    }

    /// Look for a release. `silent`: the user did not ask.
    pub fn check(&mut self, silent: bool) {
        self.status.clear();
        self.checking = send_command(WorkerCmd::CheckForUpdates { silent });
    }

    /// Another channel was picked: what is known no longer counts.
    pub fn channel_changed(&mut self) {
        self.info = None;
        self.stop_background();
        self.check(true);
    }

    /// Take the answer to [`Self::check`], or to the search that runs by itself.
    pub fn checked(
        &mut self,
        result: Result<UpdateCheckResult, String>,
        silent: bool,
        settings: &mut AppSettings,
    ) -> Told {
        self.checking = false;
        let mut told = Told::default();
        match result {
            Ok(info) => {
                if info.has_update {
                    self.status = format!(
                        "Đã có phiên bản mới v{} trên GitHub (hiện tại: v{})",
                        info.latest_version, info.current_version
                    );
                    if self.plan(&info, silent, settings)
                        && self.notices.announce(&info.latest_version, silent, &settings.skipped_update_version)
                    {
                        told.text = Some(self.status.clone());
                        told.announce = settings.enable_notifications;
                        self.show(silent);
                    }
                } else {
                    self.plan(&info, silent, settings);
                    self.status = format!("Bạn đang sử dụng phiên bản mới nhất (v{})", info.current_version);
                    told.text = (!silent).then(|| self.status.clone());
                }
                told.store_settings = keep_notes(&info, settings);
                self.info = Some(info);
            }
            Err(error) => {
                self.status = format!("Không kiểm tra được cập nhật: {error}");
                told.text = (!silent).then(|| self.status.clone());
            }
        }
        told
    }

    /// Hand a release that was found to the update in the background. Returns whether the user still
    /// has to be told about it in the window.
    fn plan(&mut self, info: &UpdateCheckResult, silent: bool, settings: &AppSettings) -> bool {
        let package = info.download_url.clone().zip(info.asset_name.clone()).zip(info.expected_sha256.clone());
        let plan = self.flow.on_check(&CheckFacts {
            version: &info.latest_version,
            has_update: info.has_update,
            downloadable: package.is_some(),
            silent,
            auto: settings.auto_download_updates && !self.downloading,
            skipped: &settings.skipped_update_version,
        });
        if let (CheckPlan::Download, Some(((download_url, asset_name), expected_sha256))) = (plan, package) {
            self.open = false;
            let version = info.latest_version.clone();
            if !send_command(WorkerCmd::StageUpdate { version, download_url, asset_name, expected_sha256 }) {
                self.flow.cancel();
            }
        }
        plan == CheckPlan::Announce
    }

    /// The setting that downloads releases in the background was turned on or off.
    pub fn auto_changed(&mut self, settings: &AppSettings) {
        if !settings.auto_download_updates {
            self.stop_background();
        } else if let Some(info) = self.newer().cloned() {
            self.plan(&info, true, settings);
        }
    }

    fn stop_background(&mut self) {
        if *self.flow.stage() != Stage::Idle {
            self.flow.cancel();
            send_command(WorkerCmd::CancelStageUpdate);
        }
    }

    /// The package of the known release that waits for a click.
    pub fn ready(&self) -> Option<&StagedUpdate> {
        self.flow.ready(&self.newer()?.latest_version)
    }

    /// The card at the bottom right, while it is open.
    pub fn card(&self) -> Option<ReadyCard> {
        let (staged, installing) = match self.flow.stage() {
            Stage::Ready(staged) if self.flow.card_visible() => (staged, false),
            Stage::Installing(staged) => (staged, true),
            _ => return None,
        };
        let (title, text, install) = card_text(staged, installing);
        Some(ReadyCard { title, text, install, error: self.flow.error().to_owned(), installing })
    }

    /// Words of the button that installs the new release where it was downloaded already.
    pub fn install_label(&self) -> Option<&'static str> {
        self.ready().map(|staged| card_text(staged, false).2)
    }

    /// Nothing else may be downloaded or installed now.
    pub fn is_busy(&self) -> bool {
        self.downloading || (self.flow.is_busy() && !matches!(self.flow.stage(), Stage::Installed { .. }))
    }

    /// Install the package that is ready. Returns whether there was one, and whether the settings
    /// changed.
    fn install_ready(&mut self, settings: &mut AppSettings) -> Option<bool> {
        let info = self.newer().filter(|info| self.flow.ready(&info.latest_version).is_some()).cloned()?;
        let changed = keep_notes(&info, settings);
        let staged = self.flow.begin_install()?;
        if !send_command(WorkerCmd::InstallStagedUpdate { staged, release_notes: notes_of(&info) }) {
            self.flow.on_install_ended(Err(NOT_SENT.to_owned()));
        }
        self.open = false;
        Some(changed)
    }

    /// Open the window about the new release.
    pub fn show(&mut self, waits: bool) {
        self.open = true;
        self.waits = waits;
        self.banner_hidden = false;
    }

    /// News about the download, in words for the user.
    pub fn download_status(&mut self, downloading: bool, message: &str) {
        self.downloading = downloading;
        if !downloading {
            self.progress = None;
        }
        message.clone_into(&mut self.status);
    }

    pub fn download_progress(&mut self, received: u64, total: u64) {
        self.downloading = true;
        self.progress = Some((received, total));
    }

    /// The new release is in place. Returns what the user is told before the app starts again, which
    /// a call puts off until the user asks for it.
    pub fn installed(&mut self, version: &str, in_call: bool) -> String {
        self.downloading = false;
        self.flow.on_installed(version);
        let next = if in_call { RESTART_AFTER_CALL } else { "Đang khởi động lại…" };
        format!("✅ Đã cập nhật lên v{version} — {next}")
    }

    /// Whether the new release has a file for this computer.
    pub fn has_file(&self) -> bool {
        self.newer().is_some_and(|info| info.download_url.is_some() && info.asset_name.is_some())
    }

    /// Whether that file can also be checked, which the window asks for.
    pub fn can_install(&self) -> bool {
        !self.is_busy() && self.has_file() && self.newer().is_some_and(|info| info.expected_sha256.is_some())
    }

    /// Put the new release in place, after its download unless it is here already. Unsaved work has
    /// to be stored before. Returns whether the settings changed and have to be stored.
    pub fn install(&mut self, settings: &mut AppSettings) -> bool {
        if let Some(changed) = self.install_ready(settings) {
            return changed;
        }
        if self.is_busy() {
            return false;
        }
        let Some(info) = self.newer().cloned() else { return false };
        let (Some(download_url), Some(asset_name)) = (info.download_url.clone(), info.asset_name.clone()) else {
            return false;
        };
        let changed = keep_notes(&info, settings);
        self.downloading = send_command(WorkerCmd::DownloadAndApplyUpdate {
            release_notes: notes_of(&info),
            download_url,
            asset_name,
            target_version: info.latest_version,
            expected_sha256: info.expected_sha256,
        });
        self.progress = self.downloading.then_some((0, info.asset_size));
        if !self.downloading {
            NOT_SENT.clone_into(&mut self.status);
        }
        changed
    }

    /// Never offer this release by itself again.
    pub fn skip(&mut self, settings: &mut AppSettings) {
        if let Some(info) = self.newer() {
            settings.skipped_update_version.clone_from(&info.latest_version);
            self.banner_hidden = true;
        }
        self.stop_background();
    }

    /// Notes about the running release, once kept, and whether the user has not seen them.
    pub fn current_notes(settings: &AppSettings) -> Option<(&CachedRelease, bool)> {
        let release = settings.release_notes_cache.iter().find(|release| release.is_installed(VERSION))?;
        Some((release, !settings.viewed_release_versions.contains(VERSION)))
    }

    /// Percent of the download, once its size is known.
    fn percent(&self) -> Option<f64> {
        let (received, total) = self.progress.filter(|(_, total)| *total > 0)?;
        Some((received as f64 / total as f64 * 100.0).min(100.0))
    }

    /// Text of the button in the title bar, and whether a download goes on.
    pub fn pill(&self) -> Option<(String, bool)> {
        if let Some(text) = self.flow.pill_text() {
            return Some((text, self.is_busy()));
        }
        let info = self.newer()?;
        let text = match (self.downloading, self.percent()) {
            (false, _) => format!("Cập nhật mới v{}", info.latest_version),
            (true, Some(percent)) => format!("Đang cập nhật {percent:.0}%"),
            (true, None) => "Đang tải cập nhật…".to_owned(),
        };
        Some((text, self.downloading))
    }

    pub fn pill_hint(&self) -> String {
        match self.flow.stage() {
            Stage::Idle | Stage::Downloading { .. } => {}
            Stage::Ready(staged) => return format!("Bấm để cài bản v{}", staged.version),
            Stage::Installing(staged) => return card_text(staged, true).1.to_owned(),
            Stage::Installed { .. } => return "Bấm để khởi động lại ứng dụng".to_owned(),
        }
        let version = self.newer().map_or("", |info| &info.latest_version);
        format!("Đã có phiên bản v{version} trên GitHub Releases — Bấm để xem chi tiết & cập nhật tự động")
    }

    /// Text of the strip over the messages, unless the user hid it or skipped the release.
    pub fn banner(&self, settings: &AppSettings) -> Option<String> {
        let version = &self.newer()?.latest_version;
        if self.banner_hidden || self.flow.pill_text().is_some() || settings.skipped_update_version == *version {
            return None;
        }
        Some(match (self.downloading, self.percent()) {
            (false, _) => format!("🚀 Đã có bản cập nhật mới 1807zalo v{version} trên GitHub Releases!"),
            (true, Some(percent)) => format!("⏳ Đang tải bản cập nhật v{version} từ GitHub ({percent:.0}%)…"),
            (true, None) => format!("⏳ Đang tải bản cập nhật v{version} từ GitHub…"),
        })
    }

    /// Row of the account menu, and the version after it.
    pub fn menu_text(&self) -> (&'static str, String) {
        match self.newer() {
            Some(info) => ("Cập nhật mới", format!("(v{})", info.latest_version)),
            None => ("Kiểm tra cập nhật", format!("(v{VERSION})")),
        }
    }

    /// Hint of the button that opens the settings, in the navigation with or without labels.
    pub fn settings_hint(&self, labels: bool) -> String {
        let mark = if labels { "" } else { "🚀 " };
        match self.newer() {
            Some(info) => format!("Cài đặt Zalo ({mark}Có bản cập nhật mới v{})", info.latest_version),
            None => format!("Cài đặt Zalo (v{VERSION})"),
        }
    }

    /// Line under the version on the page of the settings.
    pub fn summary(&self) -> String {
        match &self.info {
            _ if self.checking => CHECKING.to_owned(),
            Some(info) if info.has_update => {
                let size = info.asset_size as f64 / MB;
                let size = if size > 0.1 { format!(" ({size:.1} MB)") } else { String::new() };
                format!("Đã có bản cập nhật mới v{}{size}", info.latest_version)
            }
            Some(_) => "Bạn đang sử dụng phiên bản mới nhất".to_owned(),
            None => "Tự động kiểm tra và nhận bản cập nhật mới".to_owned(),
        }
    }

    /// How far the download is, from 0 to 1, and in words for the page of the settings.
    pub fn download(&self) -> Option<(f32, String)> {
        if !self.downloading {
            return None;
        }
        let (received, total) = self.progress.unwrap_or_default();
        let (part, whole) = (received as f64 / MB, total as f64 / MB);
        Some(match self.percent() {
            Some(percent) => {
                let text = format!("Đang tải gói cập nhật: {part:.1} / {whole:.1} MB ({percent:.0}%)");
                (percent as f32 / 100.0, text)
            }
            None => (0.35, format!("Đang tải gói cập nhật: {part:.1} MB…")),
        })
    }

    /// What goes on in the background, while nothing can be clicked about it.
    pub fn background_line(&self) -> Option<String> {
        self.flow.pill_text().filter(|_| self.is_busy() && !self.downloading)
    }

    /// The same for the window about the new release.
    pub fn download_line(&self) -> Option<String> {
        let (received, total) = self.progress.filter(|_| self.downloading)?;
        Some(format!("Đang tải: {} / {}", format_bytes(received), format_bytes(total)))
    }

    /// What went wrong last, for the page of the settings.
    pub fn failure(&self) -> Option<&str> {
        let failed = self.status.starts_with("Lỗi") || self.status.starts_with("Chưa") || self.status.starts_with("⚠️");
        (failed && !self.downloading).then_some(self.status.as_str())
    }

    /// Heading of the notes on the page of the settings.
    pub fn notes_title(info: &UpdateCheckResult) -> String {
        if info.has_update {
            format!("Có gì mới trong v{}", info.latest_version)
        } else {
            format!("Ghi chú phát hành v{}", info.latest_version)
        }
    }

    /// Versions named in the window about the new release.
    pub fn versions(info: &UpdateCheckResult) -> String {
        format!("Đang dùng: v{} · Phiên bản mới: v{}", info.current_version, info.latest_version)
    }
}

fn notes_of(info: &UpdateCheckResult) -> CachedRelease {
    CachedRelease { version: info.latest_version.clone(), body: info.release_notes.clone(), url: info.html_url.clone() }
}

/// Keep the notes of a release for reading without a network. Returns whether that changed anything.
fn keep_notes(info: &UpdateCheckResult, settings: &mut AppSettings) -> bool {
    let release = notes_of(info);
    if settings.release_notes_cache.contains(&release) {
        return false;
    }
    settings.release_notes_cache.retain(|kept| kept.version != release.version);
    settings.release_notes_cache.push(release);
    true
}
