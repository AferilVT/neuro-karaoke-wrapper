//! The website's audio effects on interleaved f32 at the device rate: pitch (by playing faster or
//! slower, so tempo changes with it, like the site), speed (WSOLA time-stretch, pitch kept), a bass
//! low shelf and a reverb. Every stage is skipped while it is at its neutral value.
use crate::decode::Resampler;

pub const MIN_SPEED: f32 = 0.5;
pub const MAX_SPEED: f32 = 1.5;
pub const MAX_PITCH: i32 = 12;
/// Bass at 100 % boosts frequencies below this by `BASS_MAX_DB`.
const BASS_HZ: f32 = 200.0;
const BASS_MAX_DB: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectParams {
    /// 0..100 %.
    pub bass: f32,
    /// 0.5..1.5 ×.
    pub speed: f32,
    /// −12..12 semitones.
    pub pitch: i32,
    /// 0..100 %.
    pub reverb: f32,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self { bass: 0.0, speed: 1.0, pitch: 0, reverb: 0.0 }
    }
}

impl EffectParams {
    pub fn is_neutral(&self) -> bool {
        self.clamped() == Self::default()
    }

    /// Source seconds heard per output second.
    pub fn tempo(&self) -> f64 {
        let p = self.clamped();
        p.speed as f64 * pitch_ratio(p.pitch)
    }

    /// In range; NaN falls back to neutral.
    pub fn clamped(&self) -> Self {
        let pct = |v: f32| if v.is_finite() { v.clamp(0.0, 100.0) } else { 0.0 };
        Self {
            bass: pct(self.bass),
            speed: if self.speed.is_finite() { self.speed.clamp(MIN_SPEED, MAX_SPEED) } else { 1.0 },
            pitch: self.pitch.clamp(-MAX_PITCH, MAX_PITCH),
            reverb: pct(self.reverb),
        }
    }
}

fn pitch_ratio(semitones: i32) -> f64 {
    2f64.powf(semitones as f64 / 12.0)
}

pub struct Effects {
    rate: u32,
    channels: usize,
    params: EffectParams,
    pitch: Resampler,
    stretch: TimeStretch,
    bass: LowShelf,
    reverb: Reverb,
    /// Stretch input handed back unprocessed when speed returned to 1 (played before new audio).
    pending: Vec<f32>,
}

impl Effects {
    pub fn new(rate: u32, channels: usize) -> Self {
        let channels = channels.max(1);
        let rate = rate.max(1);
        Self {
            rate,
            channels,
            params: EffectParams::default(),
            pitch: Resampler::with_step(1.0, channels),
            stretch: TimeStretch::new(rate, channels),
            bass: LowShelf::new(rate, channels),
            reverb: Reverb::new(rate, channels),
            pending: Vec::new(),
        }
    }

    pub fn params(&self) -> EffectParams {
        self.params
    }

    pub fn set(&mut self, params: EffectParams) {
        let p = params.clamped();
        if p.speed == 1.0 && self.params.speed != 1.0 {
            self.stretch.drain_raw(&mut self.pending);
        }
        self.stretch.set_speed(p.speed as f64);
        if p.pitch != self.params.pitch {
            self.pitch.set_step(pitch_ratio(p.pitch));
        }
        // Off clears what they hold, so turning them back on starts clean.
        if p.bass == 0.0 && self.params.bass > 0.0 {
            self.bass.reset();
        }
        if p.reverb == 0.0 && self.params.reverb > 0.0 {
            self.reverb.reset();
        }
        self.bass.set_gain_db(p.bass / 100.0 * BASS_MAX_DB);
        self.reverb.set_mix(p.reverb / 100.0);
        self.params = p;
    }

    /// Clears everything held between calls (seek, new track, stop).
    pub fn reset(&mut self) {
        self.pitch = Resampler::with_step(pitch_ratio(self.params.pitch), self.channels);
        self.stretch = TimeStretch::new(self.rate, self.channels);
        self.stretch.set_speed(self.params.speed as f64);
        self.bass.reset();
        self.reverb.reset();
        self.pending.clear();
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.params.is_neutral() && self.pending.is_empty() {
            out.extend_from_slice(input);
            return;
        }
        let mut pitched = Vec::new();
        let a: &[f32] = if self.params.pitch != 0 {
            self.pitch.process(input, &mut pitched);
            &pitched
        } else {
            input
        };
        let mut b = std::mem::take(&mut self.pending);
        if self.params.speed != 1.0 {
            self.stretch.process(a, &mut b);
        } else {
            b.extend_from_slice(a);
        }
        self.bass.process(&mut b);
        self.reverb.process(&mut b);
        out.extend_from_slice(&b);
    }

    /// End of the stream: emits what the time-stretch still holds.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        let mut b = std::mem::take(&mut self.pending);
        if self.params.speed != 1.0 {
            self.stretch.flush(&mut b);
        }
        self.bass.process(&mut b);
        self.reverb.process(&mut b);
        out.extend_from_slice(&b);
    }
}

