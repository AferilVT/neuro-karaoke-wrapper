use nk_core::api::plays::{play_count_url, PlayCounter, COUNT_AFTER_MS};

#[test]
fn a_play_counts_once_it_reaches_30_seconds() {
    let mut c = PlayCounter::default();
    assert_eq!(COUNT_AFTER_MS, 30_000);
    assert!(!c.due(7, 29_999));
    assert!(c.due(7, 30_000));
    // Later positions, and seeking back and forth, don't count it again.
    assert!(!c.due(7, 45_000));
    assert!(!c.due(7, 10_000));
    assert!(!c.due(7, 31_000));
}

#[test]
fn each_new_play_counts_again_even_of_the_same_song() {
    let mut c = PlayCounter::default();
    assert!(c.due(1, 30_000));
    assert!(c.due(2, 30_500));
}

#[test]
fn seeking_past_30_seconds_counts_like_the_android_app() {
    let mut c = PlayCounter::default();
    assert!(c.due(3, 95_000));
}

#[test]
fn play_count_url_names_the_song() {
    let url = play_count_url("a b/c");
    assert!(url.ends_with("/api/songs/playCount/a%20b%2Fc"), "{url}");
}
