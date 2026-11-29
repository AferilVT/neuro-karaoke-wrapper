use nk_core::api::artists::{self, ArtistInfo};
use nk_core::artists::group;
use nk_core::models::{Singer, Song};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/artists.json")).unwrap()
}

fn song(title: &str, artist: &str) -> Song {
    Song {
        server_id: None,
        title: title.into(),
        artist: artist.into(),
        cover_artists: String::new(),
        cover_url: None,
        audio_url: format!("audio/{title}.mp3"),
        duration_ms: 0,
        singer: Singer::Neuro,
        art_credit: None,
    }
}

fn bio(name: &str, summary: &str) -> ArtistInfo {
    ArtistInfo { name: name.into(), summary: summary.into(), image_url: None }
}

#[test]
fn parses_fixture() {
    let a = artists::parse(&fixture()).unwrap();
    assert_eq!(a.len(), 5);
    assert_eq!(a[0].name, "Mili");
    assert!(a[0].summary.starts_with("Mili is a group"));
    assert_eq!(a[3].image_url, None, "null imagePath");
    assert_eq!(a[4].summary, "");
}

#[test]
fn non_array_is_parse_error() {
    assert!(artists::parse(&json!({"items": []})).is_err());
}

#[test]
fn image_path_goes_to_storage_encoded() {
    let a = artists::parse(&json!([{"name":"X","summary":"","imagePath":"/media/artist/a b.png"}])).unwrap();
    assert_eq!(a[0].image_url.as_deref(), Some("https://storage.neurokaraoke.com/media/artist/a%20b.png"));
    let a = artists::parse(&fixture()).unwrap();
    assert_eq!(a[0].image_url.as_deref(), Some("https://storage.neurokaraoke.com/media/artist/4lnn0b3j.png"));
}

#[test]
fn group_splits_multi_artist_songs() {
    let songs = [song("a", "Mili, HAMO"), song("b", "Mili")];
    let refs: Vec<&Song> = songs.iter().collect();
    let g = group(&refs, &[]);
    let mili = g.iter().find(|a| a.name == "Mili").unwrap();
    assert_eq!(mili.songs, vec![0, 1]);
    assert_eq!(g.iter().find(|a| a.name == "HAMO").unwrap().songs, vec![0]);
}

#[test]
fn group_is_case_insensitive_first_spelling_wins() {
    let songs = [song("a", "PinocchioP"), song("b", "pinocchiop"), song("c", "PinocchioP, PINOCCHIOP")];
    let refs: Vec<&Song> = songs.iter().collect();
    let g = group(&refs, &[]);
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].name, "PinocchioP");
    assert_eq!(g[0].songs, vec![0, 1, 2], "a song appears once per artist");
}

#[test]
fn bios_merge_by_name() {
    let songs = [song("a", "mili")];
    let refs: Vec<&Song> = songs.iter().collect();
    let mut b = bio("Mili", "group");
    b.image_url = Some("https://x/y.png".into());
    let g = group(&refs, &[b, bio("Nobody", "unused")]);
    assert_eq!(g.len(), 1, "bios without songs are not listed");
    assert_eq!((g[0].name.as_str(), g[0].summary.as_str()), ("mili", "group"));
    assert_eq!(g[0].image_url.as_deref(), Some("https://x/y.png"));
}

#[test]
fn sorted_by_count_then_name() {
    let songs = [song("a", "Zed"), song("b", "Zed"), song("c", "beta"), song("d", "Alpha"), song("e", "")];
    let refs: Vec<&Song> = songs.iter().collect();
    let names: Vec<String> = group(&refs, &[]).into_iter().map(|a| a.name).collect();
    assert_eq!(names, vec!["Zed", "Alpha", "beta"], "empty artist ignored; name order is case-insensitive");
}