// ---- time-stretch (WSOLA) ---------------------------------------------------------------------

struct TimeStretch {
    ch: usize,
    /// Window length in frames (even); output hop is half of it.
    n: usize,
    hs: usize,
    search: usize,
    window: Vec<f32>,
    speed: f64,
    buf: Vec<f32>,
    /// `buf` summed to mono, one value per frame (what the search correlates).
    mono: Vec<f32>,
    /// Absolute input frame of `buf[0]`.
    base: usize,
    /// Nominal absolute input position of the next analysis frame.
    next: f64,
    /// Where the previous chosen frame naturally continues.
    prev_nat: Option<usize>,
    tail: Vec<f32>,
    total_in: usize,
    total_out: usize,
}

impl TimeStretch {
    fn new(rate: u32, ch: usize) -> Self {
        let n = ((rate as f32 * 0.04) as usize / 2 * 2).max(64);
        let hs = n / 2;
        // Periodic Hann: two windows at 50 % overlap sum to exactly 1.
        let window = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
        Self {
            ch,
            n,
            hs,
            search: (rate as f32 * 0.012) as usize,
            window,
            speed: 1.0,
            buf: Vec::new(),
            mono: Vec::new(),
            base: 0,
            next: 0.0,
            prev_nat: None,
            tail: vec![0.0; hs * ch],
            total_in: 0,
            total_out: 0,
        }
    }

    fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    fn end(&self) -> usize {
        self.base + self.buf.len() / self.ch
    }

    fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buf.extend_from_slice(input);
        self.mono.extend(input.chunks_exact(self.ch).map(|f| f.iter().sum::<f32>()));
        self.total_in += input.len() / self.ch;
        loop {
            let nominal = self.next.round() as usize;
            let (lo, hi) = match self.prev_nat {
                Some(_) => (nominal.saturating_sub(self.search).max(self.base), nominal + self.search),
                None => (nominal.max(self.base), nominal.max(self.base)),
            };
            let reach = hi.max(self.prev_nat.unwrap_or(0)) + self.n;
            if reach > self.end() {
                break;
            }
            let q = match self.prev_nat {
                None => lo,
                Some(r) => {
                    let mut best = (f32::MIN, lo);
                    let prev = &self.mono[r - self.base..r - self.base + self.n];
                    for c in (lo..=hi).step_by(2) {
                        let cand = &self.mono[c - self.base..c - self.base + self.n];
                        let corr: f32 = prev.iter().step_by(4).zip(cand.iter().step_by(4)).map(|(a, b)| a * b).sum();
                        if corr > best.0 {
                            best = (corr, c);
                        }
                    }
                    best.1
                }
            };
            let start = (q - self.base) * self.ch;
            // The first hop after a (re)start has nothing to cross-fade with: play it as is
            // rather than fading in from silence.
            let first = self.prev_nat.is_none();
            for i in 0..self.hs {
                let w = if first { 1.0 } else { self.window[i] };
                for c in 0..self.ch {
                    let x = self.buf[start + i * self.ch + c] * w;
                    out.push(self.tail[i * self.ch + c] + x);
                }
            }
            for i in 0..self.hs {
                let w = self.window[self.hs + i];
                for c in 0..self.ch {
                    self.tail[i * self.ch + c] = self.buf[start + (self.hs + i) * self.ch + c] * w;
                }
            }
            self.total_out += self.hs;
            self.prev_nat = Some(q + self.hs);
            self.next += self.hs as f64 * self.speed;
            let keep = (self.next.round() as usize).saturating_sub(self.search).min(q + self.hs);
            if keep > self.base {
                self.buf.drain(..(keep - self.base) * self.ch);
                self.mono.drain(..keep - self.base);
                self.base = keep;
            }
        }
    }

    fn flush(&mut self, out: &mut Vec<f32>) {
        let target = (self.total_in as f64 / self.speed).round() as usize;
        let start = out.len();
        let before = self.total_out;
        let zeros = vec![0.0; self.hs * self.ch];
        let mut guard = 0;
        while self.total_out < target && guard < 1000 {
            let total_in = self.total_in;
            self.process(&zeros, out);
            self.total_in = total_in;
            guard += 1;
        }
        let produced = self.total_out - before;
        let wanted = target.saturating_sub(before).min(produced);
        out.truncate(start + wanted * self.ch);
        self.restart();
    }

    /// Hands back the input not yet played, untouched (speed went back to 1).
    fn drain_raw(&mut self, out: &mut Vec<f32>) {
        let from = self.prev_nat.unwrap_or(self.next.round() as usize).max(self.base);
        if from < self.end() {
            out.extend_from_slice(&self.buf[(from - self.base) * self.ch..]);
        }
        self.restart();
    }

    fn restart(&mut self) {
        self.buf.clear();
        self.mono.clear();
        self.base = 0;
        self.next = 0.0;
        self.prev_nat = None;
        self.tail.iter_mut().for_each(|x| *x = 0.0);
        self.total_in = 0;
        self.total_out = 0;
    }
}

// ---- bass ---------------------------------------------------------------------------------------

