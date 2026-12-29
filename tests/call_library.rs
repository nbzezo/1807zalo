//! Which recording belongs to which line about a call: the index the recorder writes, files from
//! before that index, and lines that must stay without a player.
use std::path::Path;

use chrono::TimeZone;
use zalo_rust::call_card::{parse_call_log, CallCardView, CallLogSource};
use zalo_rust::call_library::{clock, find, note, read, CallLine, IndexLine, Recording, INDEX_FILE};
use zalo_rust::call_recording::{recording_file_name, unfinished_in, ActiveCallRecording};
use zalo_rust::media::FRAME_SAMPLES;

const START: i64 = 1_790_000_000_000;

fn card(text: &str) -> CallCardView {
    parse_call_log(&CallLogSource { id: "call_1", text, is_outgoing: true, ..Default::default() }).unwrap()
}

/// File name of the recording found for a line of An (conversation 101).
fn found(all: &[Recording], text: &str, ts_ms: i64) -> Option<String> {
    found_in(all, "101", "An Nguyễn", text, ts_ms)
}

fn found_in(all: &[Recording], thread_id: &str, thread_name: &str, text: &str, ts_ms: i64) -> Option<String> {
    let card = card(text);
    let line = CallLine { thread_id, thread_name, ts_ms, card: &card };
    find(all, &line).map(|one| one.path.file_name().unwrap().to_str().unwrap().to_owned())
}

fn noted(dir: &Path, file: &str, thread_id: &str, start_s: i64, secs: i64) {
    let line = IndexLine {
        file: file.into(),
        thread_id: thread_id.into(),
        started_ms: START + start_s * 1000,
        ended_ms: START + (start_s + secs) * 1000,
        duration_ms: secs as u64 * 1000,
    };
    note(dir, &line).unwrap();
    std::fs::write(dir.join(file), [0; 64]).unwrap();
}

#[test]
fn a_noted_recording_belongs_to_the_call_of_its_conversation() {
    let dir = tempfile::tempdir().unwrap();
    noted(dir.path(), "a.mp3", "101", 0, 60);
    noted(dir.path(), "b.mp3", "101", 65, 30);
    noted(dir.path(), "c.mp3", "g7", 200, 30);
    let all = read(dir.path(), &[]);
    assert_eq!(all.len(), 3);
    let at = |secs: i64| START + secs * 1000;
    assert_eq!(found(&all, "📞 Cuộc gọi đi (60s)", at(60)).as_deref(), Some("a.mp3"));
    assert_eq!(found(&all, "📹 Cuộc gọi video đến (30s)", at(95)).as_deref(), Some("b.mp3"));
    // The server writes the line later and without a length.
    assert_eq!(found(&all, "📞 Cuộc gọi thoại", at(105)).as_deref(), Some("b.mp3"));
    assert_eq!(found(&all, "📞 Cuộc gọi thoại", at(130)), None);
    assert_eq!(found_in(&all, "g7", "Nhóm", "📞 Cuộc gọi đi (30s)", at(230)).as_deref(), Some("c.mp3"));
    assert_eq!(found_in(&all, "102", "An Nguyễn", "📞 Cuộc gọi đi (60s)", at(60)), None, "another conversation");
    assert_eq!(found(&all, "📞 Cuộc gọi nhỡ", at(60)), None, "nobody talked");
    assert_eq!(found(&all, "📞 Cuộc gọi đi (60s)", at(-10)), None, "a call before the first recording");
    assert_eq!(found(&all, "📞 Cuộc gọi đi (10s)", at(120)), None, "a later call without one");
    assert_eq!(found(&all, "📞 Cuộc gọi đi (60s)", at(4000)), None);
}

