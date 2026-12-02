use nk_core::models::Song;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub enum OsMediaCmd {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

pub struct OsMedia {
    inner: souvlaki::MediaControls,
}

impl OsMedia {
    pub fn attach(window: &gpui::Window, tx: Sender<OsMediaCmd>) -> Result<Self, String> {
        let hwnd = extract_hwnd(window);
        if cfg!(windows) && hwnd.is_none() {
            return Err("no Win32 HWND".into());
        }
        let config = souvlaki::PlatformConfig {
            display_name: "NeuroKaraoke",
            dbus_name: "neurokaraoke",
            hwnd: hwnd.map(|h| h as *mut std::ffi::c_void),
        };
        let mut inner = souvlaki::MediaControls::new(config).map_err(|e| e.to_string())?;
        inner
            .attach(move |ev| {
                use souvlaki::MediaControlEvent as E;
                let cmd = match ev {
                    E::Play => OsMediaCmd::Play,
                    E::Pause => OsMediaCmd::Pause,
                    E::Toggle => OsMediaCmd::Toggle,
                    E::Next => OsMediaCmd::Next,
                    E::Previous => OsMediaCmd::Previous,
                    E::Stop => OsMediaCmd::Stop,
                    _ => return,
                };
                let _ = tx.send(cmd);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { inner })
    }

    pub fn set_song(&mut self, song: Option<&Song>) {
        match song {
            Some(s) => {
                let artist = if !s.cover_artists.is_empty() && !s.artist.is_empty() {
                    format!("{} ({})", s.artist, s.cover_artists)
                } else if !s.artist.is_empty() {
                    s.artist.clone()
                } else {
                    s.cover_artists.clone()
                };
                let meta = souvlaki::MediaMetadata {
                    title: Some(&s.title),
                    artist: Some(&artist),
                    album: Some("NeuroKaraoke"),
                    cover_url: s.cover_url.as_deref(),
                    duration: (s.duration_ms > 0).then(|| Duration::from_millis(s.duration_ms)),
                };
                let _ = self.inner.set_metadata(meta);
            }
            None => {
                let _ = self.inner.set_playback(souvlaki::MediaPlayback::Stopped);
            }
        }
    }

    pub fn set_playback(&mut self, playing: bool, pos_ms: Option<u64>) {
        let progress = pos_ms.map(|ms| souvlaki::MediaPosition(Duration::from_millis(ms)));
        let state = if playing {
            souvlaki::MediaPlayback::Playing { progress }
        } else {
            souvlaki::MediaPlayback::Paused { progress }
        };
        let _ = self.inner.set_playback(state);
    }
}

fn extract_hwnd(window: &gpui::Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}
