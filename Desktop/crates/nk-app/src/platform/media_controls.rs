//! OS media controls via souvlaki: SMTC (media keys, volume flyout) on Windows, the Now Playing
//! widget on macOS, MPRIS on Linux. Elsewhere `attach` fails and the app runs without them.

use crate::media::{MediaCommand, NowPlaying};

pub struct MediaControls {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    inner: souvlaki::MediaControls,
}

const ALBUM: &str = "NeuroKaraoke";

impl MediaControls {
    /// Registers with the OS; Windows needs `hwnd` (the Win32 window handle), others ignore it.
    /// `on_command` runs on an OS thread; post to the UI thread from it.
    pub fn attach(hwnd: Option<isize>, on_command: impl Fn(MediaCommand) + Send + 'static) -> Result<Self, String> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            use souvlaki::{MediaControlEvent as E, PlatformConfig};
            if cfg!(windows) && hwnd.is_none_or(|h| h == 0) {
                return Err("no window handle".into());
            }
            let config = PlatformConfig {
                display_name: ALBUM,
                dbus_name: "neurokaraoke",
                hwnd: hwnd.map(|h| h as *mut std::ffi::c_void),
            };
            let mut inner = souvlaki::MediaControls::new(config).map_err(|e| e.to_string())?;
            inner
                .attach(move |event| {
                    let command = match event {
                        E::Play => MediaCommand::Play,
                        E::Pause => MediaCommand::Pause,
                        E::Toggle => MediaCommand::Toggle,
                        E::Next => MediaCommand::Next,
                        E::Previous => MediaCommand::Previous,
                        E::Stop => MediaCommand::Stop,
                        // Seeking from the flyout is not supported in v1.
                        _ => return,
                    };
                    on_command(command);
                })
                .map_err(|e| e.to_string())?;
            Ok(Self { inner })
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (hwnd, on_command);
            Err("media controls are only implemented on Windows".into())
        }
    }

    pub fn set_metadata(&mut self, np: &NowPlaying) {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            let meta = souvlaki::MediaMetadata {
                title: Some(&np.title),
                artist: Some(&np.artist),
                album: Some(ALBUM),
                // Windows and MPRIS clients fetch the cover themselves.
                cover_url: np.cover_url.as_deref(),
                duration: np.duration_ms.map(std::time::Duration::from_millis),
            };
            if let Err(e) = self.inner.set_metadata(meta) {
                eprintln!("media controls: metadata not updated: {e}");
            }
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let _ = np;
    }

    pub fn set_playback(&mut self, playing: bool, position_ms: Option<u64>) {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            use souvlaki::{MediaPlayback, MediaPosition};
            let progress = position_ms.map(|ms| MediaPosition(std::time::Duration::from_millis(ms)));
            let state =
                if playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } };
            if let Err(e) = self.inner.set_playback(state) {
                eprintln!("media controls: state not updated: {e}");
            }
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let _ = (playing, position_ms);
    }

    pub fn set_stopped(&mut self) {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        if let Err(e) = self.inner.set_playback(souvlaki::MediaPlayback::Stopped) {
            eprintln!("media controls: state not updated: {e}");
        }
    }
}
