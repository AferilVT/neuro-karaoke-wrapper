mod common;
use common::serve;
use nk_audio::engine::{Engine, PlayerEvent};
use nk_audio::sink::{AudioSink, NullSink};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn engine() -> (nk_audio::engine::EngineHandle, Receiver<PlayerEvent>, Arc<AtomicU64>) {
    let frames = Arc::new(AtomicU64::new(0));
    let f = frames.clone();
    let (h, rx) = Engine::start(Box::new(move || Ok(Box::new(NullSink::new(44_100, 2, f)) as Box<dyn AudioSink>)));
    (h, rx, frames)
}

fn collect_until(rx: &Receiver<PlayerEvent>, secs: u64, stop: impl Fn(&PlayerEvent) -> bool) -> Vec<PlayerEvent> {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut out = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) { Ok(e) => { let done = stop(&e); out.push(e); if done { break; } } Err(_) => break }
    }
    out
}

#[test] fn plays_fixture_to_end() {
    let (h, rx, frames) = engine();
    let id = h.load(format!("{}/fixture.mp3", serve())); h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(ev.first(), Some(PlayerEvent::Loading { id: i }) if *i == id), "{ev:?}");
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Playing { id: i } if *i == id)));
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Position { id: i, .. } if *i == id)));
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id: i }) if *i == id), "{ev:?}");
    let n = frames.load(Ordering::SeqCst) as f64;
    assert!((n - 44_100.0).abs() / 44_100.0 < 0.05, "frames {n}"); }

#[test] fn bad_bytes_emit_error() {
    let (h, rx, _) = engine();
    let id = h.load(format!("{}/zeros.mp3", serve())); h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Error { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Error { id: i, .. }) if *i == id), "{ev:?}"); }

#[test] fn missing_url_emits_error() {
    let (h, rx, _) = engine();
    let id = h.load(format!("{}/missing", serve()));
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Error { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Error { id: i, .. }) if *i == id), "{ev:?}"); }

#[test] fn stale_load_events_are_dropped() {
    let (h, rx, _) = engine();
    let base = serve();
    let id_a = h.load(format!("{base}/slow.mp3"));
    let id_b = h.load(format!("{base}/fixture.mp3")); h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { id } if *id == id_b));
    let first_b = ev.iter().position(|e| e.id() == id_b).expect("b events");
    assert!(ev[first_b..].iter().all(|e| e.id() != id_a), "{ev:?}");
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id }) if *id == id_b), "{ev:?}"); }

#[test] fn seek_moves_position() {
    let (h, rx, _) = engine();
    let id = h.load(format!("{}/fixture.mp3", serve()));
    h.seek(500); h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Position { id: i, ms, .. }) if *i == id && *ms >= 450), "{ev:?}"); }

#[test] fn pause_stops_progress() {
    let (h, rx, frames) = engine();
    h.load(format!("{}/slow.mp3", serve())); h.pause();
    collect_until(&rx, 3, |e| matches!(e, PlayerEvent::Paused { .. }));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(frames.load(Ordering::SeqCst), 0); }

// A failed seek (past the real end, or backwards on a server without Range) must not kill the track.
#[test] fn failed_seek_keeps_playing() {
    let (h, rx, _) = engine();
    let id = h.load(format!("{}/fixture.mp3", serve()));
    h.seek(60_000); h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. } | PlayerEvent::Error { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id: i }) if *i == id), "{ev:?}"); }

// ---- crossfade and EQ (Plan 6) ---------------------------------------------------------------

use std::sync::atomic::AtomicU32;

/// Accepts audio at 4x real time (so tracks overlap like they would on a device), counts frames
/// and records the peak absolute sample.
struct PacedSink {
    start: Instant,
    written: u64,
    frames: Arc<AtomicU64>,
    peak: Arc<AtomicU32>,
}

impl AudioSink for PacedSink {
    fn sample_rate(&self) -> u32 { 44_100 }
    fn channels(&self) -> u16 { 2 }
    fn write(&mut self, interleaved: &[f32]) -> usize {
        let allowed = (self.start.elapsed().as_secs_f64() * 44_100.0 * 4.0) as u64;
        let room = allowed.saturating_sub(self.written) as usize * 2;
        let n = room.min(interleaved.len()) / 2 * 2;
        for s in &interleaved[..n] {
            self.peak.fetch_max(s.abs().to_bits(), Ordering::SeqCst);
        }
        self.written += n as u64 / 2;
        self.frames.fetch_add(n as u64 / 2, Ordering::SeqCst);
        n
    }
}

fn paced() -> (nk_audio::engine::EngineHandle, Receiver<PlayerEvent>, Arc<AtomicU64>, Arc<AtomicU32>) {
    let frames = Arc::new(AtomicU64::new(0));
    let peak = Arc::new(AtomicU32::new(0));
    let (f, p) = (frames.clone(), peak.clone());
    let (h, rx) = Engine::start(Box::new(move || {
        Ok(Box::new(PacedSink { start: Instant::now(), written: 0, frames: f, peak: p }) as Box<dyn AudioSink>)
    }));
    (h, rx, frames, peak)
}

