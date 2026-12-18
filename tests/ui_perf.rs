use std::time::{Duration, Instant};

use zalo_rust::ui_perf::{FrameLog, REPORT_INTERVAL, SLOW_FRAME};

#[test]
fn fast_frames_are_silent_and_leave_no_stages_behind() {
    let mut log = FrameLog::default();
    let now = Instant::now();
    log.stage("events", Duration::from_millis(3));
    assert_eq!(log.finish(now, Duration::from_millis(4)), None);
    let line = log.finish(now, SLOW_FRAME).expect("slow frame");
    assert_eq!(line, "slow frame: 50 ms");
}

#[test]
fn a_slow_frame_names_its_stages() {
    let mut log = FrameLog::default();
    log.stage("events", Duration::from_millis(70));
    log.stage("workspace", Duration::from_millis(9));
    let line = log.finish(Instant::now(), Duration::from_millis(81));
    assert_eq!(
        line.as_deref(),
        Some("slow frame: 81 ms, events 70 ms, workspace 9 ms")
    );
}

#[test]
fn reports_are_limited_and_count_what_they_skipped() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    let slow = Duration::from_millis(60);
    assert!(log.finish(start, slow).is_some());
    assert_eq!(log.finish(start + REPORT_INTERVAL / 2, slow), None);
    assert_eq!(log.finish(start + REPORT_INTERVAL / 2, slow), None);
    assert_eq!(
        log.finish(start + REPORT_INTERVAL, slow).as_deref(),
        Some("slow frame: 60 ms (+2 more slow frames)")
    );
}
