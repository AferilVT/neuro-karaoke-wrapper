use nk_core::api::explore::{self, Sort, PAGE_SIZE};
use serde_json::{json, Value};

fn page() -> Value {
    serde_json::from_str(include_str!("fixtures/public_playlists.json")).unwrap()
}

fn detail() -> Value {
    serde_json::from_str(include_str!("fixtures/public_playlist_detail.json")).unwrap()
}

#[test]
fn page_url_encodes_search_and_capitalises_bool() {
    let u = explore::page_url(25, "neuro & evil", Sort::Updated);
    assert!(u.ends_with(&format!(
        "/api/playlist/public?startIndex=25&pageSize={PAGE_SIZE}&search=neuro%20%26%20evil&sortBy=UpdatedAt&sortDescending=True"
    )), "{u}");
    assert!(explore::page_url(0, "", Sort::Plays).contains("sortBy=PlayCount&sortDescending=True"));
}

#[test]
fn name_sort_is_ascending() {
    assert!(explore::page_url(0, "", Sort::Name).contains("sortBy=Name&sortDescending=False"));
}

#[test]
fn parses_page_without_songs() {
    let p = explore::parse_page(&page()).unwrap();
    assert_eq!(p.len(), 3);
    assert_eq!((p[0].title.as_str(), p[0].song_count, p[0].play_count), ("BGM", 20, p[0].play_count));
    assert!(p[0].songs.is_empty());
    assert!(p[0].cover_url.is_some());
}

#[test]
fn description_falls_back_to_author() {
    let p = explore::parse_page(&page()).unwrap();
    assert_eq!(p[0].description, "by curator1");
    let p = explore::parse_page(&json!([{"id":"x","name":null,"description":"mine","createdBy":"a"}])).unwrap();
    assert_eq!((p[0].title.as_str(), p[0].description.as_str()), ("Untitled", "mine"));
}

#[test]
fn parses_detail_songs_without_ids() {
    let songs = explore::parse_detail(&detail()).unwrap();
    assert_eq!(songs.len(), 2);
    assert_eq!(songs[0].title, "Anniversary Mashup (2025) - LOFI");
    assert_eq!(songs[0].artist, "Apol");
    assert!(songs[0].audio_url.ends_with(".m4a"));
    assert!(songs.iter().all(|s| s.server_id.is_none() && s.duration_ms == 0));
}

#[test]
fn blank_audio_song_is_skipped() {
    let d = detail();
    let third = d["songs"][2]["title"].as_str().unwrap().to_owned();
    assert!(explore::parse_detail(&d).unwrap().iter().all(|s| s.title != third));
}

#[test]
fn non_object_detail_is_parse_error() {
    assert!(explore::parse_detail(&json!([1, 2])).is_err());
}

#[test]
fn empty_detail_is_empty_list() {
    assert!(explore::parse_detail(&json!({"name":"x","songs":[]})).unwrap().is_empty());
}

#[test]
fn detail_art_credit_falls_back_to_playlist() {
    let songs = explore::parse_detail(&json!({"artCredit":"Art by P","songs":[
        {"title":"a","audioUrl":"audio/a.mp3","artCredit":null},
        {"title":"b","audioUrl":"audio/b.mp3","artCredit":"Art by S"}]})).unwrap();
    assert_eq!(songs[0].art_credit.as_deref(), Some("Art by P"));
    assert_eq!(songs[1].art_credit.as_deref(), Some("Art by S"));
}
