use nk_logic::state::{listeners_label, radio_pause_stops, Action, AppState, RadioPoll};
use nk_audio::engine::PlayerEvent;
use nk_core::api::radio::{RadioState, STREAM_URL};
use nk_core::models::Song;
use nk_core::NkError;
use std::time::Duration;

fn song(n: u32) -> Song {
    Song { title: format!("S{n}"), audio_url: format!("https://x/{n}.mp3"), ..Default::default() }
}

fn ended(id: u64) -> PlayerEvent {
    PlayerEvent::Ended { id }
}

fn error(id: u64) -> PlayerEvent {
    PlayerEvent::Error { id, message: "drop".into() }
}

#[test]
fn radio_drop_reconnects_with_backoff_then_gives_up() {
    let mut s = AppState::default();
    assert_eq!(s.start_radio(), STREAM_URL);
    assert!(s.is_radio());
    s.current_id = 7;
    let secs = |a: Action| match a {
        Action::Reconnect(d) => d,
        other => panic!("expected Reconnect, got {other:?}"),
    };
    assert_eq!(secs(s.on_event(&ended(7))), Duration::from_secs(1));
    assert_eq!(secs(s.on_event(&error(7))), Duration::from_secs(2));
    // Back on air: the count starts over.
    assert_eq!(s.on_event(&PlayerEvent::Position { id: 7, ms: 10_000, duration_ms: None }), Action::Update);
    assert_eq!(secs(s.on_event(&ended(7))), Duration::from_secs(1));
    assert_eq!(secs(s.on_event(&ended(7))), Duration::from_secs(2));
    assert_eq!(secs(s.on_event(&error(7))), Duration::from_secs(4));
    assert_eq!(secs(s.on_event(&ended(7))), Duration::from_secs(8));
    assert_eq!(secs(s.on_event(&ended(7))), Duration::from_secs(15));
    assert!(!s.radio_gave_up());
    assert_eq!(s.on_event(&ended(7)), Action::Advance(None));
    assert!(s.radio_gave_up());
    assert_eq!(s.on_event(&ended(3)), Action::None);
}

#[test]
fn radio_pause_means_stop() {
    assert!(radio_pause_stops());
    let mut s = AppState::default();
    s.start_radio();
    s.current_id = 1;
    for _ in 0..6 {
        s.on_event(&ended(1));
    }
    assert!(s.radio_gave_up());
    s.start_radio();
    assert!(!s.radio_gave_up());
    assert_eq!(s.on_event(&ended(1)), Action::Reconnect(Duration::from_secs(1)));
}

#[test]
fn playing_a_list_leaves_radio_mode() {
    let mut s = AppState::default();
    s.start_radio();
    assert_eq!(s.play_list(vec![song(1)], 0).as_deref(), Some("https://x/1.mp3"));
    assert!(!s.is_radio());
    assert_eq!(s.skip(true), None);
    s.current_id = 4;
    // Queue rules again: a one-song queue ends instead of reconnecting.
    assert_eq!(s.on_event(&ended(4)), Action::Advance(None));
}

#[test]
fn skip_does_nothing_in_radio() {
    let mut s = AppState::default();
    s.play_list(vec![song(1), song(2), song(3)], 1);
    s.start_radio();
    assert_eq!(s.skip(true), None);
    assert_eq!(s.skip(false), None);
    assert_eq!(s.queue.current_index(), Some(1));
    s.stop_radio();
    assert!(!s.is_radio());
    assert_eq!(s.skip(true).as_deref(), Some("https://x/3.mp3"));
}

fn named(name: &str) -> RadioState {
    RadioState { playlist_name: name.into(), ..Default::default() }
}

#[test]
fn stale_poll_is_dropped() {
    let mut p = RadioPoll::default();
    let t1 = p.begin();
    let t2 = p.begin();
    assert!(p.on_result(t2, Ok(named("a"))));
    assert!(!p.on_result(t1, Ok(named("b"))));
    assert_eq!(p.last, Some(named("a")));
    assert_eq!(p.error, None);
    let t3 = p.begin();
    assert!(p.on_result(t3, Err(NkError::Http(503))));
    assert_eq!(p.last, Some(named("a")));
    assert!(p.error.as_deref().is_some_and(|e| e.starts_with("Radio unavailable: ")));
    let t4 = p.begin();
    assert!(p.on_result(t4, Ok(named("c"))));
    assert_eq!(p.error, None);
}

#[test]
fn listeners_label_plural() {
    assert_eq!(listeners_label(1), "1 listener");
    assert_eq!(listeners_label(0), "0 listeners");
    assert_eq!(listeners_label(24), "24 listeners");
}

#[test]
fn events_after_pause_are_ignored() {
    let mut s = AppState::default();
    s.start_radio();
    s.current_id = 5;
    s.detach();
    assert_eq!(s.on_event(&PlayerEvent::Playing { id: 5 }), Action::None);
    assert_eq!(s.on_event(&error(5)), Action::None);
    assert!(s.is_radio());
}

#[test]
fn events_after_stop_do_not_advance_the_queue() {
    let mut s = AppState::default();
    s.play_list(vec![song(1), song(2)], 0);
    s.start_radio();
    s.current_id = 5;
    s.stop_radio();
    s.detach();
    assert_eq!(s.on_event(&error(5)), Action::None);
    assert_eq!(s.queue.current_index(), Some(0));
}

#[test]
fn only_sustained_playback_resets_reconnects() {
    let mut s = AppState::default();
    s.start_radio();
    s.current_id = 2;
    assert_eq!(s.on_event(&ended(2)), Action::Reconnect(Duration::from_secs(1)));
    // Connected, but dropped again within a second: keep backing off.
    s.on_event(&PlayerEvent::Playing { id: 2 });
    s.on_event(&PlayerEvent::Position { id: 2, ms: 1_000, duration_ms: None });
    assert_eq!(s.on_event(&ended(2)), Action::Reconnect(Duration::from_secs(2)));
    s.on_event(&PlayerEvent::Position { id: 2, ms: 6_000, duration_ms: None });
    assert_eq!(s.on_event(&ended(2)), Action::Reconnect(Duration::from_secs(1)));
}

#[test]
fn timer_poll_waits_for_the_one_in_flight() {
    let mut p = RadioPoll::default();
    let t1 = p.begin_if_idle().unwrap();
    assert_eq!(p.begin_if_idle(), None);
    assert!(p.on_result(t1, Ok(named("a"))));
    let t2 = p.begin_if_idle().unwrap();
    // A forced poll (screen entered, Retry) still supersedes.
    let t3 = p.begin();
    assert!(!p.on_result(t2, Ok(named("b"))));
    assert!(p.on_result(t3, Ok(named("c"))));
    assert!(p.begin_if_idle().is_some());
}
