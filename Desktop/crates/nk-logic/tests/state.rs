use nk_logic::state::{Action, AppState, CatalogSource, LoadState};
use nk_audio::engine::PlayerEvent;
use nk_audio::queue::RepeatMode;
use nk_core::api::setlists::parse_setlists;
use nk_core::catalog::Catalog;
use nk_core::NkError;

fn fixture_catalog() -> Catalog {
    let v = serde_json::from_str(include_str!("../../nk-core/tests/fixtures/setlists.json")).unwrap();
    Catalog { setlists: parse_setlists(&v) }
}

fn state_with(c: Catalog) -> AppState {
    let mut s = AppState::default();
    s.on_catalog(Ok(c), CatalogSource::Network);
    s
}

fn last_index(s: &AppState, setlist: usize) -> usize {
    match &s.catalog {
        LoadState::Ready(c) => c.setlists[setlist].songs.len() - 1,
        _ => panic!("catalog not ready"),
    }
}

#[test]
fn starts_loading() {
    assert!(matches!(AppState::default().catalog, LoadState::Loading));
}

#[test]
fn catalog_load_error_is_reported() {
    let mut s = AppState::default();
    s.on_catalog(Err(NkError::Network("offline".into())), CatalogSource::Network);
    assert!(matches!(s.catalog, LoadState::Failed(ref m) if m.contains("offline")));
}

#[test]
fn retry_goes_back_to_loading() {
    let mut s = AppState::default();
    s.on_catalog(Err(NkError::Http(503)), CatalogSource::Network);
    s.retry();
    assert!(matches!(s.catalog, LoadState::Loading));
}

#[test]
fn play_setlist_queues_whole_setlist_from_song() {
    let mut s = state_with(fixture_catalog());
    let url = s.play_setlist(1, 2).unwrap();
    assert_eq!(url, s.queue.current().unwrap().audio_url);
    assert_eq!(s.queue.current_index(), Some(2));
    assert_eq!(s.queue.items().len(), 4);
}

#[test]
fn play_setlist_out_of_range_is_none() {
    let mut s = state_with(fixture_catalog());
    assert!(s.play_setlist(99, 0).is_none());
    assert!(s.play_setlist(0, 99).is_none());
}

#[test]
fn play_before_catalog_is_none() {
    assert!(AppState::default().play_setlist(0, 0).is_none());
}

#[test]
fn ended_advances_and_last_song_stops() {
    let mut s = state_with(fixture_catalog());
    let last = last_index(&s, 1);
    s.play_setlist(1, last).unwrap();
    assert!(matches!(s.on_event(&PlayerEvent::Ended { id: s.current_id }), Action::Advance(None)));
}

#[test]
fn ended_mid_queue_advances_to_next_url() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    let next = match &s.catalog { LoadState::Ready(c) => c.setlists[1].songs[1].audio_url.clone(), _ => unreachable!() };
    assert!(matches!(s.on_event(&PlayerEvent::Ended { id: s.current_id }), Action::Advance(Some(ref u)) if *u == next));
}

#[test]
fn error_on_current_skips_to_next() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    let e = PlayerEvent::Error { id: s.current_id, message: "x".into() };
    assert!(matches!(s.on_event(&e), Action::Advance(Some(_))));
}

#[test]
fn error_with_repeat_one_still_skips() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    s.queue.set_repeat(RepeatMode::One);
    let e = PlayerEvent::Error { id: s.current_id, message: "x".into() };
    assert!(matches!(s.on_event(&e), Action::Advance(Some(_))));
    assert_eq!(s.queue.current_index(), Some(1));
    assert_eq!(s.queue.repeat(), RepeatMode::One);
}

#[test]
fn events_for_old_id_are_ignored() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    assert!(matches!(s.on_event(&PlayerEvent::Ended { id: s.current_id + 99 }), Action::None));
}

#[test]
fn position_for_current_is_update() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    let e = PlayerEvent::Position { id: s.current_id, ms: 1, duration_ms: None };
    assert!(matches!(s.on_event(&e), Action::Update));
}

