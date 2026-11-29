use nk_core::chat::Identity;
use nk_core::listen::*;
use nk_core::models::Singer;

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/listen/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

#[test]
fn parses_room_state() {
    let Some(ListenEvent::State { room, queue, listeners, playback, .. }) = parse_event(&fx("room_state.json")) else {
        panic!("expected State");
    };
    assert_eq!(room.id, "room-001");
    assert_eq!(room.name, "Host's test room");
    assert_eq!(room.invite_code, "PN2VJD");
    assert_eq!(room.host_name, "Host");
    assert_eq!(room.host_avatar.as_deref(), Some("https://images.neurokaraoke.com/avatar/host.webp"));
    assert_eq!(room.listener_count, 3);
    assert_eq!(room.now_title.as_deref(), Some("Sample Track One"));
    assert_eq!(queue.len(), 2);
    assert_eq!(listeners.len(), 2);
    assert!(listeners[0].is_host);
    assert_eq!(listeners[0].display_name, "Host");
    assert_eq!(playback.position_ms, 115_994);
    assert!(playback.playing);
    let song = playback.song.as_ref().expect("nowPlaying song");
    assert_eq!(song.queue_item_id, "qi-1");
    assert_eq!(song.song_id, "song-101");
    assert_eq!(song.title, "Sample Track One");
    assert!(song.audio_url.ends_with(".m4a"), "{}", song.audio_url);
    assert_eq!(song.duration_ms, 655_000);

    let model = song.to_song();
    assert_eq!(model.server_id.as_deref(), Some("song-101"));
    assert_eq!(model.singer, Singer::Neuro);
}

#[test]
fn parses_playback_sync() {
    let Some(ListenEvent::Sync(p)) = parse_event(&fx("playback_sync.json")) else {
        panic!("expected Sync");
    };
    assert_eq!(p.position_ms, 126_250);
    assert!(p.playing);
    let song = p.song.expect("song");
    assert_eq!(song.queue_item_id, "qi-1");
    assert_eq!(song.duration_ms, 655_000);
}

#[test]
fn null_now_playing_is_no_song() {
    let Some(ListenEvent::Sync(p)) = parse_event(&fx("playback_sync_empty.json")) else {
        panic!("expected Sync");
    };
    assert_eq!(p.song, None);
    assert!(!p.playing);
    assert_eq!(p.position_ms, 0);
}

#[test]
fn parses_queue_updated() {
    let Some(ListenEvent::Queue(q)) = parse_event(&fx("queue_updated.json")) else {
        panic!("expected Queue");
    };
    assert_eq!(q.len(), 2);
    assert_eq!(q[0].queue_item_id, "qi-2");
    assert_eq!(q[0].cover_url, None);
    assert_eq!(q[0].to_song().singer, Singer::Evil);
    assert_eq!(q[1].queue_item_id, "qi-3");
    assert_eq!((q[0].order, q[1].order), (0, 1));
    assert!(q[1].cover_url.as_deref().unwrap().ends_with("/covers/sample-three.webp"));
    assert_eq!(q[1].to_song().singer, Singer::Duet);
}

