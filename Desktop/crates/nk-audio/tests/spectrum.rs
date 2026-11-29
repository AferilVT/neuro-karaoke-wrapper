use nk_audio::spectrum::{fft, mirror, Analyzer, BANDS, BARS, FFT_SIZE};
use nk_audio::tap::Tap;

const RATE: u32 = 48_000;

fn sine(freq: f32, amp: f32) -> Vec<f32> {
    (0..FFT_SIZE).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin()).collect()
}

#[test]
fn fft_matches_dft_small() {
    let x: Vec<f32> = vec![0.3, -1.0, 0.25, 0.8, -0.5, 0.1, 0.0, 0.9];
    let (mut re, mut im) = (x.clone(), vec![0.0; 8]);
    fft(&mut re, &mut im);
    for k in 0..8 {
        let (mut r, mut i) = (0.0f32, 0.0f32);
        for (n, v) in x.iter().enumerate() {
            let a = -2.0 * std::f32::consts::PI * (k * n) as f32 / 8.0;
            r += v * a.cos();
            i += v * a.sin();
        }
        assert!((re[k] - r).abs() < 1e-4 && (im[k] - i).abs() < 1e-4, "bin {k}: {} {} vs {r} {i}", re[k], im[k]);
    }
}

#[test]
fn silence_is_zero() {
    let mut a = Analyzer::new(RATE);
    assert_eq!(a.bands(&vec![0.0; FFT_SIZE]), [0.0; BANDS]);
}

#[test]
fn sine_peaks_in_its_band() {
    let mut a = Analyzer::new(RATE);
    let mut bars = [0.0; BANDS];
    for _ in 0..30 {
        bars = a.bands(&sine(1000.0, 0.5));
    }
    let top = (0..BANDS).max_by(|&x, &y| bars[x].total_cmp(&bars[y])).unwrap();
    let want = a.band_for(1000.0);
    assert!(top.abs_diff(want) <= 1, "peak in bar {top}, 1 kHz is bar {want}");
    assert!(bars[top] > 0.5 && bars.iter().all(|b| (0.0..=1.0).contains(b)));
}

#[test]
fn smoothing_decays() {
    let mut a = Analyzer::new(RATE);
    for _ in 0..30 {
        a.bands(&sine(1000.0, 0.01));
    }
    let band = a.band_for(1000.0);
    let loud = a.bands(&sine(1000.0, 0.01))[band];
    let after = a.bands(&vec![0.0; FFT_SIZE])[band];
    assert!(after < loud && after > 0.0, "{loud} -> {after}");
    let mut last = after;
    for _ in 0..200 {
        last = a.bands(&vec![0.0; FFT_SIZE])[band];
    }
    assert_eq!(last, 0.0);
}

#[test]
fn short_input_is_zero_padded() {
    let mut a = Analyzer::new(RATE);
    let bars = a.bands(&[0.5; 10]);
    assert!(bars.iter().all(|b| b.is_finite()));
}

#[test]
fn tap_keeps_latest_mono_in_order() {
    let tap = Tap::default();
    tap.set_enabled(true);
    // Stereo: left = n, right = n + 1, so mono = n + 0.5.
    let stereo: Vec<f32> = (0..3000).flat_map(|n| [n as f32, n as f32 + 1.0]).collect();
    tap.push(&stereo, 2);
    let mut out = Vec::new();
    tap.snapshot(&mut out);
    assert_eq!(out.len(), FFT_SIZE);
    assert_eq!(out[0], (3000 - FFT_SIZE) as f32 + 0.5);
    assert_eq!(*out.last().unwrap(), 2999.5);
    tap.clear();
    tap.snapshot(&mut out);
    assert!(out.iter().all(|&x| x == 0.0));
}

#[test]
fn bars_mirror_out_from_the_middle() {
    let bands: [f32; BANDS] = std::array::from_fn(|i| i as f32);
    let bars = mirror(&bands);
    assert_eq!(BARS, 2 * BANDS);
    // Lowest band in the two middle bars, highest at both edges, symmetric.
    assert_eq!((bars[BANDS - 1], bars[BANDS]), (0.0, 0.0));
    assert_eq!((bars[0], bars[BARS - 1]), ((BANDS - 1) as f32, (BANDS - 1) as f32));
    for i in 0..BARS {
        assert_eq!(bars[i], bars[BARS - 1 - i], "bar {i}");
    }
}

#[test]
fn the_lowest_bands_do_not_repeat_each_other() {
    // Quiet noise: every bin a little different, so two bands only match if they read the same bins.
    let mut seed = 12345u32;
    let noise: Vec<f32> = (0..FFT_SIZE)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 0.1 - 0.05
        })
        .collect();
    let mut a = Analyzer::new(44_100);
    let mut bands = [0.0; BANDS];
    for _ in 0..40 {
        bands = a.bands(&noise);
    }
    for i in 0..8 {
        assert!(bands[i] > 0.0 && bands[i] < 1.0, "band {i} out of range: {}", bands[i]);
        assert_ne!(bands[i], bands[i + 1], "bands {i} and {} are identical", i + 1);
    }
}
