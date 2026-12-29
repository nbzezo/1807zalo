//! Automatic call recording: the mixer keeps both sides on one timeline, the writer streams a
//! playable stereo MP3, and empty or unanswered calls leave no file behind.
use zalo_rust::call_recording::{
    recording_file_name, sanitize_label, ActiveCallRecording, CallMixer, CallRecorder,
    MIC_TAKEOVER_FRAMES, MIN_KEEP_FRAMES, PEER_MAX_SAMPLES, PEER_PRIME_SAMPLES,
};
use zalo_rust::media::{FRAME_SAMPLES, SAMPLE_RATE};

fn tone(freq: f32, frame_idx: usize, amp: f32) -> Vec<f32> {
    (0..FRAME_SAMPLES)
        .map(|i| {
            let n = (frame_idx * FRAME_SAMPLES + i) as f32;
            amp * (2.0 * std::f32::consts::PI * freq * n / SAMPLE_RATE as f32).sin()
        })
        .collect()
}

fn left(stereo: &[f32]) -> Vec<f32> {
    stereo.iter().step_by(2).copied().collect()
}

fn right(stereo: &[f32]) -> Vec<f32> {
    stereo.iter().skip(1).step_by(2).copied().collect()
}

fn energy(pcm: &[f32]) -> f32 {
    pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32
}

#[test]
fn labels_become_safe_file_names() {
    assert_eq!(sanitize_label("  Nguyễn Văn A  "), "Nguyễn_Văn_A");
    assert_eq!(sanitize_label("../../etc/passwd"), "etc_passwd");
    assert_eq!(sanitize_label("a/b\\c:d*e?"), "a_b_c_d_e");
    assert_eq!(sanitize_label("///"), "cuoc-goi");
    assert_eq!(sanitize_label(""), "cuoc-goi");
    assert_eq!(sanitize_label(&"x".repeat(200)).chars().count(), 40);
    let name = recording_file_name("2026-12-23_14-05-09", "Nhóm: Gia đình");
    assert_eq!(name, "2026-12-23_14-05-09_Nhóm_Gia_đình.mp3");
    assert!(!name.contains(['/', '\\', ':']));
}

#[test]
fn mixer_puts_mic_left_and_peer_right() {
    let mut mixer = CallMixer::new();
    for _ in 0..3 {
        mixer.push_peer(0, &vec![0.25; FRAME_SAMPLES]);
    }
    let out = mixer.mix_mic_frame(0, &vec![0.5; FRAME_SAMPLES]).expect("clock leg");
    assert_eq!(out.len(), FRAME_SAMPLES * 2);
    assert!(left(&out).iter().all(|s| (*s - 0.5).abs() < 1e-6));
    assert!(right(&out).iter().all(|s| (*s - 0.25).abs() < 1e-6));
}

#[test]
fn peer_audio_waits_for_the_jitter_buffer() {
    let mut mixer = CallMixer::new();
    mixer.push_peer(0, &vec![0.25; PEER_PRIME_SAMPLES - FRAME_SAMPLES]);
    let early = mixer.mix_mic_frame(0, &vec![0.0; FRAME_SAMPLES]).expect("frame");
    assert_eq!(energy(&right(&early)), 0.0, "not primed yet");
    mixer.push_peer(0, &vec![0.25; FRAME_SAMPLES]);
    let primed = mixer.mix_mic_frame(0, &vec![0.0; FRAME_SAMPLES]).expect("frame");
    assert!(energy(&right(&primed)) > 0.0);
}

