//! The visualizer's bars: an FFT of what is being heard, grouped into log-spaced bands and scaled
//! like the browser's AnalyserNode (Blackman window, 0.85 smoothing, −100..−30 dB → 0..1).

pub const FFT_SIZE: usize = 2048;
/// Frequency bands measured, low to high.
pub const BANDS: usize = 32;
/// Bars drawn: the bands mirrored out from the middle (see `mirror`).
pub const BARS: usize = 2 * BANDS;
const LOW_HZ: f32 = 40.0;
const HIGH_HZ: f32 = 16_000.0;
const SMOOTHING: f32 = 0.85;
const MIN_DB: f32 = -100.0;
const MAX_DB: f32 = -30.0;

/// In-place radix-2 FFT. `re.len()` must be a power of two equal to `im.len()`.
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        // One twiddle per k, shared by every block of this stage.
        for k in 0..len / 2 {
            let (s, c) = (ang * k as f64).sin_cos();
            let (wr, wi) = (c as f32, s as f32);
            for start in (0..n).step_by(len) {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// The FFT bins behind one band.
#[derive(Clone, Copy)]
enum Band {
    /// The loudest of bins `[lo, hi)`.
    Bins(usize, usize),
    /// A band narrower than a bin: the level at its centre, read between the two nearest bins
    /// (so neighbouring low bands don't show as copies of one bin).
    Between(f32),
}

/// Lower edge of band `i` (band `BANDS` is the top edge), log-spaced.
fn edge(i: usize) -> f32 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / BANDS as f32)
}

pub struct Analyzer {
    window: Vec<f32>,
    /// Smoothed linear magnitude per FFT bin.
    smooth: Vec<f32>,
    /// What each band reads, low to high.
    bands: Vec<Band>,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Analyzer {
    pub fn new(rate: u32) -> Self {
        let bin_hz = rate.max(1) as f32 / FFT_SIZE as f32;
        let n = FFT_SIZE as f32;
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = 2.0 * std::f32::consts::PI * i as f32 / n;
                0.42 - 0.5 * x.cos() + 0.08 * (2.0 * x).cos()
            })
            .collect();
        let top = (FFT_SIZE / 2 - 1) as f32;
        let bands = (0..BANDS)
            .map(|i| {
                let (from, to) = (edge(i) / bin_hz, edge(i + 1) / bin_hz);
                if to - from < 2.0 {
                    Band::Between(((from * to).sqrt()).min(top - 1.0))
                } else {
                    let lo = from.floor().min(top) as usize;
                    Band::Bins(lo, (to.floor().min(top) as usize).max(lo + 1))
                }
            })
            .collect();
        Self { window, smooth: vec![0.0; FFT_SIZE / 2], bands, re: vec![0.0; FFT_SIZE], im: vec![0.0; FFT_SIZE] }
    }

    /// The band that holds `freq`.
    pub fn band_for(&self, freq: f32) -> usize {
        (0..BANDS).find(|&i| freq < edge(i + 1)).unwrap_or(BANDS - 1)
    }

    /// Band levels (0..1, low to high) for the latest `FFT_SIZE` mono samples (shorter input is
    /// zero-padded).
    pub fn bands(&mut self, samples: &[f32]) -> [f32; BANDS] {
        for i in 0..FFT_SIZE {
            self.re[i] = samples.get(i).copied().unwrap_or(0.0) * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let scale = 1.0 / FFT_SIZE as f32;
        for (k, s) in self.smooth.iter_mut().enumerate() {
            let mag = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() * scale;
            *s = SMOOTHING * *s + (1.0 - SMOOTHING) * mag;
        }
        let mut out = [0.0; BANDS];
        for (o, band) in out.iter_mut().zip(&self.bands) {
            let m = match *band {
                Band::Bins(lo, hi) => self.smooth[lo..hi].iter().fold(0.0f32, |a, &b| a.max(b)),
                Band::Between(at) => {
                    let (k, t) = (at.floor() as usize, at.fract());
                    self.smooth[k] * (1.0 - t) + self.smooth[k + 1] * t
                }
            };
            let db = 20.0 * m.max(1e-12).log10();
            *o = ((db - MIN_DB) / (MAX_DB - MIN_DB)).clamp(0.0, 1.0);
        }
        out
    }
}

/// The bars as drawn: the lowest band in the middle, rising frequencies out to both edges.
pub fn mirror(bands: &[f32; BANDS]) -> [f32; BARS] {
    let mut out = [0.0; BARS];
    for (i, &b) in bands.iter().enumerate() {
        out[BANDS - 1 - i] = b;
        out[BANDS + i] = b;
    }
    out
}
