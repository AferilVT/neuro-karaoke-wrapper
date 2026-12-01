//! The playback engine: one thread that opens HTTP streams, decodes with symphonia, converts to
//! the device format and feeds an `AudioSink`. Every event carries the load id so the app can
//! ignore events from a track the user has already moved past.
use crate::decode::{remix, Resampler};
use crate::dsp::{crossfade_gains, volume_gain, Equalizer, Gains};
use crate::effects::{EffectParams, Effects};
use crate::sink::AudioSink;
use crate::source::HttpSource;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

const POSITION_EVERY: Duration = Duration::from_millis(250);
const MAX_DECODE_ERRORS: u32 = 20;
const IDLE_POLL: Duration = Duration::from_millis(50);
const FULL_SLEEP: Duration = Duration::from_millis(5);

#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    Loading { id: u64 },
    Playing { id: u64 },
    Paused { id: u64 },
    Position { id: u64, ms: u64, duration_ms: Option<u64> },
    Ended { id: u64 },
    Error { id: u64, message: String },
}

impl PlayerEvent {
    pub fn id(&self) -> u64 {
        match self {
            PlayerEvent::Loading { id }
            | PlayerEvent::Playing { id }
            | PlayerEvent::Paused { id }
            | PlayerEvent::Position { id, .. }
            | PlayerEvent::Ended { id }
            | PlayerEvent::Error { id, .. } => *id,
        }
    }
}

/// Builds the output on the engine thread (lazily, on the first load).
pub type SinkFactory = Box<dyn FnOnce() -> Result<Box<dyn AudioSink>, String> + Send>;

enum Cmd {
    Load { id: u64, url: String },
    /// Open `url` beside the playing track and fade over to it.
    Crossfade { id: u64, url: String, fade_ms: u64 },
    /// A crossfade's track, opened on a loader thread (an HTTP open on this thread would
    /// underrun the ~0.5 s output buffer).
    Incoming { id: u64, track: Result<Track, String>, fade_ms: u64 },
    Eq(Option<Gains>),
    Effects(EffectParams),
    Play,
    Pause,
    Seek(u64),
    Volume(f32),
    Stop,
    /// End the engine thread (and close its output stream).
    Quit,
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<Cmd>,
    latest: Arc<AtomicU64>,
}