#[test] fn crossfade_switches_to_new_id() {
    let (h, rx, frames, _) = paced();
    let base = serve();
    let old = h.load(format!("{base}/fixture.mp3")); h.play();
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == old));
    let new = h.crossfade(format!("{base}/fixture.mp3"), 400);
    assert_ne!(new, old);
    let ev = collect_until(&rx, 8, |e| matches!(e, PlayerEvent::Ended { id } if *id == new));
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Playing { id } if *id == new)), "{ev:?}");
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Position { id, .. } if *id == new)), "{ev:?}");
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id }) if *id == new), "{ev:?}");
    assert!(!ev.iter().any(|e| matches!(e, PlayerEvent::Ended { id } if *id == old)), "{ev:?}");
    let n = frames.load(Ordering::SeqCst);
    assert!(n < 2 * 44_100 - 11_025, "no overlap: {n} frames"); }

#[test] fn crossfade_with_nothing_playing_is_a_plain_load() {
    let (h, rx, _, _) = paced();
    let id = h.crossfade(format!("{}/fixture.mp3", serve()), 400);
    let first = collect_until(&rx, 3, |_| true);
    assert!(matches!(first.first(), Some(PlayerEvent::Loading { id: i }) if *i == id), "{first:?}");
    h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id: i }) if *i == id), "{ev:?}"); }

#[test] fn crossfade_failure_reports_error_for_new_id() {
    let (h, rx, _, _) = paced();
    let base = serve();
    let old = h.load(format!("{base}/fixture.mp3")); h.play();
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == old));
    let new = h.crossfade(format!("{base}/missing.mp3"), 400);
    let ev = collect_until(&rx, 3, |e| matches!(e, PlayerEvent::Error { id, .. } if *id == new));
    assert!(matches!(ev.last(), Some(PlayerEvent::Error { id, .. }) if *id == new), "{ev:?}"); }

#[test] fn seek_during_crossfade_drops_old_track() {
    let (h, rx, frames, _) = paced();
    let base = serve();
    let old = h.load(format!("{base}/fixture.mp3")); h.play();
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == old));
    let new = h.crossfade(format!("{base}/fixture.mp3"), 800);
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Playing { id } if *id == new));
    h.seek(100);
    let after = frames.load(Ordering::SeqCst);
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { id } if *id == new));
    let pos = ev.iter().find_map(|e| match e { PlayerEvent::Position { id, ms, .. } if *id == new => Some(*ms), _ => None });
    assert!(pos.is_some_and(|ms| ms.abs_diff(100) <= 300), "{ev:?}");
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id }) if *id == new), "{ev:?}");
    let played = (frames.load(Ordering::SeqCst) - after) as f64 / 44_100.0;
    assert!((played - 0.9).abs() <= 0.15, "played {played:.3} s after seek"); }

#[test] fn eq_cut_lowers_level() {
    let run = |eq: Option<[f32; 10]>| {
        let (h, rx, _, peak) = paced();
        h.set_eq(eq);
        h.load(format!("{}/fixture.mp3", serve())); h.play();
        collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. }));
        f32::from_bits(peak.load(Ordering::SeqCst))
    };
    let plain = run(None);
    let cut = run(Some([-12.0; 10]));
    assert!(plain > 0.05, "plain peak {plain}");
    assert!(cut < 0.5 * plain, "cut {cut} vs plain {plain}"); }

// The next track is still opening (slow.mp3 answers after 500 ms): the UI already follows the
// new id, so pause/play/seek must speak for it.
#[test] fn pause_while_next_opens_reports_new_id() {
    let (h, rx, frames, _) = paced();
    let base = serve();
    let old = h.load(format!("{base}/fixture.mp3")); h.play();
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == old));
    let new = h.crossfade(format!("{base}/slow.mp3"), 400);
    h.pause();
    let ev = collect_until(&rx, 3, |e| matches!(e, PlayerEvent::Paused { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Paused { id }) if *id == new), "{ev:?}");
    std::thread::sleep(Duration::from_millis(900));
    let before = frames.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(frames.load(Ordering::SeqCst), before, "silent while paused");
    h.play();
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { id } if *id == new));
    assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Playing { id } if *id == new)), "{ev:?}");
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id }) if *id == new), "{ev:?}"); }

#[test] fn seek_while_next_opens_applies_to_new_track() {
    let (h, rx, _, _) = paced();
    let base = serve();
    let old = h.load(format!("{base}/fixture.mp3")); h.play();
    collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == old));
    let new = h.crossfade(format!("{base}/slow.mp3"), 400);
    h.seek(600);
    let ev = collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Position { id, .. } if *id == new));
    assert!(matches!(ev.last(), Some(PlayerEvent::Position { ms, .. }) if *ms >= 450), "{ev:?}"); }

