use nk_audio::spectrum::FFT_SIZE;
use nk_audio::tap::Tap;

fn last(tap: &Tap) -> f32 {
    let mut out = Vec::new();
    tap.snapshot(&mut out);
    *out.last().unwrap()
}

#[test]
fn the_tap_shows_the_song_before_the_volume() {
    let tap = Tap::default();
    tap.set_enabled(true);
    tap.set_volume(0.25);
    // Stereo frames played at a quarter volume.
    tap.push(&[0.25, 0.25, 0.125, 0.125], 2);
    assert!((last(&tap) - 0.5).abs() < 1e-6);
}

#[test]
fn a_muted_tap_shows_silence() {
    let tap = Tap::default();
    tap.set_enabled(true);
    tap.set_volume(0.0);
    tap.push(&[0.0, 0.0], 2);
    assert_eq!(last(&tap), 0.0);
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
