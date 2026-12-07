use nk_logic::listen_host::*;
use nk_core::listen::{RepeatMode, Room, RoomSettings, RoomSong};

fn room(host: &str, co: &[&str]) -> Room {
    Room { host_user_id: host.into(), co_hosts: co.iter().map(|s| s.to_string()).collect(), ..Default::default() }
}

#[test]
fn role_matches_either_id() {
    assert_eq!(role(&room("p9", &[]), &["j1", "p9"]), Role::Host);
    assert_eq!(role(&room("j1", &[]), &["j1", "p9"]), Role::Host);
}

#[test]
fn empty_ids_never_match() {
    assert_eq!(role(&room("", &[""]), &[""]), Role::Listener);
}

#[test]
fn cohost_from_list() {
    assert_eq!(role(&room("h", &["a", "me"]), &["me"]), Role::CoHost);
}

#[test]
fn listener_default() {
    assert_eq!(role(&room("h", &["a"]), &["me"]), Role::Listener);
}

fn flags(add: bool, control: bool) -> RoomSettings {
    RoomSettings { public: true, max_listeners: 0, listeners_add: add, listeners_control: control }
}

#[test]
fn controls_host_all() {
    let c = controls(Role::Host, &flags(false, false));
    assert!(c.transport && c.edit_queue && c.add && c.play_now && c.skip && c.manage_people && c.settings && c.close);
}

#[test]
fn controls_cohost_no_people() {
    let c = controls(Role::CoHost, &flags(false, false));
    assert!(c.transport && c.edit_queue && c.add && c.play_now && c.skip);
    assert!(!c.manage_people && !c.settings && !c.close);
}

#[test]
fn controls_listener_follows_flags() {
    let none = controls(Role::Listener, &flags(false, false));
    assert_eq!(none, Controls::default());
    let c = controls(Role::Listener, &flags(true, true));
    assert!(c.add && c.play_now && c.skip);
    assert!(!c.transport && !c.edit_queue && !c.manage_people && !c.settings && !c.close);
}

#[test]
fn report_first_then_quiet() {
    let mut g = ReportGate::default();
    assert!(g.due(0, true));
    assert!(!g.due(5_000, true));
    assert!(g.due(12_000, true));
    assert!(!g.due(17_000, true));
}

#[test]
fn report_on_pause() {
    let mut g = ReportGate::default();
    assert!(g.due(1_000, true));
    assert!(g.due(2_000, false));
}

#[test]
fn report_on_backwards_jump() {
    let mut g = ReportGate::default();
    assert!(g.due(60_000, true));
    assert!(g.due(10_000, true));
}

#[test]
fn report_force() {
    let mut g = ReportGate::default();
    assert!(g.due(0, true));
    g.force();
    assert!(g.due(1_000, true));
    assert!(!g.due(2_000, true));
}

#[test]
fn advance_retries_three_times() {
    let mut a = Advance::default();
    assert!(a.on_end("qi-1", 0));
    assert!(!a.tick(1_000));
    assert!(a.tick(2_000));
    assert!(!a.tick(3_000));
    assert!(a.tick(4_000));
    assert!(!a.tick(6_000));
    assert!(!a.tick(60_000));
}

#[test]
fn advance_stops_on_new_song() {
    let mut a = Advance::default();
    assert!(a.on_end("qi-1", 0));
    a.on_sync(Some("qi-1"));
    assert!(a.tick(2_000), "same song: keep retrying");
    a.on_sync(Some("qi-2"));
    assert!(!a.tick(10_000));
}

#[test]
fn advance_idle_never_sends() {
    let mut a = Advance::default();
    assert!(!a.tick(5_000));
}

#[test]
fn advance_same_end_twice_does_not_restart() {
    let mut a = Advance::default();
    assert!(a.on_end("qi-1", 0));
    assert!(!a.on_end("qi-1", 500));
}

fn rs(song_id: &str) -> RoomSong {
    RoomSong { song_id: song_id.into(), ..Default::default() }
}

#[test]
fn in_queue_by_song_id() {
    let q = vec![rs("a"), rs("b")];
    assert!(in_queue(&q, "b"));
    assert!(!in_queue(&q, "c"));
    assert!(!in_queue(&q, ""));
}

