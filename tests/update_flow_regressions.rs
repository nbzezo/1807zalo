//! Background update: when it downloads, asks or stays quiet, and the kept package. No network.

use sha2::{Digest, Sha256};
use zalo_rust::update_flow::{
    card_text, clear_packages, keep_package, percent, read_staged, staged_path, CheckFacts, CheckPlan, Stage,
    StagedUpdate, UpdateFlow, INSTALL_LABEL, MAX_DOWNLOAD_FAILURES,
};
use zalo_rust::updater::{can_replace_portable, is_portable_asset};

fn facts(version: &str) -> CheckFacts<'_> {
    CheckFacts { version, has_update: true, downloadable: true, silent: true, auto: true, skipped: "" }
}

fn staged(version: &str, relaunches: bool) -> StagedUpdate {
    StagedUpdate {
        version: version.into(),
        asset_name: "app-portable.exe".into(),
        path: "x".into(),
        expected_sha256: String::new(),
        relaunches,
    }
}

fn ready(version: &str) -> UpdateFlow {
    let mut flow = UpdateFlow::default();
    assert_eq!(flow.on_check(&facts(version)), CheckPlan::Download);
    assert!(flow.on_staged(version, Ok(staged(version, true))));
    flow
}

#[test]
fn silent_check_downloads_once_and_only_shows_the_pill() {
    let mut flow = UpdateFlow::default();
    assert_eq!(flow.pill_text(), None);
    assert_eq!(flow.on_check(&facts("2.0.0")), CheckPlan::Download);
    assert_eq!(flow.pill_text().as_deref(), Some("Đang tải bản mới…"));
    flow.on_progress("2.0.0", 62, 100);
    flow.on_progress("1.9.0", 99, 100);
    assert_eq!(flow.pill_text().as_deref(), Some("Đang tải bản mới… 62%"));
    assert!(!flow.card_visible());
    assert_eq!(flow.on_check(&facts("2.0.0")), CheckPlan::Quiet);
}

#[test]
fn ready_package_shows_the_card_and_is_not_downloaded_again() {
    let mut flow = ready("2.0.0");
    assert!(flow.card_visible());
    flow.close_card();
    assert!(!flow.card_visible());
    assert_eq!(flow.pill_text().as_deref(), Some("Bản mới đã sẵn sàng"));
    assert_eq!(flow.on_check(&facts("2.0.0")), CheckPlan::Quiet);
    assert!(!flow.card_visible(), "a timer check must not undo Để sau");
    let manual = CheckFacts { silent: false, ..facts("2.0.0") };
    assert_eq!(flow.on_check(&manual), CheckPlan::ShowCard);
    assert!(flow.card_visible());
    // A newer version replaces it; a withdrawn one is dropped.
    assert_eq!(flow.on_check(&facts("2.1.0")), CheckPlan::Download);
    let mut flow = ready("2.0.0");
    assert_eq!(flow.on_check(&CheckFacts { has_update: false, ..facts("1.0.0") }), CheckPlan::Quiet);
    assert_eq!(flow.stage(), &Stage::Idle);
}

#[test]
fn manual_behaviour_is_kept_where_the_background_update_does_not_apply() {
    for facts in [
        CheckFacts { auto: false, ..facts("2.0.0") },
        CheckFacts { downloadable: false, ..facts("2.0.0") },
        CheckFacts { silent: false, ..facts("2.0.0") },
        CheckFacts { silent: false, skipped: "2.0.0", ..facts("2.0.0") },
    ] {
        let mut flow = UpdateFlow::default();
        assert_eq!(flow.on_check(&facts), CheckPlan::Announce, "{facts:?}");
        assert_eq!(flow.stage(), &Stage::Idle);
    }
    let skipped = CheckFacts { skipped: "2.0.0", ..facts("2.0.0") };
    assert_eq!(UpdateFlow::default().on_check(&skipped), CheckPlan::Quiet);
}

#[test]
fn failed_downloads_retry_quietly_then_fall_back_to_asking() {
    let mut flow = UpdateFlow::default();
    for _ in 0..MAX_DOWNLOAD_FAILURES {
        assert_eq!(flow.on_check(&facts("2.0.0")), CheckPlan::Download);
        assert!(flow.on_staged("2.0.0", Err("mất mạng".into())));
        assert_eq!(flow.pill_text(), None);
    }
    assert_eq!(flow.on_check(&facts("2.0.0")), CheckPlan::Announce);
    assert_eq!(flow.on_check(&facts("2.1.0")), CheckPlan::Download);
}

