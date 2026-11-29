//! Wires the OS media controls (media keys, the volume flyout) to the App.

use crate::app::{post, with_app, App};
use nk_app::media::{now_playing, MediaCommand};
use nk_app::platform::media_controls::MediaControls;
use nk_core::models::Song;

/// The native window appears once the event loop runs; try this often before giving up.
const ATTACH_TRIES: u32 = 20;
const ATTACH_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// Attaches once the window has a native handle (call after `show`).
pub fn install() {
    try_attach(ATTACH_TRIES);
}

fn try_attach(tries_left: u32) {
    slint::Timer::single_shot(ATTACH_EVERY, move || {
        let mut done = true;
        with_app(|a| done = a.attach_media(tries_left == 1));
        if !done {
            try_attach(tries_left - 1);
        }
    });
}

impl App {
    /// True when done (attached, or failed for good).
    fn attach_media(&mut self, last_try: bool) -> bool {
        let hwnd = self.ui().and_then(|w| native_handle(&w));
        if cfg!(windows) && hwnd.is_none() {
            if last_try {
                eprintln!("media controls unavailable: no native window handle");
            }
            return last_try;
        }
        match MediaControls::attach(hwnd, |c| post(move |a| a.on_media_command(c))) {
            Ok(m) => {
                self.media = Some(m);
                // Something may already be playing (a link launch races the first frame).
                let song = match () {
                    _ if !self.has_track => None,
                    _ if self.state.is_radio() => Some(self.radio_song()),
                    _ if self.state.is_room() => self.listen_current_song(),
                    _ => self.state.queue.current().cloned(),
                };
                if song.is_some() {
                    self.media_metadata(song.as_ref());
                }
                self.media_playback();
            }
            Err(e) => eprintln!("media controls unavailable: {e}"),
        }
        true
    }

    fn on_media_command(&mut self, command: MediaCommand) {
        match command {
            MediaCommand::Toggle => self.play_pause(),
            MediaCommand::Play if !self.playing => self.play_pause(),
            MediaCommand::Pause if self.playing => self.play_pause(),
            MediaCommand::Play | MediaCommand::Pause => {}
            MediaCommand::Next => self.next(),
            MediaCommand::Previous => self.previous(),
            MediaCommand::Stop if self.state.is_radio() => self.radio_stop(),
            MediaCommand::Stop if self.state.is_room() => self.listen_leave_ask(),
            MediaCommand::Stop if self.playing => self.play_pause(),
            MediaCommand::Stop => {}
        }
    }

    /// The song now in the player bar (None: nothing loaded).
    pub(crate) fn media_metadata(&mut self, song: Option<&Song>) {
        let external = self.state.is_external();
        self.np = song.map(|s| now_playing(s, external));
        self.discord_refresh();
        let Some(m) = self.media.as_mut() else { return };
        match &self.np {
            Some(np) => m.set_metadata(np),
            None => m.set_stopped(),
        }
    }

    /// Playing / paused / stopped, with the position when it means something.
    pub(crate) fn media_playback(&mut self) {
        self.discord_refresh();
        let (playing, has_track, external, pos) =
            (self.playing, self.has_track, self.state.is_external(), self.position_ms.max(0) as u64);
        let Some(m) = self.media.as_mut() else { return };
        if !has_track && !playing {
            m.set_stopped();
        } else {
            m.set_playback(playing, (!external).then_some(pos));
        }
    }
}

#[cfg(windows)]
fn native_handle(w: &crate::AppWindow) -> Option<isize> {
    use slint::ComponentHandle;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = w.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
fn native_handle(_: &crate::AppWindow) -> Option<isize> {
    None
}
