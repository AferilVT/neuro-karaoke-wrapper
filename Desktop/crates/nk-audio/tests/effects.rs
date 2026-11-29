use nk_audio::effects::{EffectParams, Effects};

const RATE: u32 = 48_000;
const CH: usize = 2;

fn sine(freq: f32, secs: f32, amp: f32) -> Vec<f32> {
    let n = (RATE as f32 * secs) as usize;
    (0..n)
        .flat_map(|i| {
            let s = amp * (2.0 * std::f32::consts::PI * freq * i as f32 / RATE as f32).sin();
            [s; CH]
        })
        .collect()
}

/// Streams `input` through `fx` in uneven chunks (like the engine's packets).
fn run(fx: &mut Effects, input: &[f32]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut i = 0;
    let sizes = [1152 * CH, 1024 * CH, 576 * CH];
    let mut k = 0;
    while i < input.len() {
        let end = (i + sizes[k % 3]).min(input.len());
        fx.process(&input[i..end], &mut out);
        i = end;
        k += 1;
    }
    fx.flush(&mut out);
    out
}

fn frames(v: &[f32]) -> usize {
    v.len() / CH
}

/// Frequency of channel 0 from zero crossings over the middle half.
fn freq_of(v: &[f32]) -> f32 {
    let left: Vec<f32> = v.chunks_exact(CH).map(|f| f[0]).collect();
    let (a, b) = (left.len() / 4, left.len() * 3 / 4);
    let crossings = left[a..b].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    crossings as f32 * RATE as f32 / (b - a) as f32
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

fn rms(v: &[f32]) -> f32 {
    (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt()
}

fn fx(p: EffectParams) -> Effects {
    let mut e = Effects::new(RATE, CH);
    e.set(p);
    e
}

#[test]
fn neutral_is_bit_identical() {
    let input = sine(440.0, 0.5, 0.5);
    let mut e = fx(EffectParams::default());
    assert!(EffectParams::default().is_neutral());
    assert_eq!(run(&mut e, &input), input);
}

#[test]
fn speed_changes_length() {
    let input = sine(440.0, 1.0, 0.5);
    for (speed, want) in [(0.5f32, 2.0f32), (1.5, 1.0 / 1.5)] {
        let out = run(&mut fx(EffectParams { speed, ..Default::default() }), &input);
        let secs = frames(&out) as f32 / RATE as f32;
        assert!((secs - want).abs() / want < 0.03, "speed {speed}: got {secs} s, want {want} s");
    }
}

#[test]
fn speed_keeps_pitch() {
    let input = sine(440.0, 2.0, 0.5);
    for speed in [0.5f32, 1.5] {
        let out = run(&mut fx(EffectParams { speed, ..Default::default() }), &input);
        let f = freq_of(&out);
        assert!((f - 440.0).abs() < 440.0 * 0.03, "speed {speed}: {f} Hz");
    }
}

#[test]
fn pitch_up_octave_doubles_frequency_and_halves_length() {
    let input = sine(440.0, 1.0, 0.5);
    let out = run(&mut fx(EffectParams { pitch: 12, ..Default::default() }), &input);
    let f = freq_of(&out);
    assert!((f - 880.0).abs() < 880.0 * 0.03, "{f} Hz");
    let secs = frames(&out) as f32 / RATE as f32;
    assert!((secs - 0.5).abs() < 0.02, "{secs} s");
}

#[test]
fn bass_boosts_low_not_high() {
    let gain = |freq: f32| {
        let input = sine(freq, 0.5, 0.05);
        let out = run(&mut fx(EffectParams { bass: 100.0, ..Default::default() }), &input);
        rms(&out[out.len() / 2..]) / rms(&input[input.len() / 2..])
    };
    let (low, high) = (gain(60.0), gain(5000.0));
    assert!(low > high * 5.0, "low {low} high {high}");
}

#[test]
fn bass_never_exceeds_unity_peak() {
    let input = sine(60.0, 0.5, 0.9);
    let out = run(&mut fx(EffectParams { bass: 100.0, ..Default::default() }), &input);
    assert!(peak(&out) <= 1.0, "{}", peak(&out));
}

#[test]
fn reverb_adds_tail_after_impulse() {
    let mut input = vec![0.0f32; RATE as usize * CH];
    input[0] = 1.0;
    input[1] = 1.0;
    let out = run(&mut fx(EffectParams { reverb: 100.0, ..Default::default() }), &input);
    let tail = &out[(RATE as usize / 5) * CH..(RATE as usize / 2) * CH];
    assert!(rms(tail) > 1e-4, "no tail: {}", rms(tail));
}

#[test]
fn reverb_is_stable() {
    let mut seed = 1u32;
    let input: Vec<f32> = (0..RATE as usize * 10 * CH)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        })
        .map(|x| x * 0.5)
        .collect();
    let out = run(&mut fx(EffectParams { reverb: 100.0, ..Default::default() }), &input);
    assert!(out.iter().all(|x| x.is_finite()));
    assert!(peak(&out) < 4.0, "{}", peak(&out));
}

