use anyhow::{Context, Result};
use zalo_rust::{
    release_notes::{self, CachedRelease, NoteItem, NoteSection, UpdateNotices},
    updater,
};

#[test]
fn plain_groups_preserve_feature_names_and_hide_empty_installation_sections() {
    let body = "# Phiên bản mới\n## 🚀 Tính năng mới\n- ✨ Task cá nhân\n## Cải tiến\n- 📎 Tệp từ hội thoại\n## 🐛 Sửa lỗi\n- ✅ Giữ tiêu điểm khi gõ\n## Installation\n- sudo apt install app\n```\n- không hiện\n```\n| SHA | file |\n![logo](image.png)";
    assert_eq!(
        release_notes::groups(body),
        vec![
            ("Tính năng mới".to_owned(), vec!["Task cá nhân".to_owned()]),
            ("Cải tiến".to_owned(), vec!["Tệp từ hội thoại".to_owned()]),
            ("Sửa lỗi".to_owned(), vec!["Giữ tiêu điểm khi gõ".to_owned()]),
        ]
    );
    assert!(release_notes::groups("").is_empty());
    assert_eq!(release_notes::plain_line("- 🚀 C++ và @All"), "C++ và @All");
}

#[test]
fn github_release_body_keeps_headings_bold_leads_and_drops_generated_noise() {
    let body = "Xem [hướng dẫn cài đặt](https://example.invalid/CAI_DAT.md) và [tính năng](https://example.invalid/T.md).\n\n\n### Công việc: chế độ Bảng\n\n- **Bàn phím**: ↑/↓ chuyển dòng, xem [tài liệu](https://example.invalid/x).\n- Không có tiêu đề\n\n### Sửa lỗi\n\n- **Hội thoại:** Xóa trên máy trước.\n\n<!-- Release notes generated using configuration -->\n\n## What's Changed\n### 📦 Thay đổi khác (Other Changes)\n* PR title by @someone in https://example.invalid/pull/5\n\n**Full Changelog**: https://example.invalid/compare/a...b";
    assert_eq!(
        release_notes::sections(body),
        vec![
            NoteSection {
                heading: "Công việc: chế độ Bảng".to_owned(),
                items: vec![
                    NoteItem {
                        title: Some("Bàn phím".to_owned()),
                        text: "↑/↓ chuyển dòng, xem tài liệu.".to_owned(),
                    },
                    NoteItem { title: None, text: "Không có tiêu đề".to_owned() },
                ],
            },
            NoteSection {
                heading: "Sửa lỗi".to_owned(),
                items: vec![NoteItem {
                    title: Some("Hội thoại".to_owned()),
                    text: "Xóa trên máy trước.".to_owned(),
                }],
            },
        ]
    );
    let intro = release_notes::sections("Bản vá nhỏ.\n## Fixes\n- A\n## Fixes\n- B");
    assert_eq!(intro[0].heading, "");
    assert_eq!(intro[0].items[0].text, "Bản vá nhỏ.");
    assert_eq!(intro[1].heading, "Sửa lỗi");
    assert_eq!(intro[1].items.len(), 2, "repeated headings merge");
}

#[test]
fn automatic_notice_is_once_per_version_and_manual_can_view_skipped_release() {
    let mut notices = UpdateNotices::default();
    assert!(notices.announce("0.6.0", true, ""));
    assert!(!notices.announce("0.6.0", true, ""));
    assert!(notices.announce("0.7.0", true, ""));
    assert!(!notices.announce("0.6.0", true, ""));
    assert!(!notices.announce("0.8.0", true, "0.8.0"));
    assert!(notices.announce("0.8.0", false, "0.8.0"));
    assert!(UpdateNotices::default().announce("0.6.0", true, ""));
}

