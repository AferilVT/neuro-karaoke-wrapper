//! Sample-rate conversion and channel remixing between the decoder and the output device.

/// Streaming linear-interpolation resampler for interleaved f32. Keeps the last input frame
/// between calls so chunk boundaries are seamless. Linear is adequate for v1 (spec: builder's call).
pub struct Resampler {
    channels: usize,
    step: f64,
    /// Position of the next output frame, in input frames, relative to `prev` (index 0).
    pos: f64,
    prev: Option<Vec<f32>>,
    passthrough: bool,
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32, channels: usize) -> Self {
        Self {
            channels: channels.max(1),
            step: in_rate as f64 / out_rate as f64,
            pos: 0.0,
            prev: None,
            passthrough: in_rate == out_rate,
        }
    }

    /// Reads `step` input frames per output frame (2.0 = an octave up, half as long).
    pub fn with_step(step: f64, channels: usize) -> Self {
        Self { channels: channels.max(1), step, pos: 0.0, prev: None, passthrough: step == 1.0 }
    }

    pub fn set_step(&mut self, step: f64) {
        self.step = step;
        self.passthrough = step == 1.0;
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        let ch = self.channels;
        let frames = input.len() / ch;
        if frames == 0 {
            return;
        }
        // Frame k of the virtual stream [prev, input...]; without prev, input starts at 0.
        let offset = usize::from(self.prev.is_some());
        let total = frames + offset;
        let frame = |k: usize| -> &[f32] {
            match (&self.prev, k) {
                (Some(p), 0) => p,
                _ => &input[(k - offset) * ch..(k - offset + 1) * ch],
            }
        };
        let mut pos = self.pos;
        while pos + 1.0 < total as f64 {
            let i = pos as usize;
            let t = (pos - i as f64) as f32;
            let (a, b) = (frame(i), frame(i + 1));
            out.extend(a.iter().zip(b).map(|(x, y)| x + (y - x) * t));
            pos += self.step;
        }
        self.pos = pos - (total - 1) as f64;
        self.prev = Some(input[(frames - 1) * ch..].to_vec());
    }
}

/// Map interleaved audio between channel counts: mono is duplicated, extra input channels are
/// averaged down to mono, and stereo fills the front pair of surround layouts.
pub fn remix(input: &[f32], in_ch: usize, out_ch: usize) -> Vec<f32> {
    if in_ch == out_ch || in_ch == 0 {
        return input.to_vec();
    }
    let frames = input.len() / in_ch;
    let mut out = Vec::with_capacity(frames * out_ch);
    for f in input.chunks_exact(in_ch) {
        if out_ch == 1 {
            out.push(f.iter().sum::<f32>() / in_ch as f32);
        } else if in_ch == 1 {
            out.extend(std::iter::repeat_n(f[0], out_ch));
        } else {
            out.extend((0..out_ch).map(|c| if c < in_ch.min(2) { f[c] } else { 0.0 }));
        }
    }
    out
}
