use std::time::{Duration, Instant};

use zalo_rust::ui_perf::{
    mark_event_sent, parent_stage, percentile, startup_line, take_oldest_event_age, FrameInput,
    FrameLog, StartupInfo, COUNTERS, SUB_STAGES, SUMMARY_INTERVAL,
};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn input(cpu_ms: Option<f32>, dt_ms: f32, active: bool) -> FrameInput {
    FrameInput {
        cpu_usage: cpu_ms.map(|v| v / 1000.0),
        unstable_dt: dt_ms / 1000.0,
        active,
    }
}

#[test]
fn percentile_uses_nearest_rank() {
    assert_eq!(percentile(&[], 95.0), 0.0);
    assert_eq!(percentile(&[3.0], 95.0), 3.0);
    let values: Vec<f32> = (1..=100).map(|v| v as f32).collect();
    assert_eq!(percentile(&values, 95.0), 95.0);
    assert_eq!(percentile(&values, 100.0), 100.0);
    assert_eq!(percentile(&[5.0, 1.0], 95.0), 5.0);
}

#[test]
fn summary_is_written_only_when_a_frame_missed_60_hz() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    for i in 0..=10 {
        let lines = log.end_pass(
            start + Duration::from_secs(i),
            ms(5),
            false,
            input(Some(10.0), 16.0, true),
        );
        assert!(lines.is_empty(), "{lines:?}");
    }
    let mut log = FrameLog::default();
    assert!(log
        .end_pass(start, ms(5), false, input(None, 16.0, false))
        .is_empty());
    assert!(log
        .end_pass(start + ms(5000), ms(5), false, input(Some(20.0), 16.0, false))
        .is_empty());
    let lines = log.end_pass(
        start + SUMMARY_INTERVAL,
        ms(5),
        false,
        input(Some(6.0), 16.0, false),
    );
    assert_eq!(
        lines,
        vec![
            "frame summary 10 s: 3 frames, 1 over 16.7 ms, cpu p95 20.0 max 20.0 ms, \
             update p95 5.0 max 5.0 ms, after_update p95 15.0 max 15.0 ms; max passes 1"
                .to_string()
        ]
    );
    assert!(log
        .end_pass(start + SUMMARY_INTERVAL * 2, ms(5), false, input(Some(6.0), 16.0, false))
        .is_empty());
}

#[test]
fn sub_stages_are_named_under_their_parent_and_never_summed() {
    assert_eq!(parent_stage("merge"), Some("events"));
    assert_eq!(parent_stage("chat_list"), Some("workspace"));
    assert_eq!(parent_stage("events"), None);
    assert!(SUB_STAGES.iter().all(|(child, parent)| child != parent));

    let mut log = FrameLog::default();
    let start = Instant::now();
    log.stage("workspace", ms(40));
    log.stage("chat_list", ms(30));
    log.stage("events", ms(20));
    log.stage("merge", ms(15));
    log.counter("rows", 150);
    let lines = log.end_pass(start, ms(60), false, input(Some(70.0), 16.0, false));
    assert_eq!(
        lines[0],
        "slow frame: 60 ms, events 20 ms, events/merge 15 ms, workspace 40 ms, \
         workspace/chat_list 30 ms; rows 150, passes 1"
    );
    let lines = log.end_pass(start + SUMMARY_INTERVAL, ms(1), false, input(Some(2.0), 16.0, false));
    let summary = &lines[0];
    assert!(summary.contains(", events p95 20.0 max 20.0 ms, events/merge p95 15.0 max 15.0 ms"));
    assert!(summary.contains(", workspace p95 40.0 max 40.0 ms, workspace/chat_list p95 30.0"));
    assert!(summary.ends_with("; max rows 150, passes 1"), "{summary}");
}

#[test]
fn repeated_stages_add_up_and_counters_keep_the_largest() {
    let mut log = FrameLog::default();
    log.stage("merge", ms(20));
    log.stage("merge", ms(35));
    log.counter("events", 3);
    log.counter("events", 1);
    assert_eq!(
        log.finish(Instant::now(), ms(60)).as_deref(),
        Some("slow frame: 60 ms, events/merge 55 ms; events 3")
    );
}

#[test]
fn discarded_passes_add_to_one_frame() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    log.stage("workspace", ms(30));
    assert!(log
        .end_pass(start, ms(30), true, input(None, 16.0, false))
        .is_empty());
    log.stage("workspace", ms(25));
    let lines = log.end_pass(start, ms(25), false, input(None, 16.0, false));
    assert_eq!(lines, vec!["slow frame: 55 ms, workspace 55 ms; passes 2".to_string()]);
}

