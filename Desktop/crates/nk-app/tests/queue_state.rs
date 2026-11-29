use nk_app::state::{playing_row, AppState};
use nk_core::models::Song;

fn song(n: u32) -> Song {
    Song { title: format!("Song {n}"), audio_url: format!("https://x/{n}.mp3"), ..Default::default() }
}
fn songs(n: u32) -> Vec<Song> { (0..n).map(song).collect() }

#[test]
fn enqueue_into_empty_queue_starts_it_when_idle() {
    let mut s = AppState::default();
    assert_eq!(s.enqueue(song(7), true, false).as_deref(), Some("https://x/7.mp3"));
    assert_eq!(s.queue.current().map(|x| x.title.as_str()), Some("Song 7"));
}

#[test]
fn enqueue_after_the_queue_finished_starts_the_added_song() {
    let mut s = AppState::default();
    s.play_list(songs(2), 1); // last song, then it ended
    assert_eq!(s.enqueue(song(9), false, false).as_deref(), Some("https://x/9.mp3"));
}

#[test]
fn enqueue_while_stopped_mid_queue_keeps_the_rest() {
    let mut s = AppState::default();
    s.play_list(songs(5), 1); // stopped (e.g. radio stopped) with 3 songs left
    assert_eq!(s.enqueue(song(9), false, false), None);
    assert_eq!(s.queue.current_index(), Some(1));
    assert_eq!(s.queue.upcoming().len(), 4);
}

#[test]
fn enqueue_while_playing_never_starts() {
    let mut s = AppState::default();
    s.play_list(songs(2), 1);
    assert_eq!(s.enqueue(song(9), true, true), None);
}

#[test]
fn enqueue_on_the_radio_with_empty_queue_is_listed() {
    let mut s = AppState::default();
    s.start_radio();
    assert_eq!(s.enqueue(song(9), true, true), None);
    let rows: Vec<_> = s.queue_rows().iter().map(|&i| s.queue.items()[i].title.clone()).collect();
    assert_eq!(rows, vec!["Song 9"]);
}

#[test]
fn queue_rows_on_the_radio_start_with_the_paused_queue_song() {
    let mut s = AppState::default();
    s.play_list(songs(3), 1);
    s.start_radio();
    assert_eq!(s.queue_rows(), vec![1, 2]);
}

#[test]
fn queue_rows_off_the_radio_are_upcoming() {
    let mut s = AppState::default();
    s.play_list(songs(3), 1);
    assert_eq!(s.queue_rows(), vec![2]);
}

#[test]
fn enqueue_next_goes_after_current() {
    let mut s = AppState::default();
    s.play_list(songs(3), 0);
    s.enqueue(song(9), true, true);
    assert_eq!(s.skip(true).as_deref(), Some("https://x/9.mp3"));
}

#[test]
fn enqueue_last_goes_to_the_end() {
    let mut s = AppState::default();
    s.play_list(songs(2), 0);
    s.enqueue(song(9), false, true);
    let up: Vec<_> = s.queue.upcoming().iter().map(|&i| s.queue.items()[i].title.clone()).collect();
    assert_eq!(up, vec!["Song 1", "Song 9"]);
}

#[test]
fn play_queued_jumps_and_returns_url() {
    let mut s = AppState::default();
    s.play_list(songs(4), 0);
    assert_eq!(s.play_queued(2).as_deref(), Some("https://x/2.mp3"));
    assert_eq!(s.queue.current_index(), Some(2));
}

#[test]
fn play_queued_leaves_the_radio() {
    let mut s = AppState::default();
    s.play_list(songs(3), 0);
    s.start_radio();
    assert!(s.play_queued(1).is_some());
    assert!(!s.is_radio());
}

#[test]
fn play_queued_out_of_range_is_none() {
    let mut s = AppState::default();
    s.play_list(songs(2), 0);
    s.start_radio();
    assert_eq!(s.play_queued(9), None);
    assert!(s.is_radio());
}

#[test]
fn playing_row_matches_by_audio_url() {
    let list = songs(4);
    assert_eq!(playing_row(&list, Some(&song(2))), Some(2));
    assert_eq!(playing_row(&list, Some(&song(8))), None);
    assert_eq!(playing_row(&list, None), None);
}

#[test]
fn clicking_the_loaded_song_keeps_it_playing() {
    use nk_app::state::keeps_playing;
    // The clicked row is the song already loaded: no reload (it would restart from 0:00).
    assert!(keeps_playing(true, Some("https://a/song.mp3"), "https://a/song.mp3"));
    // A different song, nothing loaded, or the track already finished: load it.
    assert!(!keeps_playing(true, Some("https://a/song.mp3"), "https://a/other.mp3"));
    assert!(!keeps_playing(true, None, "https://a/song.mp3"));
    assert!(!keeps_playing(false, Some("https://a/song.mp3"), "https://a/song.mp3"));
}