#[test]
fn a_result_nobody_waits_for_is_ignored() {
    let mut flow = UpdateFlow::default();
    flow.on_check(&facts("2.0.0"));
    flow.cancel();
    assert!(!flow.on_staged("2.0.0", Ok(staged("2.0.0", true))));
    assert_eq!(flow.stage(), &Stage::Idle);
}

#[test]
fn install_starts_only_from_a_click_and_a_failure_returns_to_the_card() {
    let mut flow = UpdateFlow::default();
    assert_eq!(flow.begin_install(), None);
    let mut flow2 = ready("2.0.0");
    assert!(matches!(flow2.stage(), Stage::Ready(_)));
    assert!(flow2.begin_install().is_some());
    assert_eq!(flow2.begin_install(), None, "one click installs once");
    assert!(flow2.is_busy() && flow2.card_visible());
    flow2.cancel();
    assert!(matches!(flow2.stage(), Stage::Installing(_)));
    flow2.on_install_ended(Err("đĩa đầy".into()));
    assert!(flow2.card_visible());
    assert_eq!(flow2.error(), "đĩa đầy");
    assert!(flow2.begin_install().is_some());
    assert_eq!(flow2.error(), "");
    flow2.on_installed("2.0.0");
    assert!(!flow2.card_visible());
    assert_eq!(flow2.on_check(&facts("2.0.0")), CheckPlan::Quiet);
    flow.on_install_ended(Ok(()));
    assert_eq!(flow.stage(), &Stage::Idle);
}

#[test]
fn card_promises_a_relaunch_only_when_the_app_can_replace_itself() {
    let (title, body, button) = card_text(&staged("2.0.0", true), false);
    assert_eq!(title, "Bản cập nhật v2.0.0 đã sẵn sàng");
    assert!(body.contains("tự mở lại"));
    assert_eq!(button, INSTALL_LABEL);
    let (_, body, button) = card_text(&staged("2.0.0", false), false);
    assert!(body.contains("tự mở lại ứng dụng") && !body.contains("sẽ tự mở lại"));
    assert_eq!(button, "Mở bộ cài");
    assert_eq!(card_text(&staged("2.0.0", true), true).0, "Đang cài v2.0.0…");
}

#[test]
fn portable_assets_per_platform() {
    assert!(is_portable_asset("1807zalo-2.0.0-portable-windows-x86_64.EXE", "windows"));
    assert!(!is_portable_asset("1807zalo-2.0.0-setup-windows-x86_64.exe", "windows"));
    assert!(is_portable_asset("1807zalo-x86_64.AppImage", "linux"));
    assert!(!is_portable_asset("1807zalo_amd64.deb", "linux"));
    assert!(!is_portable_asset("1807zalo.dmg", "macos"));
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("app");
    assert!(!can_replace_portable(&exe));
    std::fs::write(&exe, b"old").unwrap();
    assert!(can_replace_portable(&exe));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "the probe leaves nothing behind");
}

#[test]
fn kept_package_is_checked_again_and_replaces_older_ones() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"MZ package";
    let digest = format!("{:x}", Sha256::digest(bytes));
    let old = staged_path(dir.path(), "1.9.0", "app-portable.exe").unwrap();
    keep_package(&old, b"MZ old").unwrap();
    let path = staged_path(dir.path(), "2.0.0", "app-portable.exe").unwrap();
    keep_package(&path, bytes).unwrap();
    assert!(!old.exists());
    assert_eq!(read_staged(&path, "app-portable.exe", &digest).unwrap(), bytes);
    std::fs::write(&path, b"MZ tampered").unwrap();
    assert!(read_staged(&path, "app-portable.exe", &digest).is_err());
    clear_packages(path.parent().unwrap(), None);
    assert!(!path.exists());
    assert!(staged_path(dir.path(), "../x", "app.exe").is_err());
    assert!(staged_path(dir.path(), "2.0.0", "../app.exe").is_err());
}

#[test]
fn percent_handles_unknown_and_excess_sizes() {
    assert_eq!(percent(5, 0), None);
    assert_eq!(percent(62, 100), Some(62));
    assert_eq!(percent(200, 100), Some(100));
}
