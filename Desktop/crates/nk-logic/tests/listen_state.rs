use nk_logic::listen_state::{decide, on_loaded, Local, SyncAction, MAX_DRIFT_MS};
use nk_core::listen::{Playback, RoomSong};

fn room_song(item_id: &str, duration_ms: u64) -> RoomSong {
    RoomSong {
        queue_item_id: item_id.into(),
        song_id: format!("song-{item_id}"),
        title: format!("Track {item_id}"),
        audio_url: format!("https://storage.neurokaraoke.com/audio/{item_id}.m4a"),
        cover_url: None,
        artists: vec!["Neuro-sama".into()],
        duration_ms,
        order: 0,
    }
}

fn sync_of(item_id: &str, position_ms: u64, playing: bool) -> Playback {
    Playback {
        song: Some(room_song(item_id, 360_000)),
        position_ms,
        playing,
    }
}

fn local_playing(item: &str, position_ms: u64) -> Local {
    Local {
        item: Some(item.into()),
        position_ms,
        playing: true,
        loading: false,
        ended: false,
        paused_by_user: false,
        prev_sync: None,
        leader: false,
    }
}

#[test]
fn no_song_stops() {
    let sync = Playback { song: None, position_ms: 0, playing: false };
    assert_eq!(decide(&sync, 0, &local_playing("qi-1", 10_000)), SyncAction::Stop);
}

#[test]
fn new_item_loads_at_estimate() {
    let sync = sync_of("qi-2", 10_000, true);
    assert_eq!(
        decide(&sync, 1_500, &local_playing("qi-1", 50_000)),
        SyncAction::Load {
            url: "https://storage.neurokaraoke.com/audio/qi-2.m4a".into(),
            at_ms: 11_500,
            play: true,
        }
    );
}

#[test]
fn user_paused_new_item_loads_paused() {
    let sync = sync_of("qi-2", 10_000, true);
    let mut local = local_playing("qi-1", 50_000);
    local.playing = false;
    local.paused_by_user = true;
    assert_eq!(
        decide(&sync, 1_500, &local),
        SyncAction::Load {
            url: "https://storage.neurokaraoke.com/audio/qi-2.m4a".into(),
            at_ms: 11_500,
            play: false,
        }
    );
}

#[test]
fn same_item_small_drift_does_nothing() {
    assert_eq!(MAX_DRIFT_MS, 3_000);
    let sync = sync_of("qi-1", 100_000, true);
    assert_eq!(decide(&sync, 0, &local_playing("qi-1", 98_000)), SyncAction::Nothing);
    assert_eq!(decide(&sync, 0, &local_playing("qi-1", 102_000)), SyncAction::Nothing);
}

#[test]
fn drift_over_threshold_seeks() {
    let sync = sync_of("qi-1", 100_000, true);
    assert_eq!(decide(&sync, 1_000, &local_playing("qi-1", 95_000)), SyncAction::Seek(101_000));
}

#[test]
fn same_item_far_behind_seeks_back() {
    let sync = sync_of("qi-1", 2_000, true);
    assert_eq!(decide(&sync, 0, &local_playing("qi-1", 300_000)), SyncAction::Seek(2_000));
}

#[test]
fn ended_same_item_reloads() {
    let sync = sync_of("qi-1", 2_000, true);
    let mut local = local_playing("qi-1", 360_000);
    local.playing = false;
    local.ended = true;
    assert_eq!(
        decide(&sync, 0, &local),
        SyncAction::Load {
            url: "https://storage.neurokaraoke.com/audio/qi-1.m4a".into(),
            at_ms: 2_000,
            play: true,
        }
    );
}

#[test]
fn ended_near_song_end_holds() {
    let sync = sync_of("qi-1", 359_000, true);
    let mut local = local_playing("qi-1", 360_000);
    local.playing = false;
    local.ended = true;
    assert_eq!(decide(&sync, 2_000, &local), SyncAction::Nothing);
}