#[test]
fn next_repeat_cycles() {
    assert_eq!(next_repeat(RepeatMode::Off), RepeatMode::All);
    assert_eq!(next_repeat(RepeatMode::All), RepeatMode::One);
    assert_eq!(next_repeat(RepeatMode::One), RepeatMode::Off);
}

fn song(id: Option<&str>) -> nk_core::models::Song {
    nk_core::models::Song {
        server_id: id.map(str::to_owned),
        title: "T".into(),
        audio_url: "https://storage.example/a.mp3".into(),
        ..Default::default()
    }
}

#[test]
fn queue_items_number_kept_songs_in_order() {
    let items = queue_items(&[song(Some("a")), song(None), song(Some("c"))]);
    let got: Vec<(String, u32)> = items.iter().map(|i| (i.song_id.clone(), i.order)).collect();
    assert_eq!(got, vec![("a".to_string(), 0), ("c".to_string(), 1)]);
}

#[test]
fn guard_only_for_joined_host() {
    assert!(guard_needed(Role::Host, true));
    assert!(!guard_needed(Role::Host, false));
    assert!(!guard_needed(Role::CoHost, true));
    assert!(!guard_needed(Role::Listener, true));
}

#[test]
fn room_name_limits() {
    assert!(!room_name_ok(""));
    assert!(!room_name_ok("   "));
    assert!(room_name_ok("  Friday night  "));
    assert!(room_name_ok(&"a".repeat(50)));
    assert!(!room_name_ok(&"a".repeat(51)));
    assert!(room_name_ok(&"é".repeat(50)), "limit counts characters, not bytes");
}

#[test]
fn merge_playlists_dedupes_and_keeps_order() {
    let merged = merge_playlists(vec![
        vec![song(Some("a")), song(None), song(Some("b"))],
        vec![song(Some("b")), song(Some("c"))],
    ]);
    let ids: Vec<&str> = merged.iter().map(|s| s.server_id.as_deref().unwrap()).collect();
    assert_eq!(ids, vec!["a", "b", "c"]);
}

fn ordered(orders: &[u32]) -> Vec<RoomSong> {
    orders.iter().map(|&o| RoomSong { song_id: format!("s{o}"), order: o, ..Default::default() }).collect()
}

#[test]
fn move_targets_use_server_order() {
    let q = ordered(&[4, 5, 6]);
    assert_eq!(move_targets(&q, 1), (Some(4), Some(6)));
}

#[test]
fn move_targets_none_at_the_ends() {
    let q = ordered(&[0, 1, 2]);
    assert_eq!(move_targets(&q, 0), (None, Some(1)));
    assert_eq!(move_targets(&q, 2), (Some(1), None));
    assert_eq!(move_targets(&q, 3), (None, None));
    assert_eq!(move_targets(&ordered(&[0]), 0), (None, None));
}

#[test]
fn repeat_index_matches_the_player_bar() {
    assert_eq!(repeat_index(RepeatMode::Off), 0);
    assert_eq!(repeat_index(RepeatMode::One), 1);
    assert_eq!(repeat_index(RepeatMode::All), 2);
}

#[test]
fn advance_restarts_after_same_item_reload() {
    let mut a = Advance::default();
    assert!(a.on_end("qi-1", 0));
    a.on_load();
    assert!(!a.tick(5_000), "a reload ends the run: no resends");
    assert!(a.on_end("qi-1", 60_000), "the same item ending again sends again");
}

#[test]
fn advance_failed_send_is_not_counted() {
    let mut a = Advance::default();
    assert!(a.on_end("qi-1", 0));
    a.send_failed();
    assert!(a.tick(2_000));
    assert!(a.tick(4_000));
    assert!(a.tick(6_000));
    assert!(!a.tick(8_000));
}

#[test]
fn ids_match_ignoring_case() {
    assert_eq!(role(&room("AbC-1", &[]), &["abc-1"]), Role::Host);
    assert_eq!(role(&room("h", &["CO-9"]), &["co-9"]), Role::CoHost);
    assert!(in_queue(&[rs("Song-A")], "song-a"));
}

#[test]
fn merge_dedupes_ignoring_case() {
    let s = |id: &str| nk_core::models::Song { server_id: Some(id.into()), ..Default::default() };
    let merged = merge_playlists(vec![vec![s("A1")], vec![s("a1"), s("b2")]]);
    assert_eq!(merged.iter().map(|x| x.server_id.clone().unwrap()).collect::<Vec<_>>(), vec!["A1", "b2"]);
}
