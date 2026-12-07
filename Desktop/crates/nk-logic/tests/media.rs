use nk_logic::media::{hides_on_close, now_playing, play_label, tray_tooltip};
use nk_logic::state::AppState;
use nk_core::models::Song;

#[test]
fn tooltip_default_and_title() {
    assert_eq!(tray_tooltip(None), "NeuroKaraoke");
    assert_eq!(tray_tooltip(Some("Mz. Hyde")), "NeuroKaraoke — Mz. Hyde");
    assert_eq!(tray_tooltip(Some("  ")), "NeuroKaraoke");
}

#[test]
fn tooltip_truncates_on_char_boundary() {
    let long = "私".repeat(300);
    let t = tray_tooltip(Some(&long));
    assert!(t.chars().count() <= 127, "{}", t.chars().count());
    assert!(t.ends_with('…'));
    assert!(t.starts_with("NeuroKaraoke — 私"));
}

#[test]
fn play_label_follows_state() {
    assert_eq!(play_label(true), "Pause");
    assert_eq!(play_label(false), "Play");
}

fn song(cover: &str) -> Song {
    Song {
        title: "Object".into(),
        artist: "Ween".into(),
        cover_artists: "Evil".into(),
        cover_url: Some(cover.into()),
        audio_url: "https://x/1.mp3".into(),
        duration_ms: 200_000,
        ..Default::default()
    }
}

#[test]
fn now_playing_for_song_and_radio() {
    let np = now_playing(&song("https://x/c.png"), false);
    assert_eq!(np.title, "Object");
    assert_eq!(np.artist, "Evil · Ween");
    assert_eq!(np.duration_ms, Some(200_000));
    assert_eq!(np.cover_url.as_deref(), Some("https://x/c.png"));
    assert_eq!(now_playing(&song("https://x/c.png"), true).duration_ms, None);
    assert_eq!(now_playing(&song("file:///c.png"), false).cover_url, None);
    let mut s = song("https://x/c.png");
    s.duration_ms = 0;
    assert_eq!(now_playing(&s, false).duration_ms, None);
}

#[test]
fn radio_ignores_skip_commands() {
    let mut s = AppState::default();
    let songs = (1..=3).map(|n| Song { audio_url: format!("https://x/{n}.mp3"), ..Default::default() }).collect();
    s.play_list(songs, 1);
    s.start_radio();
    assert_eq!(s.skip(true), None);
    assert_eq!(s.skip(false), None);
    assert_eq!(s.queue.current_index(), Some(1));
}

#[test]
fn close_hides_only_with_a_tray_to_come_back_from() {
    assert!(hides_on_close(true, true));
    assert!(!hides_on_close(false, true));
    // No tray icon: hiding would leave no way back, so close quits.
    assert!(!hides_on_close(true, false));
}

#[test]
fn window_title_names_the_song() {
    use nk_logic::media::window_title;
    assert_eq!(window_title(None), "Neuro Karaoke Player");
    assert_eq!(window_title(Some(("Mz. Hyde", "Neuro"))), "Mz. Hyde - Neuro - Neuro Karaoke Player");
    assert_eq!(window_title(Some(("Mz. Hyde", ""))), "Mz. Hyde - Neuro Karaoke Player");
    assert_eq!(window_title(Some(("  ", "Neuro"))), "Neuro Karaoke Player");
}

#[test]
fn discord_presence_from_the_player() {
    use nk_logic::media::{presence, NowPlaying};
    let np = NowPlaying { title: "Object".into(), artist: "Ween".into(), cover_url: Some("https://c/x.jpg".into()), duration_ms: Some(200_000) };
    // 30 s into a 200 s song at Unix time 1000: started at 970, ends at 1170.
    let p = presence(&np, true, 30_000, 1_000);
    assert_eq!((p.title.as_str(), p.artist.as_str()), ("Object", "Ween"));
    assert_eq!(p.cover_url.as_deref(), Some("https://c/x.jpg"));
    assert!(p.playing);
    assert_eq!((p.start_unix, p.end_unix), (Some(970), Some(1_170)));
    // The radio has no length: no clock at all.
    let radio = NowPlaying { duration_ms: None, ..np };
    let p = presence(&radio, true, 30_000, 1_000);
    assert_eq!((p.start_unix, p.end_unix), (None, None));
}
