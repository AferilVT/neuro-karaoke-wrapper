use nk_app::state::ExploreState;
use nk_core::api::explore::{Sort, PAGE_SIZE};
use nk_core::models::Playlist;
use nk_core::NkError;

fn playlists(n: usize) -> Vec<Playlist> {
    (0..n)
        .map(|i| Playlist {
            id: format!("p{i}"),
            title: format!("P{i}"),
            description: String::new(),
            cover_url: None,
            mosaic_urls: Vec::new(),
            songs: Vec::new(),
            song_count: 0,
            play_count: 0,
            set_list_date: None,
            is_public: true,
        })
        .collect()
}

#[test]
fn stale_page_is_dropped() {
    let mut s = ExploreState::default();
    let first = s.reset("", Sort::Updated);
    let second = s.reset("neuro", Sort::Updated);
    assert!(!s.on_page(first, Ok(playlists(PAGE_SIZE))));
    assert!(s.playlists.is_empty());
    assert!(s.on_page(second, Ok(playlists(3))));
    assert_eq!(s.playlists.len(), 3);
}

#[test]
fn short_page_stops_paging() {
    let mut s = ExploreState::default();
    let g = s.reset("", Sort::Plays);
    assert!(s.on_page(g, Ok(playlists(PAGE_SIZE))));
    assert!(s.can_load_more);
    assert!(s.on_page(g, Ok(playlists(4))));
    assert!(!s.can_load_more);
    assert_eq!(s.playlists.len(), PAGE_SIZE + 4);
}

#[test]
fn stale_detail_is_dropped() {
    let mut s = ExploreState::default();
    let g = s.reset("", Sort::Updated);
    s.on_page(g, Ok(playlists(3)));
    let d1 = s.open(0);
    let d2 = s.open(1);
    assert!(s.on_detail(d1, Ok(Vec::new())).is_none());
    assert!(s.on_detail(d2, Ok(Vec::new())).is_some());
}

#[test]
fn detail_404_is_error() {
    let mut s = ExploreState::default();
    let g = s.reset("", Sort::Updated);
    s.on_page(g, Ok(playlists(1)));
    let d = s.open(0);
    match s.on_detail(d, Err(NkError::Http(404))) {
        Some(Err(msg)) => assert!(!msg.is_empty()),
        other => panic!("expected an error, got {other:?}"),
    }
}
