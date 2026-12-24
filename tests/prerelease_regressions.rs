//! Beta channel opt-in for update checks.

use serde_json::json;
use zalo_rust::updater::{parse_github_release_value, select_best_github_release};

#[test]
fn prerelease_beta_respects_opt_in_channel() {
    let beta_rel = json!({
        "tag_name": "v0.1.7-beta",
        "prerelease": true,
        "name": "ctdozlite v0.1.7-beta",
        "body": "Beta notes",
        "assets": []
    });
    let meta = parse_github_release_value(&beta_rel, "0.1.6", "ctdoteam1110/ctdozlite", "windows", "x86_64", false);
    assert!(!meta.has_update, "0.1.6 stable users must not be prompted for 0.1.7-beta when beta is off");

    let meta_opt_in = parse_github_release_value(&beta_rel, "0.1.6", "ctdoteam1110/ctdozlite", "windows", "x86_64", true);
    assert!(meta_opt_in.has_update, "0.1.6 user opted into beta must see 0.1.7-beta");

    let beta_tag_only = json!({
        "tag_name": "v0.1.7-beta",
        "assets": []
    });
    let meta2 = parse_github_release_value(&beta_tag_only, "0.1.6", "ctdoteam1110/ctdozlite", "windows", "x86_64", false);
    assert!(!meta2.has_update, "hyphenated prerelease tag must not prompt update even without prerelease bool");

    let stable_017 = json!({
        "tag_name": "v0.1.7",
        "prerelease": false,
        "assets": []
    });
    let meta3 = parse_github_release_value(&stable_017, "0.1.7-beta", "ctdoteam1110/ctdozlite", "windows", "x86_64", false);
    assert!(meta3.has_update, "stable 0.1.7 must upgrade 0.1.7-beta testers");

    let beta_2 = json!({
        "tag_name": "v0.1.7-beta.2",
        "prerelease": true,
        "assets": []
    });
    let meta4 = parse_github_release_value(&beta_2, "0.1.7-beta", "ctdoteam1110/ctdozlite", "windows", "x86_64", true);
    assert!(meta4.has_update, "0.1.7-beta.2 must upgrade 0.1.7-beta when beta is enabled");

    let releases = vec![beta_2.clone(), stable_017.clone(), beta_rel.clone()];
    assert_eq!(
        select_best_github_release(&releases, false).and_then(|r| r.get("tag_name")).and_then(|v| v.as_str()),
        Some("v0.1.7")
    );
    let newer_beta = json!({"tag_name": "v0.1.8-beta", "prerelease": true});
    let releases_with_next_beta = vec![newer_beta, stable_017, beta_2];
    assert_eq!(
        select_best_github_release(&releases_with_next_beta, true).and_then(|r| r.get("tag_name")).and_then(|v| v.as_str()),
        Some("v0.1.8-beta")
    );
}
