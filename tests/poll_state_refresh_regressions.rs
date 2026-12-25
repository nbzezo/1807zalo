//! F-T7-1: a refresh installs its fresh poll cursor only when the live cursor is still the one the
//! refresh started from. A parallel poll that advanced or reset the cursor during the refresh wins,
//! and a refresh that started while a long poll held the cursor never replaces it.
//! Pure cursor logic plus a source scan of the refresh path; no network.

use serde_json::json;
use zalo_rust::chat::PollState;

fn advanced(action_id: &str) -> PollState {
    let mut ps = PollState::default();
    ps.update_from_response(&json!({ "data": { "lastActionId": action_id } }));
    ps
}

#[test]
fn unchanged_cursor_takes_the_refreshed_one() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    let fresh = advanced("500");
    assert!(live.install_refreshed(Some(&snapshot), fresh.clone()));
    assert_eq!(live, fresh);
}

#[test]
fn parallel_advance_during_refresh_is_kept() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    live.update_from_response(&json!({ "data": { "lastActionId": "900" } }));
    let progressed = live.clone();
    assert!(!live.install_refreshed(Some(&snapshot), advanced("500")));
    assert_eq!(live, progressed);
    assert_eq!(live.last_action_id, "900");
}

#[test]
fn parallel_reset_during_refresh_is_kept() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    live.update_from_response(&json!({ "data": { "resetLastActionId": "42" } }));
    let reset = live.clone();
    assert!(!live.install_refreshed(Some(&snapshot), advanced("500")));
    assert_eq!(live, reset);
    assert_eq!(live.last_action_id, "42");
}

#[test]
fn queue_only_change_during_refresh_is_kept() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    live.update_from_response(&json!({ "data": { "queueStatus": { "2": { "lastId": "777", "ids": [] } } } }));
    assert_ne!(live, snapshot, "the probe must change only the queue cursor");
    let progressed = live.clone();
    assert!(!live.install_refreshed(Some(&snapshot), advanced("500")));
    assert_eq!(live, progressed);
}

#[test]
fn other_action_id_change_during_refresh_is_kept() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    live.update_from_response(&json!({ "data": { "lastActionIdOther": "333" } }));
    assert_eq!(live.last_action_id_other, "333");
    let progressed = live.clone();
    assert!(!live.install_refreshed(Some(&snapshot), advanced("500")));
    assert_eq!(live, progressed);
}

#[test]
fn change_back_to_the_snapshot_installs() {
    let mut live = advanced("100");
    let snapshot = live.clone();
    live.update_from_response(&json!({ "data": { "lastActionId": "900" } }));
    live = snapshot.clone();
    let fresh = advanced("500");
    assert!(live.install_refreshed(Some(&snapshot), fresh.clone()));
    assert_eq!(live, fresh);
}

#[test]
fn refresh_started_under_a_running_long_poll_never_installs() {
    let mut live = advanced("100");
    let before = live.clone();
    assert!(!live.install_refreshed(None, advanced("500")));
    assert_eq!(live, before);
}

#[tokio::test]
async fn snapshot_is_none_while_a_long_poll_holds_the_cursor() {
    let live = tokio::sync::Mutex::new(advanced("100"));
    assert_eq!(PollState::snapshot_if_idle(&live), Some(advanced("100")));
    let held = live.lock().await;
    assert_eq!(PollState::snapshot_if_idle(&live), None);
    drop(held);
}

fn src(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_default()
}

#[test]
fn refresh_path_snapshots_before_polling_and_installs_conditionally() {
    let worker = src("src/app_core/worker.rs");
    assert!(!worker.is_empty());
    assert!(!worker.contains("*ps = fresh_ps;"), "refresh must not overwrite the live cursor unconditionally");
    let snap = worker
        .find("let poll_snapshot = crate::chat::PollState::snapshot_if_idle(&gen);")
        .unwrap_or(usize::MAX);
    let poll = worker
        .find("crate::chat::poll_gui_messages_without_saving(&s, &mut fresh_ps, &mut list)")
        .unwrap_or(0);
    let install = worker
        .find("ps.install_refreshed(poll_snapshot.as_ref(), fresh_ps)")
        .unwrap_or(0);
    assert!(snap < poll, "snapshot must be taken before the refresh poll");
    assert!(poll < install, "install must follow the refresh poll");
}