impl EngineHandle {
    /// Start loading `url`; returns its load id. Supersedes any earlier load.
    pub fn load(&self, url: String) -> u64 {
        let id = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.tx.send(Cmd::Load { id, url });
        id
    }
    /// Fade from the playing track into `url` over `fade_ms`; returns the new load id. With nothing
    /// playing (or no fade) this is exactly `load`. The old track sends no more events.
    pub fn crossfade(&self, url: String, fade_ms: u64) -> u64 {
        let id = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.tx.send(Cmd::Crossfade { id, url, fade_ms });
        id
    }
    /// Equalizer gains (dB per band); `None` turns it off.
    pub fn set_eq(&self, gains: Option<Gains>) {
        let _ = self.tx.send(Cmd::Eq(gains));
    }
    /// Bass, speed, pitch and reverb (all neutral by default).
    pub fn set_effects(&self, params: EffectParams) {
        let _ = self.tx.send(Cmd::Effects(params));
    }
    pub fn play(&self) {
        let _ = self.tx.send(Cmd::Play);
    }
    pub fn pause(&self) {
        let _ = self.tx.send(Cmd::Pause);
    }
    pub fn seek(&self, ms: u64) {
        let _ = self.tx.send(Cmd::Seek(ms));
    }
    /// Sets the volume from a 0..=1 UI slider level (mapped through `dsp::volume_gain`).
    pub fn set_volume(&self, volume: f32) {
        let _ = self.tx.send(Cmd::Volume(volume));
    }
    /// Ends the engine: its thread exits, the sink closes and the events channel disconnects.
    /// Needed because the worker keeps its own sender, so dropping the handle alone never ends it.
    pub fn quit(&self) {
        let _ = self.tx.send(Cmd::Quit);
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

pub struct Engine;

impl Engine {
    /// Spawn the engine thread.
    pub fn start(sink_factory: SinkFactory) -> (EngineHandle, Receiver<PlayerEvent>) {
        let (tx, rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let own_tx = tx.clone();
        let latest = Arc::new(AtomicU64::new(0));
        let shared = latest.clone();
        // The sink is not Send, so the worker is built on its own thread.
        std::thread::Builder::new()
            .name("nk-audio".into())
            .spawn(move || {
                Worker {
                    rx,
                    tx: own_tx,
                    fade: None,
                    pending_seek: None,
                    eq: None,
                    eq_gains: None,
                    effects: None,
                    fx_params: EffectParams::default(),
                    events: ev_tx,
                    latest: shared,
                    sink_factory: Some(sink_factory),
                    sink: None,
                    track: None,
                    playing: false,
                    volume: 1.0,
                    pending: Vec::new(),
                    pending_off: 0,
                    last_position: None,
                }
                .run()
            })
            .expect("spawn audio thread");
        (EngineHandle { tx, latest }, ev_rx)
    }
}

struct Track {
    id: u64,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    duration_ms: Option<u64>,
    /// End time (ms) of the last decoded packet, in source time.
    decoded_ms: u64,
    /// After a seek, drop decoded packets that end before this timestamp.
    skip_until: Option<Timestamp>,
    resampler: Option<Resampler>,
    decode_errors: u32,
    draining: bool,
}

/// The outgoing side of a crossfade.
struct Fade {
    out: Track,
    /// Its decoded, device-format samples not yet mixed.
    pending: Vec<f32>,
    pending_off: usize,
    total_frames: u64,
    done_frames: u64,
    out_ended: bool,
}

struct Worker {
    rx: Receiver<Cmd>,
    /// For loader threads to hand their opened track back.
    tx: Sender<Cmd>,
    fade: Option<Fade>,
    /// A seek made while a crossfade's track was still opening; applied to that track.
    pending_seek: Option<u64>,
    eq: Option<Equalizer>,
    eq_gains: Option<Gains>,
    /// Made with the sink (it needs the device rate).
    effects: Option<Effects>,
    fx_params: EffectParams,
    events: Sender<PlayerEvent>,
    latest: Arc<AtomicU64>,
    sink_factory: Option<SinkFactory>,
    sink: Option<Box<dyn AudioSink>>,
    track: Option<Track>,
    playing: bool,
    volume: f32,
    pending: Vec<f32>,
    pending_off: usize,
    last_position: Option<Instant>,
}

impl Worker {
    fn run(mut self) {
        loop {
            let active = self.playing && self.track.is_some();
            let cmd = if active {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match self.rx.recv_timeout(IDLE_POLL) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            if let Some(cmd) = cmd {
                if matches!(cmd, Cmd::Quit) {
                    return;
                }
                self.handle(cmd);
                continue; // drain queued commands before doing audio work
            }
            if self.playing && self.track.is_some() {
                self.step();
            }
        }
    }

    fn emit(&self, e: PlayerEvent) {
        let _ = self.events.send(e);
    }

    fn current_id(&self) -> u64 {
        self.track.as_ref().map_or_else(|| self.latest.load(Ordering::SeqCst), |t| t.id)
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load { id, url } => self.load(id, &url),
            Cmd::Crossfade { id, url, fade_ms } => self.begin_crossfade(id, url, fade_ms),
            Cmd::Incoming { id, track, fade_ms } => self.incoming(id, track, fade_ms),
            Cmd::Eq(gains) => {
                self.eq_gains = gains;
                if let Some(eq) = self.eq.as_mut() {
                    eq.set_gains(gains);
                }
            }
            Cmd::Effects(p) => {
                self.fx_params = p;
                if let Some(fx) = self.effects.as_mut() {
                    fx.set(p);
                }
            }
            Cmd::Play => {
                self.playing = true;
                if let Some(s) = self.sink.as_mut() {
                    s.set_paused(false);
                }
                // While a crossfade's track is opening, the app already follows the new id.
                if self.track.is_some() {
                    self.emit(PlayerEvent::Playing { id: self.latest.load(Ordering::SeqCst) });
                }
            }
            Cmd::Pause => {
                self.playing = false;
                if let Some(s) = self.sink.as_mut() {
                    s.set_paused(true);
                }
                self.emit(PlayerEvent::Paused { id: self.latest.load(Ordering::SeqCst) });
            }
            Cmd::Seek(ms) => self.seek(ms),
            Cmd::Volume(v) => {
                self.volume = volume_gain(v);
                if let Some(s) = self.sink.as_mut() {
                    s.set_volume(self.volume);
                }
            }
            Cmd::Quit => {} // handled in `run`
            Cmd::Stop => {
                self.track = None;
                self.fade = None;
                self.pending_seek = None;
                self.playing = false;
                self.reset_output();
            }
        }
    }

    fn reset_output(&mut self) {
        self.pending.clear();
        self.pending_off = 0;
        if let Some(fx) = self.effects.as_mut() {
            fx.reset();
        }
        if let Some(s) = self.sink.as_mut() {
            s.clear();
        }
    }

    fn is_stale(&self, id: u64) -> bool {
        id != self.latest.load(Ordering::SeqCst)
    }

    fn load(&mut self, id: u64, url: &str) {
        if self.is_stale(id) {
            return; // superseded before we got to it
        }
        self.track = None;
        self.fade = None;
        self.pending_seek = None;
        self.reset_output();
        self.last_position = None;
        self.emit(PlayerEvent::Loading { id });

        if self.sink.is_none() {
            if let Some(factory) = self.sink_factory.take() {
                match factory() {
                    Ok(mut s) => {
                        s.set_volume(self.volume);
                        self.sink = Some(s);
                    }
                    Err(e) => return self.emit(PlayerEvent::Error { id, message: e }),
                }
            }
        }
        let Some(sink) = self.sink.as_ref() else {
            return self.emit(PlayerEvent::Error { id, message: "no audio output".into() });
        };
        let (out_rate, out_ch) = (sink.sample_rate(), sink.channels() as usize);
        if self.eq.is_none() {
            let mut eq = Equalizer::new(out_rate, out_ch);
            eq.set_gains(self.eq_gains);
            self.eq = Some(eq);
        }
        if self.effects.is_none() {
            let mut fx = Effects::new(out_rate, out_ch);
            fx.set(self.fx_params);
            self.effects = Some(fx);
        }

        let source = match HttpSource::open(url) {
            Ok(s) => s,
            Err(e) => {
                if !self.is_stale(id) {
                    self.emit(PlayerEvent::Error { id, message: e });
                }
                return;
            }
        };
        if self.is_stale(id) {
            return;
        }
        match open_track(id, source, url, out_rate, out_ch) {
            Ok(t) => {
                self.track = Some(t);
                if self.playing {
                    self.emit(PlayerEvent::Playing { id });
                }
            }
            Err(message) => self.emit(PlayerEvent::Error { id, message }),
        }
    }

    fn begin_crossfade(&mut self, id: u64, url: String, fade_ms: u64) {
        if self.is_stale(id) {
            return;
        }
        let Some(sink) = self.sink.as_ref().filter(|_| self.playing && self.track.is_some() && fade_ms > 0) else {
            return self.load(id, &url);
        };
        let (out_rate, out_ch) = (sink.sample_rate(), sink.channels() as usize);
        self.pending_seek = None;
        self.emit(PlayerEvent::Loading { id });
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new().name("nk-audio-next".into()).spawn(move || {
            let track = HttpSource::open(&url).and_then(|src| open_track(id, src, &url, out_rate, out_ch));
            let _ = tx.send(Cmd::Incoming { id, track, fade_ms });
        });
        if let Err(e) = spawned {
            self.emit(PlayerEvent::Error { id, message: e.to_string() });
        }
    }

    fn incoming(&mut self, id: u64, track: Result<Track, String>, fade_ms: u64) {
        if self.is_stale(id) {
            return;
        }
        let track = match track {
            Ok(t) => t,
            Err(message) => return self.emit(PlayerEvent::Error { id, message }),
        };
        let rate = self.sink.as_ref().map_or(44_100, |s| s.sample_rate()) as u64;
        let seek = self.pending_seek.take();
        // The old track may have ended (or the user paused or sought) while this one was opening.
        self.fade = match self.track.take() {
            Some(out) if self.playing && !out.draining && seek.is_none() => Some(Fade {
                out,
                pending: Vec::new(),
                pending_off: 0,
                total_frames: fade_ms * rate / 1000,
                done_frames: 0,
                out_ended: false,
            }),
            _ => None,
        };
        self.track = Some(track);
        self.last_position = None;
        if let Some(ms) = seek {
            self.reset_output();
            self.seek(ms);
        }
        if self.playing {
            self.emit(PlayerEvent::Playing { id });
        }
    }

    fn seek(&mut self, ms: u64) {
        self.fade = None;
        // The user is seeking in the song a crossfade is still opening, not in the old one.
        if self.track.as_ref().is_some_and(|t| t.id != self.latest.load(Ordering::SeqCst)) {
            self.pending_seek = Some(ms);
            return;
        }
        let Some(t) = self.track.as_mut() else { return };
        let to = SeekTo::Time { time: Time::from_millis_u64(ms), track_id: Some(t.track_id) };
        match t.format.seek(SeekMode::Accurate, to) {
            Ok(seeked) => {
                t.decoder.reset();
                t.skip_until = Some(seeked.required_ts);
                t.decoded_ms = ms;
                t.draining = false;
                self.reset_output();
                self.last_position = None;
            }
            // Not fatal: out-of-range targets (catalog duration longer than the stream) and backward
            // seeks on servers without Range just keep playing; re-sync the UI's slider.
            Err(_) => self.maybe_position(true),
        }
    }

    /// One unit of work: push pending samples, finish draining, or decode the next packet.
    fn step(&mut self) {
        if self.pending_off < self.pending.len() {
            let Some(sink) = self.sink.as_mut() else { return };
            let n = sink.write(&self.pending[self.pending_off..]);
            self.pending_off += n;
            if n == 0 {
                std::thread::sleep(FULL_SLEEP);
            }
            self.maybe_position(false);
            return;
        }
        let Some(t) = self.track.as_mut() else { return };
        if t.draining {
            let buffered = self.sink.as_ref().map_or(0, |s| s.buffered_frames());
            if buffered == 0 {
                let id = t.id;
                self.maybe_position(true);
                self.track = None;
                // A superseded track (a crossfade still opening) ends silently.
                if !self.is_stale(id) {
                    self.emit(PlayerEvent::Ended { id });
                }
            } else {
                std::thread::sleep(FULL_SLEEP * 2);
                self.maybe_position(false);
            }
            return;
        }
        match t.next_samples() {
            Ok(Some((data, channels))) => {
                let out_ch = self.sink.as_ref().map_or(2, |s| s.channels() as usize);
                let remixed = remix(&data, channels, out_ch);
                let mut out = Vec::with_capacity(remixed.len() + 64);
                match t.resampler.as_mut() {
                    Some(r) => r.process(&remixed, &mut out),
                    None => out = remixed,
                }
                if let Some(f) = self.fade.as_mut() {
                    if mix_fade(f, &mut out, out_ch) {
                        self.fade = None;
                    }
                }
                if let Some(fx) = self.effects.as_mut() {
                    let mut shaped = Vec::with_capacity(out.len());
                    fx.process(&out, &mut shaped);
                    out = shaped;
                }
                self.finish_out(out);
            }
            Ok(None) => {
                t.draining = true;
                self.fade = None;
                // The time-stretch still holds the song's last few milliseconds.
                let mut tail = Vec::new();
                if let Some(fx) = self.effects.as_mut() {
                    fx.flush(&mut tail);
                }
                if !tail.is_empty() {
                    self.finish_out(tail);
                }
            }
            Err(message) => {
                let id = t.id;
                self.track = None;
                self.fade = None;
                self.reset_output();
                if !self.is_stale(id) {
                    self.emit(PlayerEvent::Error { id, message });
                }
            }
        }
    }

    /// EQ and volume (when the sink doesn't apply gain itself), then queue `out` for the sink.
    fn finish_out(&mut self, mut out: Vec<f32>) {
        if let Some(eq) = self.eq.as_mut() {
            eq.process(&mut out);
        }
        let sink_handles_volume = self.sink.as_ref().is_some_and(|s| s.handles_volume());
        if !sink_handles_volume && self.volume < 1.0 {
            out.iter_mut().for_each(|s| *s *= self.volume);
        }
        self.pending = out;
        self.pending_off = 0;
        self.maybe_position(false);
    }

    fn maybe_position(&mut self, force: bool) {
        let due = force || self.last_position.is_none_or(|t| t.elapsed() >= POSITION_EVERY);
        let Some(t) = self.track.as_ref() else { return };
        if !due {
            return;
        }
        let (rate, channels, buffered) = self.sink.as_ref().map_or((1, 1, 0), |s| {
            (s.sample_rate().max(1) as u64, s.channels().max(1) as u64, s.buffered_frames() as u64)
        });
        let unplayed = (self.pending.len() - self.pending_off) as u64 / channels;
        // Output not yet heard covers `tempo` times as much of the song.
        let tempo = self.effects.as_ref().map_or(1.0, |fx| fx.params().tempo());
        let behind_ms = ((buffered + unplayed) as f64 * 1000.0 / rate as f64 * tempo) as u64;
        let ms = t.decoded_ms.saturating_sub(behind_ms);
        self.last_position = Some(Instant::now());
        self.emit(PlayerEvent::Position { id: t.id, ms, duration_ms: t.duration_ms });
    }
}

/// Mix the fading-out track under `incoming` (device-format samples of the new track), in
/// place. Returns true once the fade is complete.
fn mix_fade(f: &mut Fade, incoming: &mut [f32], out_ch: usize) -> bool {
    let need = incoming.len();
    while f.pending.len() - f.pending_off < need && !f.out_ended {
        match f.out.next_samples() {
            Ok(Some((data, channels))) => {
                let remixed = remix(&data, channels, out_ch);
                let mut converted = Vec::with_capacity(remixed.len() + 64);
                match f.out.resampler.as_mut() {
                    Some(r) => r.process(&remixed, &mut converted),
                    None => converted = remixed,
                }
                f.pending.drain(..f.pending_off);
                f.pending_off = 0;
                f.pending.extend_from_slice(&converted);
            }
            // Ended or broke: the rest of the fade is silence on that side.
            _ => f.out_ended = true,
        }
    }
    let ch = out_ch.max(1);
    let available = &f.pending[f.pending_off..];
    for (i, frame) in incoming.chunks_exact_mut(ch).enumerate() {
        let (g_out, g_in) = crossfade_gains(f.done_frames + i as u64, f.total_frames);
        for (c, s) in frame.iter_mut().enumerate() {
            let old = available.get(i * ch + c).copied().unwrap_or(0.0);
            *s = *s * g_in + old * g_out;
        }
    }
    f.pending_off = (f.pending_off + need).min(f.pending.len());
    f.done_frames += (need / ch) as u64;
    f.done_frames >= f.total_frames
}

fn open_track(id: u64, mut source: HttpSource, url: &str, out_rate: u32, out_ch: usize) -> Result<Track, String> {
    // A big ID3 tag (embedded cover art) would outlast the probe's 1 MB scan.
    source.skip_id3v2().map_err(|e| format!("couldn't read the audio: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(ext) = path.rsplit('.').next().filter(|e| e.len() <= 4) {
        hint.with_extension(ext);
    }
    let format = symphonia::default::get_probe()
        .probe(&hint, mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("unsupported audio: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio track")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("missing codec parameters")?;
    let decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;
    let time_base = track.time_base;
    let duration_ms = match (time_base, track.num_frames) {
        (Some(tb), Some(n)) => tb.calc_time(Timestamp::new(n as i64)).map(|t| t.as_millis().max(0) as u64),
        _ => None,
    };
    let resampler = params.sample_rate.map(|r| Resampler::new(r, out_rate, out_ch));
    let track_id = track.id;
    Ok(Track {
        id,
        format,
        decoder,
        track_id,
        time_base,
        duration_ms,
        decoded_ms: 0,
        skip_until: None,
        resampler,
        decode_errors: 0,
        draining: false,
    })
}

impl Track {
    fn ms_of(&self, ts: Timestamp) -> Option<u64> {
        self.time_base?.calc_time(ts).map(|t| t.as_millis().max(0) as u64)
    }

    /// Decode the next packet of our track into interleaved f32. `Ok(None)` = end of stream.
    fn next_samples(&mut self) -> Result<Option<(Vec<f32>, usize)>, String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(SymError::ResetRequired) => return Ok(None),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(e) => return Err(format!("stream error: {e}")),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let end_ts = Timestamp::new(packet.pts.get().saturating_add(packet.dur.get() as i64));
            if let Some(until) = self.skip_until {
                if end_ts <= until {
                    continue;
                }
                self.skip_until = None;
            }
            let end_ms = self.ms_of(end_ts);
            match self.decoder.decode(&packet) {
                Ok(buf) => {
                    self.decode_errors = 0;
                    if let Some(ms) = end_ms {
                        self.decoded_ms = ms;
                    }
                    let channels = buf.spec().channels().count();
                    let mut data = vec![0.0f32; buf.samples_interleaved()];
                    buf.copy_to_slice_interleaved(&mut data);
                    return Ok(Some((data, channels)));
                }
                Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => {
                    self.decode_errors += 1;
                    if self.decode_errors > MAX_DECODE_ERRORS {
                        return Err("too many decode errors".into());
                    }
                }
                Err(e) => return Err(format!("decode error: {e}")),
            }
        }
    }
}
