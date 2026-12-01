//! Manual check: `cargo run -p nk-audio --example play --release -- <url> [seconds]`
//! Plays through the real output device and prints events.
use nk_audio::engine::{Engine, PlayerEvent};
use nk_audio::sink::{AudioSink, CpalSink};
use std::time::{Duration, Instant};

fn main() {
    let url = std::env::args().nth(1).expect("usage: play <url> [seconds]");
    let secs: u64 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(8);
    let (h, rx) = Engine::start(Box::new(|| CpalSink::open().map(|s| Box::new(s) as Box<dyn AudioSink>)));
    let started = Instant::now();
    h.set_volume_nonlinear(0.3);
    h.load(url);
    h.play();
    let end = Instant::now() + Duration::from_secs(secs);
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(e) => {
                println!("{:>6} ms  {e:?}", started.elapsed().as_millis());
                if matches!(e, PlayerEvent::Ended { .. } | PlayerEvent::Error { .. }) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}
