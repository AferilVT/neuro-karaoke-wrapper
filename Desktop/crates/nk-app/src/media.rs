//! What the app tells the OS (tray tooltip and menu, the media flyout), as plain data.

use nk_core::models::Song;

const APP_NAME: &str = "NeuroKaraoke";
/// Windows tray tooltips hold 128 UTF-16 units including the NUL; stay under it in chars.
const TOOLTIP_MAX_CHARS: usize = 127;

/// A command from the tray or the OS media controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

/// What the OS media controls show.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub duration_ms: Option<u64>,
}

/// "Cover artists · original artist", as the player bar shows it.
pub fn artist_line(s: &Song) -> String {
    match (s.artist.is_empty(), s.cover_artists.is_empty()) {
        (false, false) => format!("{} · {}", s.cover_artists, s.artist),
        (false, true) => s.artist.clone(),
        (true, false) => s.cover_artists.clone(),
        (true, true) => String::new(),
    }
}

pub fn tray_tooltip(title: Option<&str>) -> String {
    let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) else {
        return APP_NAME.to_owned();
    };
    let full = format!("{APP_NAME} — {title}");
    if full.chars().count() <= TOOLTIP_MAX_CHARS {
        return full;
    }
    let mut cut: String = full.chars().take(TOOLTIP_MAX_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// The window's close button hides it only when the tray icon is there to bring it back.
pub fn hides_on_close(close_to_tray: bool, tray_available: bool) -> bool {
    close_to_tray && tray_available
}

pub fn play_label(playing: bool) -> &'static str {
    if playing { "Pause" } else { "Play" }
}

/// Live radio has no duration; only web covers can be handed to the OS by URL.
pub fn now_playing(song: &Song, radio: bool) -> NowPlaying {
    NowPlaying {
        title: song.title.clone(),
        artist: artist_line(song),
        cover_url: song
            .cover_url
            .clone()
            .filter(|u| u.starts_with("https://") || u.starts_with("http://")),
        duration_ms: (!radio && song.duration_ms > 0).then_some(song.duration_ms),
    }
}

/// The window title (taskbar, Alt-Tab): "Title - Artist - Neuro Karaoke Player".
pub fn window_title(song: Option<(&str, &str)>) -> String {
    const NAME: &str = crate::install::DISPLAY_NAME;
    match song.map(|(t, a)| (t.trim(), a.trim())) {
        Some((t, "")) if !t.is_empty() => format!("{t} - {NAME}"),
        Some((t, a)) if !t.is_empty() => format!("{t} - {a} - {NAME}"),
        _ => NAME.to_owned(),
    }
}

/// What Discord shows for the player's song: when playing a song of known length, the clock is
/// worked out from the position (`now_unix` is the current Unix time in seconds).
pub fn presence(np: &NowPlaying, playing: bool, position_ms: u64, now_unix: u64) -> nk_core::discord::Presence {
    let (start, end) = match np.duration_ms {
        Some(d) => {
            let start = now_unix.saturating_sub(position_ms / 1000);
            (Some(start), Some(start + d / 1000))
        }
        None => (None, None),
    };
    nk_core::discord::Presence {
        title: np.title.clone(),
        artist: np.artist.clone(),
        cover_url: np.cover_url.clone(),
        playing,
        start_unix: start,
        end_unix: end,
    }
}