#[test]
fn a_deleted_file_is_still_known_and_a_broken_index_line_hides_nothing() {
    let dir = tempfile::tempdir().unwrap();
    noted(dir.path(), "a.mp3", "101", 0, 60);
    let index = dir.path().join(INDEX_FILE);
    let mut text = std::fs::read(&index).unwrap();
    text.extend(b"{\"file\":\"cut o");
    std::fs::write(&index, text).unwrap();
    noted(dir.path(), "b.mp3", "101", 100, 60);
    noted(dir.path(), "x.mp3", "101", 300, 60);
    let outside = IndexLine {
        file: "../x.mp3".into(),
        thread_id: "101".into(),
        started_ms: START,
        ended_ms: START + 1000,
        duration_ms: 1000,
    };
    note(dir.path(), &outside).unwrap();
    std::fs::remove_file(dir.path().join("a.mp3")).unwrap();
    let all = read(dir.path(), &[]);
    let state: Vec<_> = all.iter().map(|one| (one.path.strip_prefix(dir.path()).unwrap(), one.exists)).collect();
    assert_eq!(state, [(Path::new("a.mp3"), false), (Path::new("b.mp3"), true), (Path::new("x.mp3"), true)]);
}

#[test]
fn an_older_file_is_found_only_when_it_surely_fits() {
    let dir = tempfile::tempdir().unwrap();
    let began = chrono::Local.with_ymd_and_hms(2026, 6, 1, 10, 0, 0).unwrap();
    let ms = began.timestamp_millis();
    let old = |at: chrono::DateTime<chrono::Local>, name: &str, secs: usize| {
        let file = recording_file_name(&at.format("%Y-%m-%d_%H-%M-%S").to_string(), name);
        std::fs::write(dir.path().join(&file), vec![0; secs * 8000]).unwrap();
        file
    };
    let file = old(began, "An Nguyễn", 60);
    std::fs::write(dir.path().join("ghi-chu.mp3"), [0; 64]).unwrap();
    std::fs::write(dir.path().join("đây không phải là một bản ghi.mp3"), [0; 64]).unwrap();
    let all = read(dir.path(), &[]);
    assert_eq!(all.len(), 1, "other files are nobody's recording");
    assert_eq!(all[0].duration_ms, 60_000);
    // It rang for 20 seconds first.
    assert_eq!(found(&all, "📞 Cuộc gọi đi (58s)", ms + 80_000), Some(file));
    assert_eq!(found_in(&all, "102", "Bình", "📞 Cuộc gọi đi (58s)", ms + 80_000), None, "another name");
    assert_eq!(found(&all, "📞 Cuộc gọi đi (20s)", ms + 80_000), None, "another length");
    assert_eq!(found(&all, "📞 Cuộc gọi thoại", ms + 80_000), None, "unknown length");
    assert_eq!(found(&all, "📞 Cuộc gọi đi (58s)", ms + 600_000), None, "another time");
    old(began + chrono::Duration::seconds(5), "An Nguyễn", 57);
    let all = read(dir.path(), &[]);
    assert_eq!(found(&all, "📞 Cuộc gọi đi (58s)", ms + 80_000), None, "two that fit are none");
}

#[test]
fn the_recorder_notes_what_it_keeps_and_nothing_else() {
    use zalo_rust::call_recording::{set_auto_record, tap_mic, tap_peer};
    set_auto_record(true);
    let dir = tempfile::tempdir().unwrap();
    let wait = || {
        for _ in 0..500 {
            if unfinished_in(dir.path()).is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the recording is never finished");
    };
    let call = ActiveCallRecording::begin_call_in(dir.path(), "kept.mp3", "g101").unwrap();
    let writing = unfinished_in(dir.path());
    assert_eq!((writing.len(), writing[0].thread_id.as_str()), (1, "101"));
    assert!(read(dir.path(), &[writing[0].path.clone()]).is_empty());
    for _ in 0..100 {
        tap_peer(0, &[0.2; FRAME_SAMPLES]);
        tap_mic(0, &[0.1; FRAME_SAMPLES]);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    drop(call);
    wait();
    let all = read(dir.path(), &[]);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].duration_ms, 2000);
    let now = chrono::Utc::now().timestamp_millis();
    assert_eq!(found(&all, "📞 Cuộc gọi đi (2s)", now).as_deref(), Some("kept.mp3"));
    // Nobody answered.
    drop(ActiveCallRecording::begin_call_in(dir.path(), "empty.mp3", "101").unwrap());
    wait();
    assert_eq!(read(dir.path(), &[]).len(), 1);
    set_auto_record(false);
}

#[test]
fn times_read_like_a_clock() {
    assert_eq!([0, 9_999, 125_000, 3_725_000].map(clock), ["0:00", "0:09", "2:05", "1:02:05"]);
}