#[test]
fn lost_peer_packets_become_silence_not_a_time_shift() {
    let mut mixer = CallMixer::new();
    mixer.push_peer(0, &vec![0.25; PEER_PRIME_SAMPLES]);
    let mut produced = 0usize;
    let mut silent_frames = 0usize;
    for _ in 0..10 {
        let out = mixer.mix_mic_frame(0, &vec![0.1; FRAME_SAMPLES]).expect("frame");
        produced += out.len() / 2;
        if energy(&right(&out)) == 0.0 {
            silent_frames += 1;
        }
    }
    assert_eq!(produced, FRAME_SAMPLES * 10, "the microphone clock never stalls");
    assert_eq!(silent_frames, 7);
    assert_eq!(mixer.peer_samples_mixed(), PEER_PRIME_SAMPLES as u64);
}

#[test]
fn peer_backlog_is_bounded() {
    let mut mixer = CallMixer::new();
    for _ in 0..200 {
        mixer.push_peer(0, &vec![0.25; FRAME_SAMPLES]);
    }
    let mut drained = 0usize;
    loop {
        let out = mixer.mix_mic_frame(0, &vec![0.0; FRAME_SAMPLES]).expect("frame");
        if energy(&right(&out)) == 0.0 {
            break;
        }
        drained += FRAME_SAMPLES;
        assert!(drained <= PEER_MAX_SAMPLES, "backlog never exceeds the cap");
    }
    assert!(drained > 0);
}

#[test]
fn group_call_uses_one_microphone_clock_and_mixes_all_peers() {
    let mut mixer = CallMixer::new();
    for slot in 0..2u16 {
        mixer.push_peer(slot, &vec![0.2; PEER_PRIME_SAMPLES]);
    }
    let first = mixer.mix_mic_frame(0, &vec![0.5; FRAME_SAMPLES]).expect("clock leg");
    assert!(right(&first).iter().all(|s| (*s - 0.4).abs() < 1e-6), "both peers summed");
    assert!(mixer.mix_mic_frame(1, &vec![0.5; FRAME_SAMPLES]).is_none(), "second leg ignored");

    for _ in 0..MIC_TAKEOVER_FRAMES - 1 {
        assert!(mixer.mix_mic_frame(1, &vec![0.5; FRAME_SAMPLES]).is_none());
    }
    assert!(
        mixer.mix_mic_frame(1, &vec![0.5; FRAME_SAMPLES]).is_some(),
        "another leg takes over once the clock leg has gone quiet"
    );
    assert!(mixer.mix_mic_frame(0, &vec![0.5; FRAME_SAMPLES]).is_none());
}

#[test]
fn recorder_writes_a_playable_stereo_mp3() {
    let dir = tempfile::tempdir().expect("tempdir");
    let rec_dir = dir.path().join("calls");
    let recorder = CallRecorder::start(&rec_dir, "call.mp3").expect("start");
    let tap = recorder.tap();
    let frames = 150usize;
    for i in 0..frames {
        tap.peer(0, &tone(880.0, i, 0.4));
        tap.mic(0, &tone(330.0, i, 0.4));
    }
    drop(tap);
    let summary = recorder.finish();
    let path = summary.path.expect("kept");
    assert_eq!(path, rec_dir.join("call.mp3"));
    assert_eq!(summary.duration_ms, frames as u64 * 20);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file_mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        let dir_mode = std::fs::metadata(&rec_dir).expect("meta").permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);
        assert_eq!(dir_mode, 0o700);
    }

    let bytes = std::fs::read(&path).expect("read");
    let decoded = rusty_mp3::decode_pipelined(&bytes);
    assert!(!decoded.is_empty());
    let mut pcm = Vec::new();
    for frame in &decoded {
        assert_eq!(frame.sample_rate, SAMPLE_RATE);
        assert_eq!(frame.channels, 2);
        pcm.extend_from_slice(&frame.samples);
    }
    let seconds = (pcm.len() / 2) as f32 / SAMPLE_RATE as f32;
    assert!((2.9..3.3).contains(&seconds), "decoded {seconds}s");
    assert!(energy(&left(&pcm)) > 0.01, "microphone on the left channel");
    assert!(energy(&right(&pcm)) > 0.01, "peer on the right channel");
}

