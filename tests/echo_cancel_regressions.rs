//! Echo cancellation: simulated speaker echo is removed from the microphone while the local
//! voice survives, and the playback reference stays bounded and time-aligned.
use zalo_rust::echo_cancel::{EchoCanceller, EchoReference, BLOCK_SAMPLES, REFERENCE_MAX_SAMPLES};
use zalo_rust::media::{FRAME_SAMPLES, SAMPLE_RATE};

/// Deterministic speech-like signal: band-limited noise with syllable-rate loudness changes.
fn speech(seed: u32, samples: usize, amp: f32) -> Vec<f32> {
    let mut state = seed.max(1);
    let (mut low, mut slow) = (0.0_f32, 0.0_f32);
    (0..samples)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let white = state as f32 / u32::MAX as f32 * 2.0 - 1.0;
            low += 0.35 * (white - low);
            slow += 0.02 * (low - slow);
            let t = i as f32 / SAMPLE_RATE as f32;
            let envelope = 0.55 + 0.45 * (2.0 * std::f32::consts::PI * 3.1 * t + seed as f32).sin();
            (low - slow) * envelope * amp
        })
        .collect()
}

/// Speaker-to-microphone path: `delay` samples late, quieter, with two reflections.
fn echo_of(played: &[f32], delay: usize) -> Vec<f32> {
    let at = |i: usize, d: usize| if i >= d { played[i - d] } else { 0.0 };
    (0..played.len())
        .map(|i| 0.5 * at(i, delay) + 0.2 * at(i, delay + 37) - 0.1 * at(i, delay + 111))
        .collect()
}

fn run(played: &[f32], mic: &[f32]) -> Vec<f32> {
    let mut aec = EchoCanceller::new();
    let mut out = Vec::with_capacity(mic.len());
    for (p, m) in played.as_chunks::<FRAME_SAMPLES>().0.iter().zip(mic.as_chunks::<FRAME_SAMPLES>().0) {
        let mut frame = m.to_vec();
        aec.process(p, &mut frame);
        out.extend_from_slice(&frame);
    }
    out
}

fn power(pcm: &[f32]) -> f64 {
    pcm.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / pcm.len().max(1) as f64
}

fn db(ratio: f64) -> f64 {
    10.0 * ratio.max(1e-12).log10()
}

fn seconds(n: usize) -> usize {
    n * SAMPLE_RATE as usize
}

#[test]
fn speaker_echo_is_removed_at_several_device_delays() {
    for delay_ms in [20usize, 80, 160] {
        let played = speech(7, seconds(10), 0.8);
        let mic = echo_of(&played, delay_ms * SAMPLE_RATE as usize / 1000);
        let out = run(&played, &mic);
        let tail = seconds(6)..seconds(10);
        let removed = db(power(&mic[tail.clone()]) / power(&out[tail]));
        println!("delay {delay_ms} ms: echo reduced by {removed:.1} dB");
        assert!(removed > 20.0, "delay {delay_ms} ms: only {removed:.1} dB");
    }
}

#[test]
fn local_voice_passes_when_the_peer_is_silent() {
    let played = vec![0.0; seconds(6)];
    let voice = speech(99, seconds(6), 0.8);
    let out = run(&played, &voice);
    let tail = seconds(3)..seconds(6);
    let change = db(power(&out[tail.clone()]) / power(&voice[tail]));
    println!("near-end only: {change:.1} dB");
    assert!(change.abs() < 3.0, "voice level changed by {change:.1} dB");
}

#[test]
fn local_voice_survives_after_the_echo_was_learned() {
    let mut played = speech(7, seconds(10), 0.8);
    played[seconds(7)..].fill(0.0);
    let voice = speech(99, seconds(10), 0.8);
    let mic: Vec<f32> = echo_of(&played, 1280)
        .iter()
        .enumerate()
        .map(|(i, e)| if i >= seconds(7) { e + voice[i] } else { *e })
        .collect();
    let out = run(&played, &mic);
    let tail = seconds(8)..seconds(10);
    let change = db(power(&out[tail.clone()]) / power(&voice[tail]));
    println!("near-end after echo: {change:.1} dB");
    assert!(change.abs() < 3.0, "voice level changed by {change:.1} dB");
}

#[test]
fn bursty_device_callbacks_still_cancel() {
    let played = speech(7, seconds(10), 0.8);
    let mic = echo_of(&played, 1280);
    let mut reference = EchoReference::new(48_000, 2);
    let mut aec = EchoCanceller::new();
    let mut out = Vec::new();
    for (p, m) in played.as_chunks::<{ FRAME_SAMPLES * 2 }>().0.iter().zip(mic.as_chunks::<{ FRAME_SAMPLES * 2 }>().0) {
        let speaker: Vec<f32> = p.iter().flat_map(|s| [*s; 6]).collect();
        reference.push_played(&speaker);
        for half in m.as_chunks::<FRAME_SAMPLES>().0 {
            let mut frame = half.to_vec();
            aec.process(&reference.take_blocks(), &mut frame);
            out.extend_from_slice(&frame);
        }
    }
    let tail = seconds(6)..seconds(10);
    let removed = db(power(&mic[tail.clone()]) / power(&out[tail]));
    println!("bursty 48 kHz stereo: echo reduced by {removed:.1} dB");
    assert!(removed > 15.0, "only {removed:.1} dB");
}

#[test]
fn reference_keeps_whole_blocks_and_is_bounded() {
    let mut reference = EchoReference::new(SAMPLE_RATE, 1);
    reference.push_played(&vec![0.1; BLOCK_SAMPLES + 50]);
    assert_eq!(reference.take_blocks().len(), BLOCK_SAMPLES);
    assert!(reference.take_blocks().is_empty());
    reference.push_played(&vec![0.1; BLOCK_SAMPLES - 50]);
    assert_eq!(reference.take_blocks().len(), BLOCK_SAMPLES, "the remainder is not lost");

    for _ in 0..100 {
        reference.push_played(&vec![0.1; FRAME_SAMPLES]);
    }
    assert_eq!(reference.take_blocks().len(), REFERENCE_MAX_SAMPLES);
    reference.push_played(&vec![0.1; FRAME_SAMPLES]);
    reference.clear();
    assert!(reference.take_blocks().is_empty());
}
