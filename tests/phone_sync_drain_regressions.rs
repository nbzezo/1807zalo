//! A2 / F-T7-6: a phone sync cancelled by an account switch must return before a new run
//! clears the global cancel flag; a run that never returns stops blocking after a limit.

use zalo_rust::history_sync::{drain_blocks, PHONE_SYNC_DRAIN_LIMIT};

#[test]
fn a_cancelled_run_blocks_only_until_the_limit() {
    let since = std::time::Instant::now();
    assert!(drain_blocks(since, since));
    assert!(drain_blocks(since, since + PHONE_SYNC_DRAIN_LIMIT - std::time::Duration::from_secs(1)));
    assert!(!drain_blocks(since, since + PHONE_SYNC_DRAIN_LIMIT));
}

#[test]
fn reset_keeps_the_cancelled_run_as_draining_and_its_finish_releases_it() {
    let src = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/history_sync.rs"))
        .unwrap_or_default()
        .replace("\r\n", "\n");
    let reset = src.split("pub fn reset_for_account_switch() {").nth(1).expect("reset");
    assert!(reset[..600].contains("ctrl.draining = Some((run_id, std::time::Instant::now()));"));
    let finish = src.split("pub fn finish_phone_sync(token: PhoneSyncRunToken) {").nth(1).expect("finish");
    assert!(finish[..900].contains("ctrl.draining = None;"));
    let begin = src.split("pub fn try_begin_phone_sync(").nth(1).expect("begin");
    let drain_at = begin.find("return BeginPhoneSyncOutcome::Draining;").expect("draining refuses");
    let clear_at = begin.find("PHONE_SYNC_CANCEL.store(false").expect("cancel cleared on start");
    assert!(drain_at < clear_at, "the cancel flag is cleared only once nothing drains");
}
