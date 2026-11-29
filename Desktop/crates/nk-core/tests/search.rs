use nk_core::models::{Singer, Song};
use nk_core::search::{SearchIndex, MAX_RESULTS};

fn song(title: &str, artist: &str, cover: &str) -> Song {
    Song {
        server_id: None,
        title: title.into(),
        artist: artist.into(),
        cover_artists: cover.into(),
        cover_url: None,
        audio_url: format!("audio/{title}.mp3"),
        duration_ms: 0,
        singer: Singer::Neuro,
        art_credit: None,
    }
}

fn index(songs: &[Song]) -> SearchIndex {
    SearchIndex::new(&songs.iter().collect::<Vec<_>>())
}

#[test]
fn matches_title_artist_and_cover_artist() {
    let songs = [song("Haunted", "Evanescence", "Evil"), song("Roar", "Katy Perry", "Neuro"), song("Object", "Ween", "Evil")];
    let ix = index(&songs);
    assert_eq!(ix.query("haunt", 10), vec![0]);
    assert_eq!(ix.query("katy", 10), vec![1]);
    assert_eq!(ix.query("evil", 10), vec![0, 2]);
}

#[test]
fn search_is_case_insensitive_unicode() {
    let songs = [song("Le Chant", "évil", ""), song("Other", "x", "")];
    assert_eq!(index(&songs).query("ÉVIL", 10), vec![0]);
}

#[test]
fn cjk_substring_matches() {
    let songs = [song("x", "y", ""), song("ニューロ様", "z", "")];
    assert_eq!(index(&songs).query("様", 10), vec![1]);
}

#[test]
fn blank_query_lists_capped() {
    let songs = [song("a", "", ""), song("b", "", ""), song("c", "", "")];
    assert_eq!(index(&songs).query("   ", 2), vec![0, 1]);
}

#[test]
fn no_match_is_empty() {
    let songs = [song("a", "b", "c")];
    assert!(index(&songs).query("zzz", 10).is_empty());
}

#[test]
fn fixture_catalog_indexes_every_song_once() {
    let cat = nk_core::catalog::from_bytes(include_bytes!("fixtures/setlists.json")).unwrap();
    let all = cat.all_songs();
    let ix = SearchIndex::new(&all);
    assert_eq!(ix.len(), all.len());
    assert!(MAX_RESULTS == 300);
}

#[test]
fn summary_copy() {
    use nk_core::search::summary;
    assert_eq!(summary(1818, "  ", 1818, true), "1818 songs indexed");
    assert_eq!(summary(1818, "evil", 1, false), "1 match");
    assert_eq!(summary(1818, "e", 900, true), "900 matches (showing first 300)");
}