#[test]
fn fake_github_stable_beta_missing_notes_and_offline_cache_match_actual_version() -> Result<()> {
    let releases = serde_json::json!([
        {"tag_name":"v0.6.0-beta.1","prerelease":true,"body":"## Tính năng mới\n- Task"},
        {"tag_name":"v0.5.1","body":""},
        {"tag_name":"v0.9.0","draft":true}
    ]);
    let releases = releases.as_array().context("fixtures")?;
    let stable = updater::select_best_github_release(releases, false).context("stable")?;
    let beta = updater::select_best_github_release(releases, true).context("beta")?;
    let stable = updater::parse_github_release_value(
        stable,
        "0.5.0",
        "sample/app",
        "windows",
        "x86_64",
        false,
    );
    let beta =
        updater::parse_github_release_value(beta, "0.5.0", "sample/app", "windows", "x86_64", true);
    assert_eq!(stable.latest_version, "0.5.1");
    assert!(stable.has_update && stable.release_notes.is_empty());
    assert!(stable.html_url.ends_with("/v0.5.1"));
    assert_eq!(beta.latest_version, "0.6.0-beta.1");
    assert!(beta.has_update);
    let cache = CachedRelease {
        version: beta.latest_version,
        body: beta.release_notes,
        url: beta.html_url,
    };
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("fixture randomness"))?;
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let root = std::env::temp_dir().join(format!("release-notes-{id}"));
    std::fs::create_dir(&root)?;
    let result = (|| -> Result<()> {
        cache.save_before_install(&root)?;
        assert_eq!(
            release_notes::load_installed(&root, &cache.version)?,
            Some(cache.clone())
        );
        assert!(release_notes::load_installed(&root, "0.5.0")?.is_none());
        assert!(!cache.is_installed("0.5.0"));
        assert!(cache.is_installed("v0.6.0-beta.1"));
        assert!(release_notes::load_installed(&root, "../escape").is_err());
        let blocked = root.join("blocked");
        std::fs::write(&blocked, "file")?;
        assert!(cache.save_before_install(&blocked).is_err());
        assert_eq!(
            release_notes::load_installed(&root, &cache.version)?,
            Some(cache)
        );
        Ok(())
    })();
    std::fs::remove_dir_all(root)?;
    result
}

#[test]
fn update_ui_reuses_checker_defers_input_and_caches_before_install() {
    let ui = include_str!("../src/gui/release_updates.rs");
    let gui = include_str!("../src/gui.rs");
    let worker = include_str!("../src/app_core/worker.rs").replace("\r\n", "\n");
    assert!(ui
        .contains("self.update_modal_deferred && (self.ime_active || ctx.egui_wants_keyboard_input())"));
    assert!(ui.contains("release.is_installed(version)"));
    assert!(ui.contains("viewed_release_versions"));
    assert!(gui.contains("self.update_notices.announce("));
    let download = worker
        .split("WorkerCmd::DownloadAndApplyUpdate {\n")
        .nth(1)
        .unwrap_or_default();
    assert!(download
        .find("save_before_install")
        .zip(download.find("match apply_github_release_update"))
        .is_some_and(|(cache, apply)| cache < apply));
    assert!(!ui.contains("Instant::"));
    assert!(ui.contains("self.settings.save_global()"));
    assert!(!ui.contains("self.settings.save()"));
    let global_save = include_str!("../src/app_core/settings.rs")
        .split("fn save_global(&self)")
        .nth(1)
        .unwrap_or_default()
        .split("/// Apply an account preference")
        .next()
        .unwrap_or_default();
    assert!(!global_save.contains("active_uin()"));
    assert!(!global_save.contains("save_account_preferences"));
}

#[test]
fn release_cache_and_seen_versions_are_app_wide_across_account_switches() -> Result<()> {
    let settings = serde_json::json!({
        "pinned_threads_by_uin": {"1001":["2001"],"1002":["2002"]},
        "thread_labels_by_uin": {"1001":{"a":"A"},"1002":{"b":"B"}},
        "release_notes_cache": [{"version":"0.6.0","body":"Task","url":"https://example.invalid/release"}],
        "viewed_release_versions": ["0.5.0"], "skipped_update_version":"0.6.0"
    });
    let switched =
        zalo_rust::app_core::settings::switch_account_settings_json(&settings.to_string(), None, "1002", 100)?;
    let switched: serde_json::Value = serde_json::from_str(&switched)?;
    assert_eq!(
        switched["release_notes_cache"],
        settings["release_notes_cache"]
    );
    assert_eq!(
        switched["viewed_release_versions"],
        settings["viewed_release_versions"]
    );
    assert_eq!(
        switched["skipped_update_version"],
        settings["skipped_update_version"]
    );
    assert_eq!(
        switched["thread_labels_by_uin"],
        settings["thread_labels_by_uin"]
    );
    assert_eq!(switched["pinned_threads"], serde_json::json!(["2002"]));
    Ok(())
}