#[test]
fn parses_listener_count() {
    assert_eq!(parse_event(r#"{"type":"ListenerCount","payload":2}"#), Some(ListenEvent::Listeners(2)));
}

#[test]
fn kicked_and_closed() {
    assert_eq!(
        parse_event(r#"{"type":"Kicked","payload":"You have been removed from the room"}"#),
        Some(ListenEvent::Kicked)
    );
    assert_eq!(parse_event(r#"{"type":"RoomClosed","payload":null}"#), Some(ListenEvent::Closed));
}

#[test]
fn parses_room_chat_and_listeners() {
    let hist = r#"{"type":"ReceiveMessageHistory","payload":[{"id":"m1","userId":"u1","displayName":"Host","content":"hello :wave:","timestamp":"2026-11-25T12:00:00Z","isSystem":false,"isAdmin":true,"userLevel":10},{"id":"m2","userId":"system","displayName":"System","content":"Host paused playback","timestamp":"2026-11-25T12:01:00Z","isSystem":true}]}"#;
    let Some(ListenEvent::ChatHistory(msgs)) = parse_event(hist) else { panic!("expected ChatHistory") };
    assert_eq!(msgs.len(), 2);
    assert!(!msgs[0].is_system && msgs[0].is_admin);
    assert!(msgs[1].is_system && msgs[1].content == "Host paused playback");

    let msg = r#"{"type":"ReceiveMessage","payload":{"id":"m3","userId":"u2","displayName":"Guest","content":"hi","timestamp":"2026-11-25T12:02:00Z","isSystem":false}}"#;
    let Some(ListenEvent::ChatMessage(m)) = parse_event(msg) else { panic!("expected ChatMessage") };
    assert_eq!(m.id, "m3");
    assert_eq!(parse_event(r#"{"type":"MessageDeleted","payload":"m3"}"#), Some(ListenEvent::MessageDeleted("m3".into())));
    assert_eq!(parse_event(r#"{"type":"MessagesPurged"}"#), Some(ListenEvent::MessagesPurged));

    let joined = r#"{"type":"ListenerJoined","payload":{"userId":"u2","displayName":"Guest","avatarUrl":null,"isHost":false,"isCoHost":false}}"#;
    let Some(ListenEvent::ListenerJoined(l)) = parse_event(joined) else { panic!("expected ListenerJoined") };
    assert_eq!(l.user_id, "u2");
    assert_eq!(parse_event(r#"{"type":"ListenerLeft","payload":{"userId":"u2"}}"#), Some(ListenEvent::ListenerLeft("u2".into())));
}

#[test]
fn ignores_pong_and_unknown() {
    for frame in [
        r#"{"type":"Pong"}"#,
        r#"{"type":"SomethingNew","payload":"all"}"#,
    ] {
        assert_eq!(parse_event(frame), None, "{frame}");
    }
}

#[test]
fn garbage_is_none() {
    for frame in ["not json", "{}", r#"{"type":123}"#, r#"{"type":"RoomState","payload":null}"#] {
        assert_eq!(parse_event(frame), None, "{frame}");
    }
}

#[test]
fn nosource_cover_is_none() {
    let frame = r#"{"type":"PlaybackSync","payload":{"queueItemId":"qi-9","songId":"s-9","title":"No Art","audioUrl":"https://storage.neurokaraoke.com/a.m4a","coverUrl":"/img/nosource.png?v=1","coverMedia":{"absolutePath":"covers/x.webp"},"artists":["Neuro-sama"],"positionSeconds":1.0,"durationSeconds":100,"isPlaying":true}}"#;
    let Some(ListenEvent::Sync(p)) = parse_event(frame) else { panic!() };
    assert_eq!(p.song.unwrap().cover_url, None);
}

#[test]
fn http_cover_kept() {
    let frame = r#"{"type":"PlaybackSync","payload":{"queueItemId":"qi-9","songId":"s-9","title":"Has Art","audioUrl":"https://storage.neurokaraoke.com/a.m4a","coverUrl":"https://images.neurokaraoke.com/art/1.webp","coverMedia":null,"artists":["Neuro-sama"],"positionSeconds":1.0,"durationSeconds":100,"isPlaying":true}}"#;
    let Some(ListenEvent::Sync(p)) = parse_event(frame) else { panic!() };
    assert_eq!(p.song.unwrap().cover_url.as_deref(), Some("https://images.neurokaraoke.com/art/1.webp"));
}

#[test]
fn ws_url_room_guest() {
    assert_eq!(
        ws_url("wss://x/ws", &Target::Room("abc".into()), &Identity::Guest("g 1".into()), None),
        "wss://x/ws?level=0&roomId=abc&guestId=g%201"
    );
}

#[test]
fn ws_url_code_token() {
    let u = ws_url("wss://x/ws", &Target::Code("PN2VJD".into()), &Identity::Token("a.b+c".into()), None);
    assert!(u.contains("inviteCode=PN2VJD"), "{u}");
    assert!(u.contains("token=a.b%2Bc"), "{u}");
    assert!(!u.contains("roomId"), "{u}");
    assert!(!u.contains("guestId"), "{u}");
}

#[test]
fn parses_public_rooms() {
    let rooms = parse_rooms(&fx("public_rooms.json")).unwrap();
    assert_eq!(rooms.len(), 2);
    assert_eq!(rooms[0].id, "room-001");
    assert_eq!(rooms[0].name, "Host's test room");
    assert_eq!(rooms[0].listener_count, 3);
    assert_eq!(rooms[0].now_title.as_deref(), Some("Sample Track One"));
    assert_eq!(rooms[1].id, "room-002");
    assert_eq!(rooms[1].host_name, "Guest");
    assert_eq!(rooms[1].host_avatar, None);
    assert_eq!(rooms[1].now_title, None);
}

fn create(name: &str) -> Target {
    Target::Create(CreateRoom {
        name: name.into(),
        settings: RoomSettings { public: false, max_listeners: 0, listeners_add: true, listeners_control: false },
    })
}

#[test]
fn create_url_encodes_name() {
    let u = ws_url("wss://x/ws", &create("Late & loud = 🎵"), &Identity::Token("t".into()), None);
    assert!(u.contains("action=create&roomName=Late%20%26%20loud%20%3D%20%F0%9F%8E%B5&"), "{u}");
    assert!(u.contains("isPublic=false&allowListenerAddSongs=true&allowListenerSongCommands=false"), "{u}");
    assert!(!u.contains("roomId"), "{u}");
    assert!(u.contains("token=t"), "{u}");
}

#[test]
fn url_with_profile_adds_identity_params() {
    let p = WsProfile {
        user_id: "u1".into(),
        display_name: "Test User".into(),
        avatar_url: Some("https://cdn.example/a.png".into()),
        level: 7,
    };
    let u = ws_url("wss://x/ws", &Target::Room("r1".into()), &Identity::Token("t".into()), Some(&p));
    assert_eq!(
        u,
        "wss://x/ws?level=7&roomId=r1&token=t&displayName=Test%20User&avatarUrl=https%3A%2F%2Fcdn.example%2Fa.png&userId=u1"
    );
}

#[test]
fn url_profile_without_avatar_skips_it() {
    let p = WsProfile { user_id: "u1".into(), display_name: "N".into(), avatar_url: None, level: 0 };
    let u = ws_url("wss://x/ws", &Target::Room("r1".into()), &Identity::Token("t".into()), Some(&p));
    assert!(!u.contains("avatarUrl"), "{u}");
    assert!(u.ends_with("&displayName=N&userId=u1"), "{u}");
}

#[test]
fn room_state_parses_host_fields() {
    let Some(ListenEvent::State { room, repeat, .. }) = parse_event(&fx("room_state_host.json")) else {
        panic!("expected State");
    };
    assert_eq!(room.host_user_id, "u1");
    assert_eq!(room.co_hosts, vec!["u2".to_string()]);
    assert_eq!(
        room.settings,
        RoomSettings { public: false, max_listeners: 20, listeners_add: true, listeners_control: false }
    );
    assert_eq!(repeat, RepeatMode::All);
}

#[test]
fn old_room_state_defaults_repeat_off() {
    let Some(ListenEvent::State { repeat, room, .. }) = parse_event(&fx("room_state.json")) else { panic!() };
    assert_eq!(repeat, RepeatMode::Off);
    assert_eq!(room.host_user_id, "user-host-1");
    assert!(room.settings.public);
}

#[test]
fn cohosts_updated() {
    assert_eq!(
        parse_event(&fx("cohosts_updated.json")),
        Some(ListenEvent::CoHosts(vec!["u2".into(), "u3".into()]))
    );
}

#[test]
fn cohosts_as_objects() {
    let e = parse_event(r#"{"type":"CoHostsUpdated","payload":{"coHosts":[{"userId":"u5"}]}}"#);
    assert_eq!(e, Some(ListenEvent::CoHosts(vec!["u5".into()])));
}

#[test]
fn settings_updated() {
    assert_eq!(
        parse_event(&fx("settings_updated.json")),
        Some(ListenEvent::Settings(RoomSettings { public: true, max_listeners: 10, listeners_add: false, listeners_control: true }))
    );
}

#[test]
fn repeat_changed() {
    assert_eq!(parse_event(&fx("repeat_changed.json")), Some(ListenEvent::Repeat(RepeatMode::One)));
}

#[test]
fn unknown_repeat_is_off() {
    assert_eq!(
        parse_event(r#"{"type":"RepeatModeChanged","payload":"Sometimes"}"#),
        Some(ListenEvent::Repeat(RepeatMode::Off))
    );
}

#[test]
fn error_message() {
    assert_eq!(parse_event(&fx("error.json")), Some(ListenEvent::Error("Only the host can do that".into())));
    assert_eq!(
        parse_event(r#"{"type":"Error","payload":{"message":"Nope"}}"#),
        Some(ListenEvent::Error("Nope".into()))
    );
}
