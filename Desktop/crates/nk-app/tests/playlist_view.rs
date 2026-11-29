use nk_app::playlist_view::{filter, order};
use nk_core::models::Song;

fn song(title: &str, artist: &str, cover: &str) -> Song {
    Song { title: title.into(), artist: artist.into(), cover_artists: cover.into(), ..Default::default() }
}

fn songs() -> Vec<Song> {
    vec![
        song("LIFE", "Rin", "Neuro"),
        song("Ödland", "Hämatom", "Evil"),
        song("Never", "Kana", "Neuro, Evil"),
    ]
}

#[test]
fn empty_query_keeps_everything() {
    assert_eq!(filter(&songs(), ""), vec![0, 1, 2]);
    assert_eq!(filter(&songs(), "   "), vec![0, 1, 2]);
}

#[test]
fn matches_title_artist_and_cover_artist_ignoring_case() {
    assert_eq!(filter(&songs(), "life"), vec![0]);
    assert_eq!(filter(&songs(), "KANA"), vec![2]);
    assert_eq!(filter(&songs(), " evil "), vec![1, 2]);
    assert_eq!(filter(&songs(), "ödLAND"), vec![1]);
    assert_eq!(filter(&songs(), "HÄMATOM"), vec![1]);
    assert!(filter(&songs(), "zzz").is_empty());
}

#[test]
fn order_from_first_or_last() {
    assert_eq!(order(3, false), Some(vec![0, 1, 2]));
    assert_eq!(order(3, true), Some(vec![2, 1, 0]));
}

#[test]
fn nothing_to_play_gives_no_order() {
    // Play on an empty search result must do nothing (not even turn shuffle off).
    assert_eq!(order(0, false), None);
    assert_eq!(order(0, true), None);
}
