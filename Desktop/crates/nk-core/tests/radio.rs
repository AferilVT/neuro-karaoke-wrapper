use nk_core::api::radio::{parse, RadioSong, STREAM_URL};
use nk_core::models::Singer;
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/radio_state.json")).unwrap()
}

#[test]
fn parses_live_sample() {
    let st = parse(&fixture()).unwrap();
    assert_eq!(st.listener_count, 24);
    assert!(!st.offline);
    assert_eq!(st.playlist_name, "Chill Tuesday - Relaxed & Smooth");
    let c = st.current.as_ref().unwrap();
    assert_eq!(c.title, "though I fear, i still walk");
    assert_eq!(c.original_artists, vec!["ippo.tsk"]);
    assert_eq!(c.cover_artists, vec!["Neuro"]);
    assert_eq!(c.duration_ms, 307_000);
    assert_eq!(
        c.cover_url.as_deref(),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/3e81db61-5564-4195-f762-4cdae8240b00/public")
    );
    assert_eq!(c.art_credit.as_deref(), Some("Art by Douraze (@DourazeE57303)"));
    assert_eq!(st.upcoming.len(), 1);
    assert_eq!(st.history.len(), 4);
}

#[test]
fn to_song_has_no_server_id() {
    let st = parse(&fixture()).unwrap();
    let s = st.current.unwrap().to_song();
    assert_eq!(s.server_id, None);
    assert_eq!(s.audio_url, STREAM_URL);
    assert_eq!(s.artist, "ippo.tsk");
    assert_eq!(s.cover_artists, "Neuro");
    assert_eq!(s.singer, Singer::Neuro);
    assert_eq!(s.duration_ms, 307_000);
}

fn song(cover_artists: &[&str]) -> RadioSong {
    RadioSong {
        id: "1".into(),
        title: "T".into(),
        original_artists: vec![],
        cover_artists: cover_artists.iter().map(|s| s.to_string()).collect(),
        duration_ms: 0,
        cover_url: None,
        art_credit: None,
    }
}

#[test]
fn cover_artist_display_defaults_to_neuro_sama() {
    assert_eq!(song(&[]).cover_artist_display(), "Neuro-sama");
    assert_eq!(song(&["Neuro", "Evil"]).cover_artist_display(), "Neuro, Evil");
}

#[test]
fn credit_falls_back_to_artist() {
    let body = json!({"current": {"id": "a", "title": "T",
        "coverArt": {"credit": null, "artist": {"name": "A", "socialLink": "x.com/a"}}}});
    let c = parse(&body).unwrap().current.unwrap();
    assert_eq!(c.art_credit.as_deref(), Some("Art by A - x.com/a"));
}

#[test]
fn offline_without_current() {
    let st = parse(&json!({"current": null, "offline": true, "listenerCount": 0})).unwrap();
    assert!(st.current.is_none());
    assert!(st.offline);
    assert!(st.upcoming.is_empty() && st.history.is_empty());
}

#[test]
fn tolerates_missing_and_wrong_types() {
    let body = json!({"current": {"title": "T", "duration": "x", "coverArtists": "oops"},
        "upcoming": 5, "listenerCount": -3});
    let st = parse(&body).unwrap();
    let c = st.current.unwrap();
    assert_eq!(c.title, "T");
    assert_eq!(c.duration_ms, 0);
    assert!(c.cover_artists.is_empty());
    assert!(st.upcoming.is_empty());
    assert_eq!(st.listener_count, 0);
    assert!(parse(&json!([])).is_err());
}
