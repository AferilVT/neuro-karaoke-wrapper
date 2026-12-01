//! Sound shaping on interleaved f32: a 10-band peaking equalizer, crossfade curve, and
//! perceptual volume taper. Pure maths, tested without an audio device.

pub const BANDS_HZ: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const MAX_GAIN_DB: f32 = 12.0;
const Q: f32 = 1.41;
/// Bands at or above this fraction of the sample rate are skipped (too close to Nyquist).
const NYQUIST_GUARD: f32 = 0.45;
/// Dynamic range (dB) of the volume slider taper.
const VOLUME_RANGE_DB: f32 = 50.0;

/// Maps a 0..=1 UI volume slider position to a linear amplitude gain using a smooth ~50 dB
/// exponential taper (`0.0` at mute, `1.0` at max). NaN counts as `0.0`.
pub fn volume_gain(slider: f32) -> f32 {
    if slider.is_nan() || slider <= 0.0 {
        return 0.0;
    }
    if slider >= 1.0 {
        return 1.0;
    }
    let b = 10.0f32.powf(VOLUME_RANGE_DB / 20.0);
    (b.powf(slider) - 1.0) / (b - 1.0)
}

/// Gain per band in dB, in `BANDS_HZ` order.
pub type Gains = [f32; 10];

pub const PRESETS: &[(&str, Gains)] = &[
    ("Flat", [0.0; 10]),
    ("Bass Boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 5.0, 6.0]),
    ("Vocal", [-3.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0]),
    ("Rock", [4.0, 3.0, 1.0, -1.0, -2.0, -1.0, 1.0, 3.0, 4.0, 4.0]),
    ("Electronic", [5.0, 4.0, 1.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0]),
];

/// Equal-power crossfade: (outgoing, incoming) gains after `elapsed` of `total` frames.
pub fn crossfade_gains(elapsed_frames: u64, total_frames: u64) -> (f32, f32) {
    if total_frames == 0 {
        return (0.0, 1.0);
    }
    let p = (elapsed_frames as f64 / total_frames as f64).clamp(0.0, 1.0);
    let angle = p * std::f64::consts::FRAC_PI_2;
    if p >= 1.0 {
        return (0.0, 1.0);
    }
    (angle.cos() as f32, angle.sin() as f32)
}

#[derive(Debug, Clone, Copy)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    /// RBJ audio-EQ-cookbook peaking filter.
    fn peaking(freq: f32, gain_db: f32, rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * Q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// |H(e^jw)| at `freq`.
    fn magnitude(&self, freq: f32, rate: f32) -> f32 {
        let w = 2.0 * std::f64::consts::PI * freq as f64 / rate as f64;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (b0, b1, b2, a1, a2) = (self.b0 as f64, self.b1 as f64, self.b2 as f64, self.a1 as f64, self.a2 as f64);
        let num = ((b0 + b1 * c1 + b2 * c2).powi(2) + (b1 * s1 + b2 * s2).powi(2)).sqrt();
        let den = ((1.0 + a1 * c1 + a2 * c2).powi(2) + (a1 * s1 + a2 * s2).powi(2)).sqrt();
        (num / den) as f32
    }
}

/// A 10-band peaking EQ over interleaved samples, with automatic headroom so boosts never clip.
pub struct Equalizer {
    rate: f32,
    channels: usize,
    filters: Vec<Coeffs>,
    /// Transposed direct form II state, `[filter][channel] = (z1, z2)`.
    state: Vec<Vec<(f32, f32)>>,
    pre_gain: f32,
}

impl Equalizer {
    /// Starts bypassed.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        Self { rate: sample_rate.max(1) as f32, channels: channels.max(1), filters: Vec::new(), state: Vec::new(), pre_gain: 1.0 }
    }

    /// `None` turns the EQ off. Gains are clamped to ±12 dB; NaN counts as 0.
    pub fn set_gains(&mut self, gains: Option<Gains>) {
        self.filters.clear();
        let Some(gains) = gains else {
            self.state.clear();
            self.pre_gain = 1.0;
            return;
        };
        for (freq, g) in BANDS_HZ.iter().zip(gains) {
            let g = if g.is_finite() { g.clamp(-MAX_GAIN_DB, MAX_GAIN_DB) } else { 0.0 };
            if g != 0.0 && *freq < NYQUIST_GUARD * self.rate {
                self.filters.push(Coeffs::peaking(*freq, g, self.rate));
            }
        }
        // Keep existing state where possible so a slider drag does not click.
        self.state.resize(self.filters.len(), vec![(0.0, 0.0); self.channels]);
        self.pre_gain = 1.0 / self.peak_response().max(1.0);
    }

    /// Highest combined gain over the audible range (log-spaced probe), for headroom.
    fn peak_response(&self) -> f32 {
        let top = (self.rate * 0.5).min(20_000.0);
        let steps = 240;
        (0..=steps)
            .map(|i| 20.0 * (top / 20.0).powf(i as f32 / steps as f32))
            .map(|f| self.filters.iter().map(|c| c.magnitude(f, self.rate)).product::<f32>())
            .fold(1.0f32, f32::max)
    }

    pub fn is_active(&self) -> bool {
        !self.filters.is_empty()
    }

    pub fn process(&mut self, interleaved: &mut [f32]) {
        if self.filters.is_empty() {
            return;
        }
        let ch = self.channels;
        for frame in interleaved.chunks_exact_mut(ch) {
            for (c, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * self.pre_gain;
                for (f, st) in self.filters.iter().zip(self.state.iter_mut()) {
                    let (z1, z2) = st[c];
                    let y = f.b0 * x + z1;
                    st[c] = (f.b1 * x - f.a1 * y + z2, f.b2 * x - f.a2 * y);
                    x = y;
                }
                *sample = x;
            }
        }
    }
}