#[test] fn half_speed_plays_twice_as_long() {
    let (h, rx, frames) = engine();
    h.set_effects(nk_audio::effects::EffectParams { speed: 0.5, ..Default::default() });
    let id = h.load(format!("{}/fixture.mp3", serve())); h.play();
    let ev = collect_until(&rx, 8, |e| matches!(e, PlayerEvent::Ended { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id: i }) if *i == id), "{ev:?}");
    let n = frames.load(Ordering::SeqCst) as f64;
    assert!((n - 88_200.0).abs() / 88_200.0 < 0.05, "frames {n}");
    // Positions stay in source time (the song is 1 s long whatever the speed).
    let last = ev.iter().rev().find_map(|e| match e { PlayerEvent::Position { ms, .. } => Some(*ms), _ => None }).unwrap();
    assert!((900..=1100).contains(&last), "last position {last}"); }

#[test] fn quit_ends_the_engine_thread() {
    let (h, rx, _) = engine();
    h.quit();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            _ if Instant::now() > deadline => panic!("engine still running after quit"),
            _ => {}
        }
    }
}

#[test] fn plays_a_song_behind_a_big_id3_tag() {
    let (h, rx, frames) = engine();
    let id = h.load(format!("{}/tagged.mp3", serve())); h.play();
    let ev = collect_until(&rx, 10, |e| matches!(e, PlayerEvent::Ended { .. } | PlayerEvent::Error { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Ended { id: i }) if *i == id), "{ev:?}");
    let n = frames.load(Ordering::SeqCst) as f64;
    assert!((n - 44_100.0).abs() / 44_100.0 < 0.05, "frames {n}"); }

#[test] fn seeks_inside_a_song_behind_a_big_id3_tag() {
    let (h, rx, _) = engine();
    let id = h.load(format!("{}/tagged.mp3", serve()));
    h.seek(500); h.play();
    let ev = collect_until(&rx, 10, |e| matches!(e, PlayerEvent::Position { .. } | PlayerEvent::Error { .. }));
    assert!(matches!(ev.last(), Some(PlayerEvent::Position { id: i, ms, .. }) if *i == id && *ms >= 450), "{ev:?}"); }

#[test] fn volume_scales_samples_with_exponential_taper() {
    let run = |slider: f32| {
        let (h, rx, _, peak) = paced();
        h.set_volume(slider);
        h.load(format!("{}/fixture.mp3", serve())); h.play();
        collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. }));
        f32::from_bits(peak.load(Ordering::SeqCst))
    };
    let full = run(1.0);
    let half = run(0.5);
    assert!(full > 0.05, "full peak {full}");
    let expected = nk_audio::dsp::volume_gain(0.5);
    let ratio = half / full;
    assert!((ratio - expected).abs() < 0.01, "ratio {ratio} vs expected {expected}");
}

#[test] fn sink_volume_delegation_leaves_samples_unscaled() {
    struct GainSink {
        peak: Arc<AtomicU32>,
        gain: Arc<AtomicU32>,
    }
    impl AudioSink for GainSink {
        fn sample_rate(&self) -> u32 { 44_100 }
        fn channels(&self) -> u16 { 2 }
        fn write(&mut self, interleaved: &[f32]) -> usize {
            for s in interleaved {
                self.peak.fetch_max(s.abs().to_bits(), Ordering::SeqCst);
            }
            interleaved.len()
        }
        fn handles_volume(&self) -> bool { true }
        fn set_volume(&mut self, gain: f32) {
            self.gain.store(gain.to_bits(), Ordering::SeqCst);
        }
    }
    let run = |slider: f32| {
        let peak = Arc::new(AtomicU32::new(0));
        let gain = Arc::new(AtomicU32::new(f32::NAN.to_bits()));
        let (p, g) = (peak.clone(), gain.clone());
        let (h, rx) = Engine::start(Box::new(move || Ok(Box::new(GainSink { peak: p, gain: g }) as Box<dyn AudioSink>)));
        h.set_volume(slider);
        h.load(format!("{}/fixture.mp3", serve())); h.play();
        collect_until(&rx, 5, |e| matches!(e, PlayerEvent::Ended { .. }));
        (f32::from_bits(peak.load(Ordering::SeqCst)), f32::from_bits(gain.load(Ordering::SeqCst)))
    };
    let (full_peak, full_gain) = run(1.0);
    let (half_peak, half_gain) = run(0.5);
    assert!((full_gain - 1.0).abs() < 1e-6, "full gain {full_gain}");
    assert!((half_gain - nk_audio::dsp::volume_gain(0.5)).abs() < 1e-6, "half gain {half_gain}");
    assert!((full_peak - half_peak).abs() < 1e-4, "delegated sink should receive unscaled samples: {full_peak} vs {half_peak}");
}
