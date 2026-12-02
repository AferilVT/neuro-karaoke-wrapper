use nk_audio::spectrum::FFT_SIZE;
use nk_audio::tap::Tap;

fn last(tap: &Tap) -> f32 {
    let mut out = Vec::new();
    tap.snapshot(&mut out);
    *out.last().unwrap()
}

#[test]
fn the_tap_records_pre_volume_mono_mixdown() {
    let tap = Tap::default();
    tap.set_enabled(true);
    // Pre-volume stereo frames mixed down to mono.
    tap.push(&[0.75, 0.25, 0.6, 0.4], 2);
    assert!((last(&tap) - 0.5).abs() < 1e-6);
}

#[test]
fn a_muted_tap_shows_silence() {
    let tap = Tap::default();
    tap.set_enabled(true);
    tap.push(&[0.5, 0.5], 2);
    assert!((last(&tap) - 0.5).abs() < 1e-6);
    tap.set_muted(true);
    assert_eq!(last(&tap), 0.0);
    // Even non-zero pre-volume frames record silence while muted.
    tap.push(&[0.8, 0.8], 2);
    assert_eq!(last(&tap), 0.0);
    tap.set_muted(false);
    tap.push(&[0.8, 0.4], 2);
    assert!((last(&tap) - 0.6).abs() < 1e-6);
}

#[test]
fn the_tap_skips_work_while_the_visualizer_is_off() {
    let tap = Tap::default();
    tap.push(&[1.0; 8], 2);
    let mut out = Vec::new();
    tap.snapshot(&mut out);
    assert_eq!(out.len(), FFT_SIZE);
    assert!(out.iter().all(|&x| x == 0.0));
}
