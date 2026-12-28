//! The tone a caller hears until the call is answered. Nothing is played.

use zalo_rust::ringback::sample;

fn loudest(from: f32, to: f32, rate: u32) -> f32 {
    let at = |seconds: f32| (seconds * rate as f32) as u64;
    (at(from)..at(to)).map(|frame| sample(frame, rate).abs()).fold(0.0, f32::max)
}

#[test]
fn the_tone_sounds_for_one_second_of_five() {
    for rate in [44_100, 48_000] {
        for start in [0.0, 5.0, 600.0] {
            assert!(loudest(start + 0.1, start + 0.9, rate) > 0.1, "{rate} {start}");
            assert_eq!(loudest(start + 1.01, start + 4.99, rate), 0.0, "{rate} {start}");
        }
        assert!(loudest(0.0, 5.0, rate) < 0.2, "it is not loud");
    }
}

#[test]
fn the_tone_has_the_pitch_of_a_phone_and_no_clicks() {
    let rate = 48_000;
    let rises = (1..u64::from(rate)).filter(|&f| sample(f - 1, rate) < 0.0 && sample(f, rate) >= 0.0).count();
    assert!((422..=428).contains(&rises), "{rises} Hz");
    let jump = (1..u64::from(rate) * 6).map(|f| (sample(f, rate) - sample(f - 1, rate)).abs()).fold(0.0, f32::max);
    assert!(jump < 0.01, "{jump}");
    assert_eq!(sample(3, 0), 0.0, "a broken device rate does no harm");
}
