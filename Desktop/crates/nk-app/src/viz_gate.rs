//! When the Now Playing visualizer does work (a 30 fps timer and an FFT per tick).

/// Switched on, Now Playing on screen, and something playing.
pub fn runs(on: bool, shown: bool, playing: bool) -> bool {
    on && shown && playing
}
