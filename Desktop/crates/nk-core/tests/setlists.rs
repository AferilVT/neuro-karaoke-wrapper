use nk_core::api::http::Client;
use nk_core::api::setlists::{fetch_official, parse_setlists, setlists_from_body};
use nk_core::NkError;
use nk_core::catalog::Catalog;
use nk_core::models::Singer;
use serde_json::{json, Value};

fn fixture() -> Value { serde_json::from_str(include_str!("fixtures/setlists.json")).unwrap() }

#[test] fn parses_every_setlist_with_songs() {
    let lists = parse_setlists(&fixture());
    assert_eq!(lists.len(), 3);
    assert!(lists.iter().all(|p| !p.songs.is_empty())); }
#[test] fn song_ids_and_urls() {
    let s = &parse_setlists(&fixture())[0].songs[0];
    assert!(s.server_id.as_deref().is_some_and(|id| id.len() == 36));
    assert!(s.audio_url.starts_with("https://storage.neurokaraoke.com/"));
    assert_eq!(s.key(), s.audio_url);
    assert_eq!(s.duration_ms % 1000, 0); }
#[test] fn null_cover_art_and_null_media_are_none() {
    let lists = parse_setlists(&fixture());
    assert!(lists.iter().flat_map(|p| &p.songs).any(|s| s.cover_url.is_none()));
    assert!(lists.iter().any(|p| p.cover_url.is_none())); }
#[test] fn evil_cover_artist_classified() {
    assert!(parse_setlists(&fixture()).iter().flat_map(|p| &p.songs).any(|s| s.singer == Singer::Evil)); }
#[test] fn setlist_date_is_kept() {
    assert_eq!(parse_setlists(&fixture())[0].set_list_date.as_deref(), Some("2026-11-14T00:00:00")); }
#[test] fn non_array_body_is_empty() { assert!(parse_setlists(&json!({"error":"x"})).is_empty()); }
#[test] fn all_songs_dedups_by_key() {
    let c = Catalog { setlists: parse_setlists(&fixture()) };
    let keys: Vec<_> = c.all_songs().iter().map(|s| s.key().to_owned()).collect();
    let mut uniq = keys.clone(); uniq.sort(); uniq.dedup();
    assert_eq!(keys.len(), uniq.len());
    assert_eq!(keys.len(), 9); }  // 1 + 4 + 5 songs, one duplicated
#[test] #[ignore] fn live_fetch() {
    assert!(!fetch_official(&Client::new()).unwrap().is_empty()); }
#[test] fn mosaic_is_the_display_cover_when_media_is_null() {
    let p = &parse_setlists(&fixture())[0];
    assert!(p.cover_url.is_none());
    assert_eq!(p.mosaic_urls.first().map(String::as_str),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/6d57e305-5c4e-4c13-0a00-d1458135a600/thumbnail"));
    assert_eq!(p.display_cover(), p.mosaic_urls.first().map(String::as_str)); }
#[test] fn media_wins_over_mosaic() {
    let p = &parse_setlists(&fixture())[2];
    assert_eq!(p.display_cover(), p.cover_url.as_deref());
    assert!(p.display_cover().is_some()); }
#[test] fn unexpected_body_is_a_parse_error_not_an_empty_catalog() {
    assert!(matches!(setlists_from_body(&json!({"error":"x"})), Err(NkError::Parse(_))));
    assert_eq!(setlists_from_body(&fixture()).unwrap().len(), 3); }
#[test] fn empty_list_is_a_parse_error_so_the_cache_is_never_emptied() {
    assert!(matches!(setlists_from_body(&json!([])), Err(NkError::Parse(_))));
    assert!(matches!(setlists_from_body(&json!([{"bogus": 1}])), Err(NkError::Parse(_)))); }

#[test]
fn parse_song_trims_the_title() {
    let v = serde_json::json!({ "title": "  WARD ROMANCE ", "absolutePath": "audio/x.mp3" });
    assert_eq!(nk_core::api::setlists::parse_song(&v).unwrap().title, "WARD ROMANCE");
}

#[test]
fn catalog_finds_songs_by_server_id_ignoring_case() {
    let c = Catalog { setlists: parse_setlists(&fixture()) };
    let first = c.setlists.iter().flat_map(|p| &p.songs).find(|s| s.server_id.is_some()).unwrap().clone();
    let id = first.server_id.clone().unwrap().to_uppercase();
    assert_eq!(c.song_by_server_id(&id).map(|s| &s.audio_url), Some(&first.audio_url));
    assert!(c.song_by_server_id("nope").is_none());
}

fn credited(id: &str, title: &str, artist: &str, singers: &str) -> nk_core::models::Song {
    nk_core::models::Song {
        server_id: Some(id.into()),
        title: title.into(),
        artist: artist.into(),
        cover_artists: singers.into(),
        audio_url: format!("https://x.invalid/{id}.mp3"),
        ..Default::default()
    }
}

#[test]
fn catalog_finds_a_quiz_answer_by_title_singers_and_artists() {
    let songs = vec![
        credited("evil-take", "Same Song", "Band A", "Evil"),
        credited("neuro-take", "Same Song", "Band A", "Neuro"),
        credited("duet", "Duet Song", "Band B, Band C", "Neuro, Evil"),
    ];
    let c = Catalog { setlists: vec![nk_core::models::Playlist { songs, ..Default::default() }] };
    let id = |s: Option<&nk_core::models::Song>| s.and_then(|s| s.server_id.clone());
    // The singer decides between two takes of one song; case and spacing don't matter.
    assert_eq!(id(c.song_by_credits(" same song ", "Band A", "Neuro")).as_deref(), Some("neuro-take"));
    // Bandle writes duets "Neuro & Evil", the catalog "Neuro, Evil".
    assert_eq!(id(c.song_by_credits("Duet Song", "Band B & Band C", "Neuro & Evil")).as_deref(), Some("duet"));
    // No singer match: still the song with that title.
    assert!(c.song_by_credits("Same Song", "Band A", "Neuro v1").is_some());
    assert!(c.song_by_credits("Missing", "Band A", "Neuro").is_none());
    assert!(c.song_by_credits("", "", "").is_none());
}
