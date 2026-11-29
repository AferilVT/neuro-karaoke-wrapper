use nk_core::api::library;
use nk_core::NkError;
use serde_json::{json, Value};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn parses_wrapped_favorites_in_order() {
    let songs = library::parse_favorites(&fixture("favorites.json")).unwrap();
    let titles: Vec<&str> = songs.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Brain Rot", "This Is Halloween (feat. Cody Jamison, Ryan Ridley, Christian Koo & RandAlive)", "Mz. Hyde"]);
    assert_eq!(songs[1].server_id, None);
    assert!(songs[0].server_id.is_some());
}

#[test]
fn parses_bare_and_object_wrapped_favorites() {
    let bare = fixture("favorites.json")[0]["song"].clone();
    assert_eq!(library::parse_favorites(&json!({ "songs": [bare] })).unwrap().len(), 1);
}

#[test]
fn empty_favorites_is_ok_empty() {
    assert_eq!(library::parse_favorites(&json!([])).unwrap(), vec![]);
}

#[test]
fn unrecognized_favorites_is_error() {
    assert!(matches!(library::parse_favorites(&json!({"error":"x"})), Err(NkError::Parse(_))));
}

#[test]
fn items_but_no_songs_is_error() {
    assert!(matches!(library::parse_favorites(&json!([{"foo":1}])), Err(NkError::Parse(_))));
}

#[test]
fn parses_user_playlists() {
    let lists = library::parse_playlists(&fixture("user_playlists.json")).unwrap();
    assert_eq!(lists.len(), 2);
    assert_eq!(lists[0].title, "My mix");
    assert_eq!(lists[1].song_count, 5);
    assert!(lists[0].cover_url.as_deref().is_some_and(|u| u.starts_with("https://")));
    assert!(matches!(library::parse_playlists(&json!({})), Err(NkError::Parse(_))));
}

#[test]
fn parses_playlist_detail_songs() {
    let p = library::parse_playlist_detail(&fixture("user_playlist_detail.json")).unwrap();
    assert_eq!(p.songs.len(), 2);
    assert!(p.songs.iter().all(|s| !s.audio_url.is_empty()));
}

#[test]
fn detail_without_id_is_error() {
    assert!(matches!(library::parse_playlist_detail(&json!({})), Err(NkError::Parse(_))));
}

#[test]
fn urls_encode_ids() {
    assert!(library::favorite_url("a b/c").ends_with("/api/user/favorites/a%20b%2Fc"));
    assert!(library::playlist_url("x y").ends_with("/api/playlist/x%20y"));
    assert!(library::favorites_url().ends_with("/api/favorites/type?type=0"));
    assert!(library::playlists_url().ends_with("/api/user/playlists"));
}

#[test]
fn playlists_know_whether_they_are_public() {
    let lists = library::parse_playlists(&fixture("user_playlists.json")).unwrap();
    assert!(lists[0].is_public);
    let private = library::parse_playlists(&json!([{ "id": "q", "name": "Q", "isPublic": false }])).unwrap();
    assert!(!private[0].is_public);
}

#[test]
fn new_and_edited_playlists_send_name_description_and_visibility() {
    let new = library::playlist_body(None, "  Mix ", "for runs", true);
    assert_eq!(new, json!({ "name": "Mix", "description": "for runs", "isPublic": true, "isSetList": false }));
    let edit = library::playlist_body(Some("p1"), "Mix", "", false);
    assert_eq!(edit["id"], "p1");
    assert_eq!(edit["isPublic"], false);
}

#[test]
fn the_saved_playlist_id_is_read_from_a_json_or_bare_string() {
    assert_eq!(library::parse_saved_id("\"abc-1\"").as_deref(), Some("abc-1"));
    assert_eq!(library::parse_saved_id(" abc-1\n").as_deref(), Some("abc-1"));
    assert_eq!(library::parse_saved_id("\"\""), None);
    assert_eq!(library::parse_saved_id(""), None);
}

#[test]
fn playlist_song_urls_encode_their_ids() {
    assert!(library::add_song_url("p 1", "s/2").ends_with("/api/user/playlists/p%201?songId=s%2F2"));
    assert!(library::remove_song_url("p1", "s2").ends_with("/api/playlist/p1/song/s2"));
    assert!(library::save_order_url("p1").ends_with("/api/user/playlists/p1/save-order"));
    assert!(library::save_playlist_url().ends_with("/api/playlist/save"));
}

#[test]
fn reordering_sends_every_songs_new_position() {
    let before = ["a", "b", "c"].map(String::from);
    let after = ["b", "a", "c"].map(String::from);
    assert_eq!(
        library::save_order_body(&before, &after),
        json!([
            { "songId": "b", "order": 0, "oldOrder": 1, "newOrder": 0 },
            { "songId": "a", "order": 1, "oldOrder": 0, "newOrder": 1 },
            { "songId": "c", "order": 2, "oldOrder": 2, "newOrder": 2 },
        ])
    );
}

#[test]
fn reordering_a_duplicate_song_matches_each_copy_by_occurrence() {
    // a, b, a → b, a, a: the second "a" was at 2, not 0.
    let before = ["a", "b", "a"].map(String::from);
    let after = ["b", "a", "a"].map(String::from);
    let body = library::save_order_body(&before, &after);
    let old: Vec<i64> = body.as_array().unwrap().iter().map(|v| v["oldOrder"].as_i64().unwrap()).collect();
    assert_eq!(old, vec![1, 0, 2]);
}