struct LowShelf {
    rate: f32,
    ch: usize,
    gain_db: f32,
    c: [f32; 5],
    pre: f32,
    z: Vec<(f32, f32)>,
}

impl LowShelf {
    fn new(rate: u32, ch: usize) -> Self {
        Self { rate: rate as f32, ch, gain_db: 0.0, c: [1.0, 0.0, 0.0, 0.0, 0.0], pre: 1.0, z: vec![(0.0, 0.0); ch] }
    }

    /// RBJ cookbook low shelf (S = 1). Half the boost is taken off up front for headroom.
    fn set_gain_db(&mut self, g: f32) {
        if g == self.gain_db {
            return;
        }
        self.gain_db = g;
        let a = 10f32.powf(g / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * BASS_HZ / self.rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2.0 * std::f32::consts::SQRT_2;
        let sa = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + sa;
        self.c = [
            a * ((a + 1.0) - (a - 1.0) * cos + sa) / a0,
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            a * ((a + 1.0) - (a - 1.0) * cos - sa) / a0,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            ((a + 1.0) + (a - 1.0) * cos - sa) / a0,
        ];
        self.pre = 10f32.powf(-g / 40.0);
    }

    fn reset(&mut self) {
        self.z.iter_mut().for_each(|z| *z = (0.0, 0.0));
    }

    fn process(&mut self, buf: &mut [f32]) {
        if self.gain_db <= 0.0 {
            return;
        }
        let [b0, b1, b2, a1, a2] = self.c;
        for frame in buf.chunks_exact_mut(self.ch) {
            for (s, z) in frame.iter_mut().zip(self.z.iter_mut()) {
                let x = *s * self.pre;
                let y = b0 * x + z.0;
                *z = (b1 * x - a1 * y + z.1, b2 * x - a2 * y);
                *s = y.clamp(-1.0, 1.0);
            }
        }
    }
}

// ---- reverb (Freeverb) ----------------------------------------------------------------------------

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;
const FEEDBACK: f32 = 0.84 * 0.28 + 0.7;
const DAMP: f32 = 0.2;
const INPUT_GAIN: f32 = 0.015;
const WET_SCALE: f32 = 3.0;

struct Comb {
    buf: Vec<f32>,
    i: usize,
    store: f32,
}

impl Comb {
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.buf[self.i];
        self.store = y * (1.0 - DAMP) + self.store * DAMP;
        self.buf[self.i] = x + self.store * FEEDBACK;
        self.i = (self.i + 1) % self.buf.len();
        y
    }
}

struct Allpass {
    buf: Vec<f32>,
    i: usize,
}

impl Allpass {
    fn tick(&mut self, x: f32) -> f32 {
        let b = self.buf[self.i];
        self.buf[self.i] = x + b * 0.5;
        self.i = (self.i + 1) % self.buf.len();
        b - x
    }
}

struct Reverb {
    ch: usize,
    wet: f32,
    /// [side][...] for the left (0) and right (1) tunings.
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
}

impl Reverb {
    fn new(rate: u32, ch: usize) -> Self {
        let scale = |n: usize, side: usize| (((n + side * SPREAD) as f64 * rate as f64 / 44_100.0) as usize).max(1);
        let combs = |side| COMBS.iter().map(|&n| Comb { buf: vec![0.0; scale(n, side)], i: 0, store: 0.0 }).collect();
        let alls = |side| ALLPASSES.iter().map(|&n| Allpass { buf: vec![0.0; scale(n, side)], i: 0 }).collect();
        Self { ch, wet: 0.0, combs: [combs(0), combs(1)], allpasses: [alls(0), alls(1)] }
    }

    fn set_mix(&mut self, wet: f32) {
        self.wet = wet;
    }

    fn reset(&mut self) {
        for side in 0..2 {
            for c in &mut self.combs[side] {
                c.buf.iter_mut().for_each(|x| *x = 0.0);
                c.store = 0.0;
            }
            for a in &mut self.allpasses[side] {
                a.buf.iter_mut().for_each(|x| *x = 0.0);
            }
        }
    }

    fn process(&mut self, buf: &mut [f32]) {
        if self.wet <= 0.0 {
            return;
        }
        let dry = 1.0 - 0.6 * self.wet;
        let sides = if self.ch >= 2 { 2 } else { 1 };
        for frame in buf.chunks_exact_mut(self.ch) {
            let x = frame.iter().sum::<f32>() / self.ch as f32 * INPUT_GAIN;
            let mut wet = [0.0f32; 2];
            for (side, w) in wet.iter_mut().enumerate().take(sides) {
                let mut y: f32 = self.combs[side].iter_mut().map(|c| c.tick(x)).sum();
                for a in &mut self.allpasses[side] {
                    y = a.tick(y);
                }
                *w = y;
            }
            for (c, s) in frame.iter_mut().enumerate() {
                let w = wet[if sides == 2 { c % 2 } else { 0 }];
                *s = *s * dry + w * self.wet * WET_SCALE;
            }
        }
    }
}