#[test]
fn recorder_refuses_to_overwrite_an_existing_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("call.mp3"), b"keep").expect("seed");
    assert!(CallRecorder::start(dir.path(), "call.mp3").is_err());
    assert_eq!(std::fs::read(dir.path().join("call.mp3")).expect("read"), b"keep");
}

#[test]
fn unanswered_or_too_short_calls_leave_no_file() {
    let dir = tempfile::tempdir().expect("tempdir");

    let unanswered = CallRecorder::start(dir.path(), "unanswered.mp3").expect("start");
    let tap = unanswered.tap();
    for i in 0..200 {
        tap.mic(0, &tone(330.0, i, 0.4));
    }
    drop(tap);
    assert_eq!(unanswered.finish().path, None, "no peer audio ever arrived");

    let short = CallRecorder::start(dir.path(), "short.mp3").expect("start");
    let tap = short.tap();
    for i in 0..(MIN_KEEP_FRAMES as usize - 1) {
        tap.peer(0, &tone(880.0, i, 0.4));
        tap.mic(0, &tone(330.0, i, 0.4));
    }
    drop(tap);
    assert_eq!(short.finish().path, None);

    let empty = CallRecorder::start(dir.path(), "empty.mp3").expect("start");
    assert_eq!(empty.finish().path, None);

    assert_eq!(std::fs::read_dir(dir.path()).expect("list").count(), 0);
}

#[test]
fn microphone_audio_before_the_peer_answers_is_not_stored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let recorder = CallRecorder::start(dir.path(), "ringing.mp3").expect("start");
    let tap = recorder.tap();
    for i in 0..100 {
        tap.mic(0, &tone(330.0, i, 0.4));
    }
    for i in 100..160 {
        tap.peer(0, &tone(880.0, i, 0.4));
        tap.mic(0, &tone(330.0, i, 0.4));
    }
    drop(tap);
    let summary = recorder.finish();
    assert!(summary.path.is_some());
    assert_eq!(summary.duration_ms, 60 * 20, "only the answered part");
}

/// The only test that touches the process-wide tap, so it cannot race another one.
#[test]
fn media_taps_follow_the_setting_and_the_active_call() {
    use zalo_rust::call_recording::{
        auto_record_enabled, is_recording, set_auto_record, tap_mic, tap_peer,
    };
    let dir = tempfile::tempdir().expect("tempdir");

    set_auto_record(false);
    assert!(ActiveCallRecording::begin_for_account("123456789", "A", "1").is_none());
    assert!(!is_recording());

    set_auto_record(true);
    assert!(auto_record_enabled());
    assert!(ActiveCallRecording::begin_for_account("../evil", "A", "1").is_none());
    assert!(!is_recording(), "no call yet");

    let call = ActiveCallRecording::begin_in(dir.path(), "live.mp3").expect("begin");
    assert!(is_recording());
    let path = call.path().to_path_buf();
    for i in 0..100 {
        tap_peer(0, &tone(880.0, i, 0.4));
        tap_mic(0, &tone(330.0, i, 0.4));
    }
    set_auto_record(false);
    assert!(!is_recording(), "turning the setting off pauses the recording");
    for i in 100..400 {
        tap_peer(0, &tone(880.0, i, 0.4));
        tap_mic(0, &tone(330.0, i, 0.4));
    }
    drop(call);
    assert!(!is_recording());

    let mut len = 0u64;
    for _ in 0..200 {
        let now = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if now > 0 && now == len {
            break;
        }
        len = now;
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let bytes = std::fs::read(&path).expect("finalized in the background");
    let samples: usize = rusty_mp3::decode_pipelined(&bytes).iter().map(|f| f.samples.len() / 2).sum();
    let seconds = samples as f32 / SAMPLE_RATE as f32;
    assert!((1.9..2.3).contains(&seconds), "only the enabled part was recorded, got {seconds}s");
}