#[test]
fn skip_moves_both_ways() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 1).unwrap();
    assert!(s.skip(true).is_some());
    assert_eq!(s.queue.current_index(), Some(2));
    assert!(s.skip(false).is_some());
    assert_eq!(s.queue.current_index(), Some(1));
}

#[test]
fn repeat_all_with_every_track_failing_stops_after_one_pass() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    s.queue.set_repeat(RepeatMode::All);
    let n = s.queue.items().len();
    for _ in 0..n - 1 {
        assert!(matches!(s.on_event(&PlayerEvent::Error { id: s.current_id, message: "x".into() }), Action::Advance(Some(_))));
    }
    assert_eq!(s.on_event(&PlayerEvent::Error { id: s.current_id, message: "x".into() }), Action::Advance(None));
}

#[test]
fn a_track_that_plays_resets_the_failure_count() {
    let mut s = state_with(fixture_catalog());
    s.play_setlist(1, 0).unwrap();
    s.queue.set_repeat(RepeatMode::All);
    let n = s.queue.items().len();
    for _ in 0..3 * n {
        assert!(matches!(s.on_event(&PlayerEvent::Error { id: s.current_id, message: "x".into() }), Action::Advance(Some(_))));
        s.on_event(&PlayerEvent::Playing { id: s.current_id });
    }
}

#[test]
fn cache_then_network_success_rebuilds() {
    let mut s = AppState::default();
    assert!(s.on_catalog(Ok(fixture_catalog()), CatalogSource::Cache));
    let mut fresh = fixture_catalog();
    fresh.setlists.remove(0); // a real content change
    assert!(s.on_catalog(Ok(fresh), CatalogSource::Network));
    assert!(matches!(s.catalog, LoadState::Ready(_)));
}

#[test]
fn network_failure_after_cache_keeps_ready() {
    let mut s = AppState::default();
    s.on_catalog(Ok(fixture_catalog()), CatalogSource::Cache);
    assert!(!s.on_catalog(Err(NkError::Network("offline".into())), CatalogSource::Network));
    assert!(matches!(s.catalog, LoadState::Ready(_)));
}

#[test]
fn network_failure_without_cache_fails() {
    let mut s = AppState::default();
    assert!(s.on_catalog(Err(NkError::Network("offline".into())), CatalogSource::Network));
    assert!(matches!(s.catalog, LoadState::Failed(_)));
}

#[test]
fn network_refresh_with_only_play_counts_changed_does_not_rebuild() {
    let mut s = AppState::default();
    s.on_catalog(Ok(fixture_catalog()), CatalogSource::Cache);
    let mut fresh = fixture_catalog();
    fresh.setlists[0].play_count += 5;
    assert!(!s.on_catalog(Ok(fresh), CatalogSource::Network));
    match &s.catalog {
        LoadState::Ready(c) => assert_eq!(c.setlists[0].play_count, fixture_catalog().setlists[0].play_count + 5),
        _ => panic!("not ready"),
    }
}

#[test]
fn network_refresh_with_new_title_rebuilds() {
    let mut s = AppState::default();
    s.on_catalog(Ok(fixture_catalog()), CatalogSource::Cache);
    let mut fresh = fixture_catalog();
    fresh.setlists[0].title.push('!');
    assert!(s.on_catalog(Ok(fresh), CatalogSource::Network));
}

#[test]
fn play_list_starts_at_index() {
    let songs = fixture_catalog().setlists[1].songs.clone();
    let mut s = AppState::default();
    let url = s.play_list(songs.clone(), 3).unwrap();
    assert_eq!(url, songs[3].audio_url);
    assert_eq!(s.queue.current_index(), Some(3));
    assert_eq!(s.queue.items().len(), songs.len());
}

#[test]
fn play_list_empty_is_none() {
    let mut s = AppState::default();
    assert!(s.play_list(Vec::new(), 0).is_none());
    assert!(s.play_list(fixture_catalog().setlists[1].songs.clone(), 99).is_none());
}

fn plain_song(n: u32) -> nk_core::models::Song {
    nk_core::models::Song { title: format!("S{n}"), audio_url: format!("https://x/{n}.mp3"), ..Default::default() }
}