#[test]
fn negative_differences_are_clamped_to_zero() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    log.end_pass(start, ms(30), false, input(None, 16.0, true));
    let lines = log.end_pass(
        start + SUMMARY_INTERVAL,
        ms(1),
        false,
        input(Some(20.0), 10.0, true),
    );
    let summary = &lines[0];
    assert!(summary.contains("after_update p95 0.0 max 0.0 ms"), "{summary}");
    assert!(summary.contains("wait p95 0.0 max 0.0 ms"), "{summary}");
}

#[test]
fn bad_or_idle_timings_are_not_sampled() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    log.end_pass(start, ms(20), false, input(Some(-1.0), f32::NAN, true));
    log.end_pass(start + ms(10), ms(2), false, input(Some(18.0), 2000.0, true));
    log.end_pass(start + ms(20), ms(2), false, input(Some(17.0), 30.0, false));
    let lines = log.end_pass(
        start + SUMMARY_INTERVAL,
        ms(2),
        false,
        input(Some(3.0), 40.0, true),
    );
    let summary = &lines[0];
    assert!(summary.starts_with("frame summary 10 s: 4 frames, 3 over 16.7 ms"), "{summary}");
    assert!(summary.contains("wait p95 37.0 max 37.0 ms"), "{summary}");
}

#[test]
fn log_lines_hold_only_known_words_and_numbers() {
    let mut allowed: Vec<&str> = vec![
        "slow", "frame", "ms", "summary", "s", "frames", "over", "p", "max", "more",
        "startup", "renderer", "gl", "vsync", "pixels_per_point", "window", "points", "commit",
        "cpu", "update", "after_update", "wait", "x",
    ];
    allowed.extend(COUNTERS);
    for (child, parent) in SUB_STAGES {
        allowed.push(child);
        allowed.push(parent);
    }
    let check = |line: &str| {
        for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let letters: String = word.chars().filter(|c| !c.is_ascii_digit()).collect();
            assert!(
                letters.is_empty() || allowed.contains(&letters.as_str()),
                "unexpected word {word:?} in {line:?}"
            );
        }
    };
    let mut log = FrameLog::default();
    let start = Instant::now();
    for (child, parent) in SUB_STAGES {
        log.stage(parent, ms(30));
        log.stage(child, ms(10));
    }
    for name in COUNTERS {
        log.counter(name, 7);
    }
    let mut lines = log.end_pass(start, ms(80), false, input(Some(90.0), 100.0, true));
    lines.extend(log.end_pass(start + SUMMARY_INTERVAL, ms(80), false, input(Some(90.0), 100.0, true)));
    assert_eq!(lines.len(), 3);
    for line in &lines {
        check(line);
    }
    let startup = startup_line(&StartupInfo {
        renderer: "",
        gl_version: "",
        vsync: true,
        pixels_per_point: 1.25,
        window: [1020.0, 700.0],
        commit: "",
    });
    assert_eq!(
        startup,
        "startup: renderer \"\", gl \"\", vsync 1, pixels_per_point 1.25, window 1020x700 points, commit "
    );
    check(&startup);
}

#[test]
fn startup_line_strips_quotes_and_control_characters() {
    let line = startup_line(&StartupInfo {
        renderer: "Intel(R) \"UHD\"\nGraphics",
        gl_version: "4.6.0 - Build 31.0",
        vsync: false,
        pixels_per_point: 1.0,
        window: [800.4, 600.6],
        commit: "abc1234",
    });
    assert_eq!(
        line,
        "startup: renderer \"Intel(R) UHDGraphics\", gl \"4.6.0 - Build 31.0\", vsync 0, \
         pixels_per_point 1.00, window 800x601 points, commit abc1234"
    );
}

#[test]
fn draw_latency_runs_from_first_receive_to_next_draw() {
    let mut log = FrameLog::default();
    let start = Instant::now();
    log.mark_received(start);
    log.mark_received(start + ms(5));
    log.mark_drawn(start + ms(12));
    log.mark_drawn(start + ms(40));
    assert_eq!(
        log.finish(start, ms(60)).as_deref(),
        Some("slow frame: 60 ms; draw_latency_us 12000")
    );
}

#[test]
fn oldest_event_age_is_taken_once() {
    let _ = take_oldest_event_age(Instant::now());
    mark_event_sent();
    mark_event_sent();
    let later = Instant::now() + ms(30);
    let age = take_oldest_event_age(later);
    assert!(age.is_some_and(|age| age >= ms(30)), "{age:?}");
    assert_eq!(take_oldest_event_age(later), None);
}
