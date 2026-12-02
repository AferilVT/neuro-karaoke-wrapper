//! Audio outputs. The engine thread owns its sink; sinks never cross threads, so no `Send` bound.
use crate::tap::Tap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Gain ramp duration for abrupt volume/mute changes in `CpalSink` (~5 ms avoids audible clicks).
const GAIN_RAMP_SECS: f32 = 0.005;

pub trait AudioSink {
    fn sample_rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Write interleaved samples; returns how many samples were accepted (may be fewer when full).
    fn write(&mut self, interleaved: &[f32]) -> usize;
    /// Frames queued but not yet heard.
    fn buffered_frames(&self) -> usize {
        0
    }
    /// Drop queued audio (new track / seek).
    fn clear(&mut self) {}
    fn set_paused(&mut self, _paused: bool) {}
    /// Whether this sink applies output gain itself (so the engine leaves samples unscaled in the
    /// ring buffer for instant volume changes and pre-volume visualizer tapping).
    fn handles_volume(&self) -> bool {
        false
    }
    /// Linear output gain in `0.0..=1.0`, used when `handles_volume()` is true.
    fn set_volume(&mut self, _gain: f32) {}
}

/// Test sink: accepts everything instantly and counts frames.
pub struct NullSink {
    rate: u32,
    channels: u16,
    frames: Arc<AtomicU64>,
}

impl NullSink {
    pub fn new(rate: u32, channels: u16, frames: Arc<AtomicU64>) -> Self {
        Self { rate, channels, frames }
    }
}

impl AudioSink for NullSink {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn write(&mut self, interleaved: &[f32]) -> usize {
        self.frames.fetch_add((interleaved.len() / self.channels.max(1) as usize) as u64, Ordering::SeqCst);
        interleaved.len()
    }
}

/// Default output device via cpal, fed through a lock-free ring buffer (~0.5 s).
pub struct CpalSink {
    stream: cpal::Stream,
    producer: rtrb::Producer<f32>,
    /// Shared with the callback only so `clear` can drain it; the callback uses `try_lock`.
    consumer: Arc<Mutex<rtrb::Consumer<f32>>>,
    /// Target linear output gain (`f32::to_bits`), applied in the audio callback after `tap`.
    gain: Arc<AtomicU32>,
    capacity: usize,
    rate: u32,
    channels: u16,
    tap: Option<Tap>,
}

impl CpalSink {
    pub fn open() -> Result<Self, String> {
        Self::open_with_tap(None)
    }

    /// Also copies pre-volume audio into `tap` (the visualizer).
    pub fn open_with_tap(tap: Option<Tap>) -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = config.sample_rate();
        let channels = config.channels();
        let capacity = (rate as usize * channels as usize) / 2;
        let (producer, consumer) = rtrb::RingBuffer::<f32>::new(capacity);
        let consumer = Arc::new(Mutex::new(consumer));
        let gain = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let ramp_step = 1.0 / (rate as f32 * GAIN_RAMP_SECS).max(1.0);
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();
        if let Some(t) = &tap {
            t.set_rate(rate);
        }
        let (c, t, g) = (consumer.clone(), tap.clone(), gain.clone());
        let stream = match format {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, c, t, g, ramp_step),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, c, t, g, ramp_step),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, c, t, g, ramp_step),
            cpal::SampleFormat::I32 => build::<i32>(&device, &config, c, t, g, ramp_step),
            other => return Err(format!("unsupported device sample format {other}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { stream, producer, consumer, gain, capacity, rate, channels, tap })
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    consumer: Arc<Mutex<rtrb::Consumer<f32>>>,
    tap: Option<Tap>,
    gain: Arc<AtomicU32>,
    ramp_step: f32,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32> + Send + 'static,
{
    use cpal::traits::DeviceTrait;
    let silence = T::from_sample(0.0f32);
    let channels = (config.channels as usize).max(1);
    let mut current_gain: Option<f32> = None;
    device
        .build_output_stream(
            *config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
                let target = f32::from_bits(gain.load(Ordering::Relaxed));
                let mut filled = 0;
                if let Ok(mut c) = consumer.try_lock() {
                    let n = c.slots().min(out.len());
                    if n > 0 {
                        if let Ok(chunk) = c.read_chunk(n) {
                            if let Some(t) = &tap {
                                let (a, b) = chunk.as_slices();
                                t.push(a, channels);
                                t.push(b, channels);
                            }
                            let mut cur = current_gain.unwrap_or(target);
                            let mut ch_i = 0usize;
                            for (dst, src) in out.iter_mut().zip(chunk) {
                                if ch_i == 0 {
                                    let diff = target - cur;
                                    if diff.abs() <= ramp_step {
                                        cur = target;
                                    } else {
                                        cur += diff.signum() * ramp_step;
                                    }
                                }
                                *dst = T::from_sample(src * cur);
                                ch_i += 1;
                                if ch_i == channels {
                                    ch_i = 0;
                                }
                            }
                            current_gain = Some(cur);
                            filled = n;
                        }
                    } else {
                        current_gain = Some(target);
                    }
                }
                out[filled..].fill(silence);
            },
            |err| eprintln!("audio stream error: {err}"),
            None,
        )
        .map_err(|e| e.to_string())
}

impl AudioSink for CpalSink {
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn write(&mut self, interleaved: &[f32]) -> usize {
        let n = self.producer.slots().min(interleaved.len());
        if n == 0 {
            return 0;
        }
        match self.producer.write_chunk_uninit(n) {
            Ok(chunk) => chunk.fill_from_iter(interleaved[..n].iter().copied()),
            Err(_) => 0,
        }
    }
    fn buffered_frames(&self) -> usize {
        (self.capacity - self.producer.slots()) / self.channels.max(1) as usize
    }
    fn clear(&mut self) {
        if let Some(t) = &self.tap {
            t.clear();
        }
        if let Ok(mut c) = self.consumer.lock() {
            let n = c.slots();
            if let Ok(chunk) = c.read_chunk(n) {
                chunk.commit_all();
            }
        }
    }
    fn set_paused(&mut self, paused: bool) {
        use cpal::traits::StreamTrait;
        if let (true, Some(t)) = (paused, &self.tap) {
            t.clear();
        }
        let _ = if paused { self.stream.pause() } else { self.stream.play() };
    }
    fn handles_volume(&self) -> bool {
        true
    }
    fn set_volume(&mut self, gain: f32) {
        let g = if gain.is_nan() { 0.0 } else { gain.clamp(0.0, 1.0) };
        self.gain.store(g.to_bits(), Ordering::Relaxed);
        if let Some(t) = &self.tap {
            t.set_muted(g == 0.0);
        }
    }
}
