use nk_core::listen::*;
use nk_core::models::Song;
use serde_json::{json, Value};

fn v(frame: &str) -> Value {
    serde_json::from_str(frame).unwrap()
}

fn song(id: Option<&str>, cover_artists: &str, artist: &str) -> Song {
    Song {
        server_id: id.map(str::to_owned),
        title: "T".into(),
        artist: artist.into(),
        cover_artists: cover_artists.into(),
        cover_url: Some("https://img.example/x".into()),
        audio_url: "https://storage.example/a%20b.mp3".into(),
        duration_ms: 61_500,
        ..Default::default()
    }
}

#[test]
fn play_has_no_payload() {
    assert_eq!(v(&Command::Play.to_frame()), json!({"type":"Play"}));
    assert_eq!(v(&Command::CloseRoom.to_frame()), json!({"type":"CloseRoom"}));
    assert_eq!(v(&Command::ListenerSkipNext.to_frame()), json!({"type":"ListenerSkipNext"}));
}

#[test]
fn seek_is_seconds() {
    assert_eq!(v(&Command::Seek(83.5).to_frame()), json!({"type":"Seek","payload":83.5}));
}

#[test]
fn string_payloads() {
    assert_eq!(v(&Command::RemoveSong("s1".into()).to_frame()), json!({"type":"RemoveSong","payload":"s1"}));
    assert_eq!(v(&Command::KickUser("u9".into()).to_frame()), json!({"type":"KickUser","payload":"u9"}));
    assert_eq!(v(&Command::PlaySongAt("s2".into()).to_frame()), json!({"type":"PlaySongAt","payload":"s2"}));
    assert_eq!(v(&Command::PrioritizeSong("s3".into()).to_frame()), json!({"type":"PrioritizeSong","payload":"s3"}));
    assert_eq!(v(&Command::DemoteCoHost("u2".into()).to_frame()), json!({"type":"DemoteCoHost","payload":"u2"}));
}

#[test]
fn reorder_shape() {
    let f = Command::ReorderQueue { song_id: "s1".into(), new_order: 2 }.to_frame();
    assert_eq!(v(&f), json!({"type":"ReorderQueue","payload":{"songId":"s1","newOrder":2}}));
}

#[test]
fn repeat_is_string() {
    assert_eq!(v(&Command::SetRepeatMode(RepeatMode::One).to_frame()), json!({"type":"SetRepeatMode","payload":"One"}));
    assert_eq!(v(&Command::SetRepeatMode(RepeatMode::Off).to_frame()), json!({"type":"SetRepeatMode","payload":"Off"}));
}

#[test]
fn repeat_from_wire_ignores_case() {
    assert_eq!(RepeatMode::from_wire("all"), Some(RepeatMode::All));
    assert_eq!(RepeatMode::from_wire("One"), Some(RepeatMode::One));
    assert_eq!(RepeatMode::from_wire("x"), None);
}

#[test]
fn settings_shape() {
    let s = RoomSettings { public: false, max_listeners: 20, listeners_add: true, listeners_control: false };
    assert_eq!(
        v(&Command::UpdateRoomSettings(s).to_frame()),
        json!({"type":"UpdateRoomSettings","payload":{"isPublic":false,"maxListeners":20,"allowListenerAddSongs":true,"allowListenerSongCommands":false}})
    );
}

#[test]
fn report_shape() {
    let f = Command::ReportPosition { position_secs: 12.0, playing: true }.to_frame();
    assert_eq!(v(&f), json!({"type":"ReportPosition","payload":{"positionSeconds":12.0,"isPlaying":true}}));
}

#[test]
fn queue_item_from_song() {
    let item = QueueItem::from_song(&song(Some("s1"), "A, B", "O"), 3).unwrap();
    assert_eq!(
        item.to_json(),
        json!({"songId":"s1","title":"T","audioUrl":"https://storage.example/a%20b.mp3","hlsUrl":null,
               "coverUrl":"https://img.example/x","coverMedia":null,"artists":["A","B"],"duration":61.5,"order":3})
    );
}

#[test]
fn queue_item_artists_fall_back_to_original() {
    let item = QueueItem::from_song(&song(Some("s1"), "", "O"), 0).unwrap();
    assert_eq!(item.artists, vec!["O".to_string()]);
}

#[test]
fn queue_item_needs_server_id() {
    assert!(QueueItem::from_song(&song(None, "A", "O"), 0).is_none());
}

#[test]
fn add_song_carries_item() {
    let item = QueueItem::from_song(&song(Some("s1"), "A", "O"), 4).unwrap();
    let f = v(&Command::AddSong(item).to_frame());
    assert_eq!(f["type"], "AddSong");
    assert_eq!(f["payload"]["songId"], "s1");
    assert_eq!(f["payload"]["order"], 4);
}

#[test]
fn set_playlist_is_array() {
    let a = QueueItem::from_song(&song(Some("s1"), "A", "O"), 0).unwrap();
    let b = QueueItem::from_song(&song(Some("s2"), "A", "O"), 1).unwrap();
    let f = v(&Command::SetPlaylist(vec![a, b]).to_frame());
    assert_eq!(f["type"], "SetPlaylist");
    let arr = f["payload"].as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["songId"], "s1");
    assert_eq!(arr[1]["order"], 1);
}

#[test]
fn settings_omit_unknown_max_listeners() {
    let s = RoomSettings { public: true, max_listeners: 0, listeners_add: false, listeners_control: true };
    assert_eq!(
        v(&Command::UpdateRoomSettings(s).to_frame()),
        json!({"type":"UpdateRoomSettings","payload":{"isPublic":true,"allowListenerAddSongs":false,"allowListenerSongCommands":true}})
    );
}
