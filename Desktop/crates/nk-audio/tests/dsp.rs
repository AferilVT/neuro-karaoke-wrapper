use nk_audio::dsp::{crossfade_gains, volume_gain, Equalizer, BANDS_HZ, PRESETS};
use std::f32::consts::PI;

/// Deterministic noise in [-peak, peak].
fn noise(n: usize, peak: f32) -> Vec<f32> {
    let mut x: u32 = 0x1234_5678;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 * 2.0 - 1.0) * peak
        })
        .collect()
}

fn sine_stereo(freq: f32, rate: u32, secs: f32, amp: f32) -> Vec<f32> {
    let n = (rate as f32 * secs) as usize;
    (0..n).flat_map(|i| {
        let v = amp * (2.0 * PI * freq * i as f32 / rate as f32).sin();
        [v, v]
    }).collect()
}

fn tail_peak(buf: &[f32]) -> f32 {
    buf[buf.len() / 2..].iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

#[test]
fn flat_is_bit_exact() {
    let input = noise(4096, 0.9);
    for gains in [Some([0.0; 10]), None] {
        let mut eq = Equalizer::new(44_100, 2);
        eq.set_gains(gains);
        assert!(!eq.is_active());
        let mut buf = input.clone();
        eq.process(&mut buf);
        assert_eq!(buf.iter().map(|s| s.to_bits()).collect::<Vec<_>>(), input.iter().map(|s| s.to_bits()).collect::<Vec<_>>());
    }
}

#[test]
fn band_boost_shapes_spectrum() {
    let mut gains = [0.0; 10];
    gains[5] = 6.0;
    assert_eq!(BANDS_HZ[5], 1000.0);
    let run = |freq: f32| {
        let mut eq = Equalizer::new(44_100, 2);
        eq.set_gains(Some(gains));
        assert!(eq.is_active());
        let mut buf = sine_stereo(freq, 44_100, 1.0, 0.25);
        eq.process(&mut buf);
        tail_peak(&buf)
    };
    let ratio = run(1000.0) / run(8000.0);
    assert!((1.8..=2.2).contains(&ratio), "ratio {ratio}");
}

#[test]
fn boost_never_exceeds_input_peak() {
    let mut eq = Equalizer::new(44_100, 2);
    eq.set_gains(Some([12.0; 10]));
    let mut buf = noise(44_100 * 2, 0.5);
    eq.process(&mut buf);
    assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 0.5 * 1.05), "peak {}", tail_peak(&buf));
}

#[test]
fn high_band_skipped_near_nyquist() {
    let mut gains = [0.0; 10];
    gains[9] = 12.0;
    let mut eq = Equalizer::new(22_050, 2);
    eq.set_gains(Some(gains));
    let input = noise(8192, 0.5);
    let mut buf = input.clone();
    eq.process(&mut buf);
    assert_eq!(buf, input);
    for rate in [48_000, 96_000] {
        let mut eq = Equalizer::new(rate, 2);
        eq.set_gains(Some([12.0; 10]));
        let mut buf = noise(8192, 0.5);
        eq.process(&mut buf);
        assert!(buf.iter().all(|s| s.is_finite()));
    }
    // NaN gains count as 0.
    let mut eq = Equalizer::new(44_100, 2);
    eq.set_gains(Some([f32::NAN; 10]));
    assert!(!eq.is_active());
}

#[test]
fn curve_is_equal_power() {
    assert_eq!(crossfade_gains(0, 100), (1.0, 0.0));
    let (o, i) = crossfade_gains(100, 100);
    assert!(o.abs() < 1e-6 && (i - 1.0).abs() < 1e-6);
    let (o, i) = crossfade_gains(200, 100);
    assert!(o.abs() < 1e-6 && (i - 1.0).abs() < 1e-6);
    assert_eq!(crossfade_gains(5, 0), (0.0, 1.0));
    let (o, i) = crossfade_gains(50, 100);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert!((o - half).abs() < 1e-3 && (i - half).abs() < 1e-3);
    for k in 0..=100 {
        let (o, i) = crossfade_gains(k, 100);
        assert!((o * o + i * i - 1.0).abs() < 1e-3);
    }
}

#[test]
fn presets_in_range() {
    assert_eq!(PRESETS[0], ("Flat", [0.0; 10]));
    for (_, g) in PRESETS {
        assert!(g.iter().all(|v| (-12.0..=12.0).contains(v)));
    }
    let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), PRESETS.len());
    assert!(PRESETS.len() >= 6);
}

#[test]
fn volume_taper_is_smooth_monotonic_and_clamped() {
    assert_eq!(volume_gain(0.0), 0.0);
    assert_eq!(volume_gain(-0.5), 0.0);
    assert_eq!(volume_gain(f32::NAN), 0.0);
    assert_eq!(volume_gain(1.0), 1.0);
    assert_eq!(volume_gain(1.5), 1.0);
    // ~50 dB exponential taper: mid slider is well below linear 0.5 (~-25 dB).
    let half = volume_gain(0.5);
    assert!((0.04..0.07).contains(&half), "half gain {half}");
    let eighty = volume_gain(0.8);
    assert!((0.25..0.38).contains(&eighty), "80% gain {eighty}");
    let mut prev = 0.0;
    for step in 1..=100 {
        let g = volume_gain(step as f32 / 100.0);
        assert!(g > prev, "not strictly increasing at step {step}: {g} <= {prev}");
        prev = g;
    }
}