#[test]
fn reset_clears_tail() {
    let mut e = fx(EffectParams { reverb: 100.0, speed: 0.75, ..Default::default() });
    let _ = run(&mut e, &sine(440.0, 0.5, 0.8));
    e.reset();
    let out = run(&mut e, &vec![0.0; 4096 * CH]);
    assert!(peak(&out) < 1e-6, "{}", peak(&out));
}

#[test]
fn params_clamp_nan_and_range() {
    let p = EffectParams { bass: f32::NAN, speed: 9.0, pitch: -40, reverb: -5.0 }.clamped();
    assert_eq!(p, EffectParams { bass: 0.0, speed: 1.5, pitch: -12, reverb: 0.0 });
    let p = EffectParams { bass: 500.0, speed: f32::NAN, pitch: 40, reverb: 200.0 }.clamped();
    assert_eq!(p, EffectParams { bass: 100.0, speed: 1.0, pitch: 12, reverb: 100.0 });
}

#[test]
fn tempo_combines_speed_and_pitch() {
    let p = EffectParams { speed: 1.5, pitch: 12, ..Default::default() };
    assert!((p.tempo() - 3.0).abs() < 1e-9);
    assert!((EffectParams::default().tempo() - 1.0).abs() < 1e-12);
}

#[test]
fn speed_back_to_one_loses_no_audio() {
    let input = sine(440.0, 1.0, 0.5);
    let mut e = fx(EffectParams { speed: 0.75, ..Default::default() });
    let mut out = Vec::new();
    let half = input.len() / 2;
    e.process(&input[..half], &mut out);
    let stretched = frames(&out);
    e.set(EffectParams::default());
    e.process(&input[half..], &mut out);
    // The first half plays at 0.75× (some of it still buffered, handed back raw), the second at 1×.
    let want = frames(&input[..half]) as f32 / 0.75;
    let got = frames(&out) as f32;
    assert!(stretched > 0);
    assert!(got > frames(&input) as f32 && got < want + frames(&input[half..]) as f32 + 100.0, "{got}");
}

#[test]
fn leaving_one_x_does_not_dip() {
    let mut fx = Effects::new(RATE, CH);
    let dc = vec![0.5f32; 4800 * CH];
    let mut out = Vec::new();
    fx.process(&dc, &mut out);
    fx.set(EffectParams { speed: 1.3, ..Default::default() });
    let mut after = Vec::new();
    fx.process(&vec![0.5f32; 9600 * CH], &mut after);
    assert!(!after.is_empty());
    let low = after.iter().cloned().fold(f32::MAX, f32::min);
    assert!(low > 0.45, "output dipped to {low} when speed left 1x");
}

fn silent_after_reenable(p_on: EffectParams) -> f32 {
    let mut fx = Effects::new(RATE, CH);
    fx.set(p_on);
    let mut sink = Vec::new();
    fx.process(&sine(80.0, 0.5, 0.5), &mut sink);
    fx.set(EffectParams::default());
    fx.process(&vec![0.0; 4800 * CH], &mut sink);
    fx.set(p_on);
    let mut out = Vec::new();
    fx.process(&vec![0.0; 4800 * CH], &mut out);
    peak(&out)
}

#[test]
fn bass_off_then_on_starts_clean() {
    assert_eq!(silent_after_reenable(EffectParams { bass: 100.0, ..Default::default() }), 0.0);
}

#[test]
fn reverb_off_then_on_has_no_ghost_tail() {
    assert_eq!(silent_after_reenable(EffectParams { reverb: 100.0, ..Default::default() }), 0.0);
}

/// Cost check, not a pass/fail test: `cargo test --release --test effects -- --ignored --nocapture`.
#[test]
#[ignore]
fn bench_speed() {
    let input = sine(440.0, 20.0, 0.5);
    let mut fx = fx(EffectParams { speed: 1.25, ..Default::default() });
    let t = std::time::Instant::now();
    let out = run(&mut fx, &input);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    println!("speed 1.25x: 20 s of audio in {ms:.1} ms ({:.2}% of real time)", ms / 20_000.0 * 100.0);
    assert!(!out.is_empty());
}