#[test]
fn crossfade_due_rules() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2), plain_song(3)], 0);
    s.current_id = 1;
    assert_eq!(s.crossfade_due(1_000, 200_000, 5_000), None);
    assert_eq!(s.crossfade_due(195_500, 200_000, 5_000).as_deref(), Some("https://x/2.mp3"));
    assert_eq!(s.crossfade_due(196_000, 200_000, 5_000), None, "once per load id");
    assert_eq!(s.queue.current_index(), Some(1));
    // Next load: the last song with repeat off has nothing to fade into.
    s.current_id = 2;
    assert_eq!(s.crossfade_due(195_500, 200_000, 5_000).as_deref(), Some("https://x/3.mp3"));
    s.current_id = 3;
    assert_eq!(s.crossfade_due(199_000, 200_000, 5_000), None);
    assert_eq!(s.queue.current_index(), Some(2));
    // Off, too short, unknown duration, radio.
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.current_id = 9;
    assert_eq!(s.crossfade_due(195_500, 200_000, 0), None);
    assert_eq!(s.crossfade_due(7_000, 8_000, 5_000), None);
    assert_eq!(s.crossfade_due(7_000, 0, 5_000), None);
    s.start_radio();
    assert_eq!(s.crossfade_due(195_500, 200_000, 5_000), None);
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn crossfade_starts_early_enough_for_the_output_buffer() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.current_id = 1;
    // Played audio lags decoding by the device buffer and the next track's open: start the
    // fade a second before `duration - fade`.
    assert_eq!(s.crossfade_due(193_900, 200_000, 5_000), None);
    assert_eq!(s.crossfade_due(194_100, 200_000, 5_000).as_deref(), Some("https://x/2.mp3"));
}

#[test]
fn enter_room_keeps_queue() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2), plain_song(3)], 1);
    s.start_radio();
    assert!(s.is_radio());
    s.enter_room();
    assert!(s.is_room());
    assert!(!s.is_radio());
    assert!(s.is_external());
    assert_eq!(s.queue.current_index(), Some(1));
    assert_eq!(s.queue.items().len(), 3);
    s.leave_room();
    assert!(!s.is_room());
    assert!(!s.is_external());
    assert_eq!(s.queue.current_index(), Some(1));
}

#[test]
fn room_ended_holds() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.enter_room();
    s.current_id = 42;
    assert_eq!(s.on_event(&PlayerEvent::Ended { id: 42 }), Action::None);
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn room_error_does_not_advance() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.enter_room();
    s.current_id = 42;
    assert_eq!(
        s.on_event(&PlayerEvent::Error { id: 42, message: "boom".into() }),
        Action::Update
    );
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn skip_in_room_is_none() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.enter_room();
    assert_eq!(s.skip(true), None);
    assert_eq!(s.skip(false), None);
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn no_crossfade_in_room() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.current_id = 1;
    s.enter_room();
    assert_eq!(s.crossfade_due(195_500, 200_000, 5_000), None);
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn enqueue_never_starts_in_room() {
    let mut s = AppState::default();
    s.enter_room();
    assert_eq!(s.enqueue(plain_song(1), false, false), None);
    assert_eq!(s.enqueue(plain_song(2), true, false), None);
    assert!(s.is_room());
}

#[test]
fn play_queued_leaves_room() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2)], 0);
    s.enter_room();
    assert_eq!(s.play_queued(1).as_deref(), Some("https://x/2.mp3"));
    assert!(!s.is_room());
    assert!(!s.is_external());
    // Also verify play_list leaves room.
    s.enter_room();
    assert!(s.play_list(vec![plain_song(3)], 0).is_some());
    assert!(!s.is_room());
}

#[test]
fn start_radio_leaves_room() {
    let mut s = AppState::default();
    s.enter_room();
    let _ = s.start_radio();
    assert!(s.is_radio());
    assert!(!s.is_room());
    assert!(s.is_external());
}

#[test]
fn queue_rows_in_room_lists_current_first() {
    let mut s = AppState::default();
    s.play_list(vec![plain_song(1), plain_song(2), plain_song(3)], 1);
    assert_eq!(s.queue_rows(), vec![2]);
    s.enter_room();
    assert_eq!(s.queue_rows(), vec![1, 2]);
}
