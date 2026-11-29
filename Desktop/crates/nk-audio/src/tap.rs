//! A copy of the last moments sent to the speakers, for the visualizer. The audio callback only
//! ever `try_lock`s, so a busy reader never makes it wait.
use crate::spectrum::FFT_SIZE;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct Tap {
    inner: Arc<Mutex<Ring>>,
    /// Off while the visualizer isn't drawing: the callback then skips the mixdown.
    on: Arc<AtomicBool>,
}

struct Ring {
    rate: u32,
    buf: Vec<f32>,
    /// Next write index.
    at: usize,
    /// 1 / volume, so the bars show the song rather than the volume slider (0 when muted).
    unscale: f32,
}

impl Default for Ring {
    fn default() -> Self {
        Self { rate: 0, buf: Vec::new(), at: 0, unscale: 1.0 }
    }
}

impl Tap {
    /// Adds interleaved samples, mixed down to mono. Skipped while disabled or when the reader
    /// holds the lock.
    pub fn push(&self, interleaved: &[f32], channels: usize) {
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut r) = self.inner.try_lock() else { return };
        if r.buf.len() != FFT_SIZE {
            r.buf = vec![0.0; FFT_SIZE];
            r.at = 0;
        }
        let ch = channels.max(1);
        for frame in interleaved.chunks_exact(ch) {
            let at = r.at;
            r.buf[at] = frame.iter().sum::<f32>() * r.unscale / ch as f32;
            r.at = (at + 1) % FFT_SIZE;
        }
    }

    /// The latest `FFT_SIZE` samples, oldest first (zeros before anything played).
    pub fn snapshot(&self, out: &mut Vec<f32>) {
        out.clear();
        let Ok(r) = self.inner.lock() else { return out.resize(FFT_SIZE, 0.0) };
        if r.buf.len() != FFT_SIZE {
            out.resize(FFT_SIZE, 0.0);
            return;
        }
        out.extend_from_slice(&r.buf[r.at..]);
        out.extend_from_slice(&r.buf[..r.at]);
    }

    /// The output's sample rate (0 until a device is open).
    pub fn rate(&self) -> u32 {
        self.inner.lock().map_or(0, |r| r.rate)
    }

    pub fn set_rate(&self, rate: u32) {
        if let Ok(mut r) = self.inner.lock() {
            r.rate = rate;
        }
    }

    /// Whether the audio callback records anything.
    pub fn set_enabled(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    /// The output volume (0..=1) applied before the samples reach the tap.
    pub fn set_volume(&self, volume: f32) {
        if let Ok(mut r) = self.inner.lock() {
            r.unscale = if volume > 1e-3 { 1.0 / volume } else { 0.0 };
        }
    }

    /// Silence (paused or stopped).
    pub fn clear(&self) {
        if let Ok(mut r) = self.inner.lock() {
            r.buf.iter_mut().for_each(|x| *x = 0.0);
        }
    }
}
