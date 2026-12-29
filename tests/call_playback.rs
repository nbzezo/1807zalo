//! Playing a recording: the sound that comes out at every speed and after a jump, and a player that
//! starts, jumps, ends and fails. No sound device is opened.
use std::any::Any;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use zalo_rust::call_playback::{Feed, Playback, Progress, Track};
use zalo_rust::call_recording::CallRecorder;
use zalo_rust::media::{FRAME_SAMPLES, SAMPLE_RATE};

/// A recording whose pitch is 300 Hz in the first half and 900 Hz in the second.
fn recording(dir: &tempfile::TempDir, frames: usize) -> PathBuf {
    let recorder = CallRecorder::start(dir.path(), "call.mp3").unwrap();
    let tap = recorder.tap();
    for frame in 0..frames {
        let pitch = if frame * 2 < frames { 300.0 } else { 900.0 };
        let sample = |at: usize| {
            let time = (frame * FRAME_SAMPLES + at) as f32 / SAMPLE_RATE as f32;
            (std::f32::consts::TAU * pitch * time).sin() * 0.4
        };
        let sound: Vec<f32> = (0..FRAME_SAMPLES).map(sample).collect();
        tap.peer(0, &sound);
        tap.mic(0, &[0.0; FRAME_SAMPLES]);
        if frame % 100 == 99 {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    drop(tap);
    recorder.finish().path.unwrap()
}

fn all_of(track: &mut Track, speed: f32) -> Vec<f32> {
    let mut sound = Vec::new();
    while let Some(piece) = track.next(speed).unwrap() {
        sound.extend(piece);
    }
    sound
}

/// The pitch of `sound`, from how often it crosses zero upwards.
fn pitch(sound: &[f32]) -> f32 {
    let ups = sound.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
    ups as f32 * SAMPLE_RATE as f32 / sound.len() as f32
}

fn near(found: f32, wanted: f32, off: f32) -> bool {
    (found - wanted).abs() <= off
}

#[test]
fn faster_is_shorter_and_not_higher() {
    let dir = tempfile::tempdir().unwrap();
    let path = recording(&dir, 200);
    for speed in [1.0, 1.5, 2.0] {
        let sound = all_of(&mut Track::open(&path).unwrap(), speed);
        let secs = sound.len() as f32 / SAMPLE_RATE as f32;
        assert!(near(secs, 4.0 / speed, 0.15), "{secs}s at {speed}");
        let quarter = sound.len() / 4;
        let (first, last) =
            (pitch(&sound[quarter / 2..quarter * 3 / 2]), pitch(&sound[quarter * 5 / 2..quarter * 7 / 2]));
        assert!(near(first, 300.0, 20.0) && near(last, 900.0, 45.0), "{first} and {last} Hz at {speed}");
    }
}

#[test]
fn a_jump_lands_where_it_should() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = Track::open(&recording(&dir, 200)).unwrap();
    track.seek(3000).unwrap();
    assert_eq!(track.at_ms(), 3000);
    let sound = all_of(&mut track, 1.0);
    let secs = sound.len() as f32 / SAMPLE_RATE as f32;
    // The encoder adds a little silence.
    assert!(near(secs, 1.0, 0.15), "{secs}s are left");
    assert!(near(pitch(&sound[1600..12_800]), 900.0, 20.0));
    track.seek(500).unwrap();
    let piece = (0..20).flat_map(|_| track.next(1.0).unwrap().unwrap()).collect::<Vec<_>>();
    assert!(near(pitch(&piece[1600..]), 300.0, 20.0));
    assert_eq!(track.at_ms(), 900);
    track.seek(60_000).unwrap();
    assert!(track.next(1.0).unwrap().is_none(), "after the end is silence");
}

/// Listens faster than a loudspeaker.
fn quick_output(mut feed: Feed) -> anyhow::Result<Box<dyn Any>> {
    let (alive, over) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut out = [0.0; 960];
        while over.recv_timeout(Duration::from_millis(2)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            feed.fill(&mut out, 2, 48_000);
        }
    });
    Ok(Box::new(alive))
}

fn no_output(_: Feed) -> anyhow::Result<Box<dyn Any>> {
    anyhow::bail!("Không mở được loa của máy")
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(20), "never {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_player_moves_on_jumps_and_ends() {
    let dir = tempfile::tempdir().unwrap();
    let path = recording(&dir, 1000);
    let player = Playback::start(path, 5000, 1.0, quick_output);
    assert!(player.at_ms() >= 5000);
    wait("moves on", || player.at_ms() > 5500);
    player.jump(2000);
    assert!(player.at_ms() < 5000, "the jump shows at once");
    wait("plays from there", || (2200..5000).contains(&player.at_ms()));
    assert_eq!(player.progress(), Progress::Playing);
    player.jump(19_000);
    player.set_speed(2.0);
    wait("ends", || player.progress() == Progress::Ended);
}

#[test]
fn a_player_tells_why_it_is_silent() {
    let dir = tempfile::tempdir().unwrap();
    let path = recording(&dir, 60);
    let failed = |player: &Playback| match player.progress() {
        Progress::Failed(why) => Some(why),
        _ => None,
    };
    let player = Playback::start(path, 0, 1.0, no_output);
    wait("fails", || failed(&player).is_some());
    assert_eq!(failed(&player).unwrap(), "Không mở được loa của máy");
    let player = Playback::start(dir.path().join("gone.mp3"), 0, 1.0, quick_output);
    wait("fails", || failed(&player).is_some());
    assert!(failed(&player).unwrap().starts_with("Không mở được file ghi âm"));
    std::fs::write(dir.path().join("text.mp3"), "not sound").unwrap();
    assert!(Track::open(&dir.path().join("text.mp3")).is_err());
}