#[test]
fn room_paused_pauses() {
    let sync = sync_of("qi-1", 40_000, false);
    assert_eq!(decide(&sync, 5_000, &local_playing("qi-1", 40_000)), SyncAction::Pause);
    let mut already_paused = local_playing("qi-1", 40_000);
    already_paused.playing = false;
    assert_eq!(decide(&sync, 5_000, &already_paused), SyncAction::Nothing);
}

#[test]
fn room_resumes_plays() {
    let sync = sync_of("qi-1", 40_000, true);
    let mut local = local_playing("qi-1", 40_000);
    local.playing = false;
    assert_eq!(decide(&sync, 500, &local), SyncAction::Play);
}

#[test]
fn user_paused_never_seeks_or_plays() {
    let sync = sync_of("qi-1", 100_000, true);
    let mut local = local_playing("qi-1", 10_000);
    local.playing = false;
    local.paused_by_user = true;
    assert_eq!(decide(&sync, 0, &local), SyncAction::Nothing);
}

#[test]
fn loading_ignores_drift() {
    let sync = sync_of("qi-1", 100_000, true);
    let mut local = local_playing("qi-1", 0);
    local.loading = true;
    assert_eq!(decide(&sync, 0, &local), SyncAction::Nothing);
}

#[test]
fn stale_restart_burst_ignored() {
    let sync = sync_of("qi-1", 400, true);
    let mut local = local_playing("qi-1", 200_000);
    local.prev_sync = Some((200_000, 500));
    assert_eq!(decide(&sync, 0, &local), SyncAction::Nothing);
}

#[test]
fn restart_after_gap_seeks() {
    let sync = sync_of("qi-1", 400, true);
    let mut local = local_playing("qi-1", 200_000);
    local.prev_sync = Some((200_000, 10_000));
    assert_eq!(decide(&sync, 0, &local), SyncAction::Seek(400));
}

#[test]
fn pending_target_applies_after_load() {
    let mut pending = Some(5_000);
    assert_eq!(on_loaded(&mut pending), Some(5_000));
    assert_eq!(on_loaded(&mut pending), None);
}

fn leader(item: &str, position_ms: u64, playing: bool) -> Local {
    Local { leader: true, playing, ..local_playing(item, position_ms) }
}

#[test]
fn leader_never_seeks_on_drift() {
    let sync = sync_of("qi-1", 100_000, true);
    assert_eq!(decide(&sync, 0, &leader("qi-1", 110_000, true)), SyncAction::Nothing);
    assert_eq!(decide(&sync, 0, &leader("qi-1", 90_000, true)), SyncAction::Nothing);
}

#[test]
fn leader_follows_pause() {
    let sync = sync_of("qi-1", 100_000, false);
    assert_eq!(decide(&sync, 0, &leader("qi-1", 100_000, true)), SyncAction::Pause);
}

#[test]
fn leader_follows_play_even_after_own_pause_flag() {
    let sync = sync_of("qi-1", 100_000, true);
    let l = Local { paused_by_user: true, ..leader("qi-1", 100_000, false) };
    assert_eq!(decide(&sync, 0, &l), SyncAction::Play);
}

#[test]
fn leader_loads_new_song() {
    let sync = sync_of("qi-2", 0, true);
    assert_eq!(
        decide(&sync, 0, &leader("qi-1", 50_000, true)),
        SyncAction::Load { url: "https://storage.neurokaraoke.com/audio/qi-2.m4a".into(), at_ms: 0, play: true }
    );
}

#[test]
fn leader_restarts_same_song_after_end() {
    // Repeat One: our song ended and the room restarts the same item at 0.
    let sync = sync_of("qi-1", 0, true);
    let l = Local { ended: true, playing: false, ..leader("qi-1", 360_000, false) };
    assert_eq!(
        decide(&sync, 0, &l),
        SyncAction::Load { url: "https://storage.neurokaraoke.com/audio/qi-1.m4a".into(), at_ms: 0, play: true }
    );
}

#[test]
fn leader_holds_after_end_while_room_is_at_the_end() {
    let sync = sync_of("qi-1", 359_000, true);
    let l = Local { ended: true, playing: false, ..leader("qi-1", 360_000, false) };
    assert_eq!(decide(&sync, 0, &l), SyncAction::Nothing);
}
