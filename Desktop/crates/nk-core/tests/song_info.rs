use nk_core::api::song_info;
use serde_json::{json, Value};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn song_details_have_credits_bio_tags_and_similar_songs() {
    let d = song_info::parse_song_detail(&fixture("song_detail.json")).unwrap();
    assert_eq!(d.song.title, "Brain Rot");
    assert_eq!(d.song.server_id.as_deref(), Some("ad8584d2-fe7f-4d58-a5f0-fc1c4c7735f3"));
    assert_eq!(d.song.cover_artists, "Neuro & Ywuria", "cover artists come as {{id, name}} objects here");
    assert_eq!(d.song.artist, "Tokyo Manaka");
    assert_eq!(d.song.duration_ms, 125_000);
    assert!(d.song.audio_url.starts_with("https://"));
    assert_eq!(d.setlist.as_deref(), Some("Ywuria Karaoke Party - November 14, 2026 Setlist"));
    assert_eq!(d.play_count, 427);
    assert!(d.bio.starts_with("\u{201c}Brain Rot\u{201d} is a 2026"));
    assert_eq!(d.genres, ["UK Garage", "Electronic", "Vocaloid", "J-Pop"]);
    assert_eq!(d.moods, ["Addictive", "Surreal", "hypnotic", "Energetic"], "names are trimmed");
    assert_eq!(d.themes.len(), 5);
    assert_eq!(d.similar.len(), 10);
    assert_eq!(d.similar[0].artist, "Yukopi");
    assert!(d.similar.iter().all(|s| s.server_id.is_some()));
}

#[test]
fn missing_fields_are_empty_not_errors() {
    let d = song_info::parse_song_detail(&json!({
        "id": "x", "title": "T", "absolutePath": "audio/a.mp3", "metadata": null, "setlist": ""
    }))
    .unwrap();
    assert_eq!(d.bio, "");
    assert_eq!(d.setlist, None);
    assert!(d.genres.is_empty() && d.similar.is_empty());
}

#[test]
fn a_reply_without_a_playable_song_is_an_error() {
    assert!(song_info::parse_song_detail(&json!({ "title": "no audio" })).is_err());
    assert!(song_info::parse_song_detail(&json!([])).is_err());
}

#[test]
fn links_and_urls() {
    assert_eq!(song_info::song_link("ab c"), "https://www.neurokaraoke.com/song/ab%20c");
    assert!(song_info::song_url("ab").ends_with("/api/songs/ab"));
}
