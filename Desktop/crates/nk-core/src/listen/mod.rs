//! Listen Along (`listen-along.neurokaraoke.com`): wire types, parsing and public room list.
//! Pure parsing lives here; the socket lives in `conn`.
pub mod command;
pub mod conn;
pub use command::*;

use crate::api::http::Client;
use crate::chat::{parse_message, ChatMessage, Identity};
use crate::models::Song;
use crate::{singer, urls, NkError};
use serde_json::Value;

pub const LISTEN_WS: &str = "wss://listen-along.neurokaraoke.com/ws";
pub const ROOMS_URL: &str = "https://listen-along.neurokaraoke.com/rooms/public";
pub const PING_FRAME: &str = r#"{"type":"Ping"}"#;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CreateRoom {
    pub name: String,
    pub settings: RoomSettings,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    Room(String),
    Code(String),
    /// Create a new room; the connection rejoins by room id once it exists.
    Create(CreateRoom),
}

/// Who we are, as the site tells the server on connect (signed-in only).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct WsProfile {
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub level: u32,
}

fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn ws_url(base: &str, target: &Target, identity: &Identity, profile: Option<&WsProfile>) -> String {
    let dest = match target {
        Target::Room(id) => format!("roomId={}", percent(id)),
        Target::Code(code) => format!("inviteCode={}", percent(code)),
        Target::Create(c) => format!(
            "action=create&roomName={}&isPublic={}&allowListenerAddSongs={}&allowListenerSongCommands={}",
            percent(&c.name),
            c.settings.public,
            c.settings.listeners_add,
            c.settings.listeners_control
        ),
    };
    let who = match identity {
        Identity::Guest(g) => format!("guestId={}", percent(g)),
        Identity::Token(t) => format!("token={}", percent(t)),
    };
    let level = profile.map_or(0, |p| p.level);
    let mut url = format!("{base}?level={level}&{dest}&{who}");
    if let Some(p) = profile {
        url.push_str(&format!("&displayName={}", percent(&p.display_name)));
        if let Some(a) = p.avatar_url.as_deref().filter(|a| !a.is_empty()) {
            url.push_str(&format!("&avatarUrl={}", percent(a)));
        }
        url.push_str(&format!("&userId={}", percent(&p.user_id)));
    }
    url
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct RoomSong {
    pub queue_item_id: String,
    pub song_id: String,
    pub title: String,
    pub audio_url: String,
    pub cover_url: Option<String>,
    pub artists: Vec<String>,
    pub duration_ms: u64,
    /// The server's position for this item (what `ReorderQueue` moves).
    pub order: u32,
}

impl RoomSong {
    pub fn to_song(&self) -> Song {
        let cover_artists = self.artists.join(", ");
        Song {
            server_id: (!self.song_id.is_empty()).then(|| self.song_id.clone()),
            title: self.title.clone(),
            artist: cover_artists.clone(),
            singer: singer::classify(&cover_artists),
            cover_artists,
            cover_url: self.cover_url.clone(),
            audio_url: self.audio_url.clone(),
            duration_ms: self.duration_ms,
            art_credit: None,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Playback {
    pub song: Option<RoomSong>,
    pub position_ms: u64,
    pub playing: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub invite_code: String,
    pub host_name: String,
    pub host_avatar: Option<String>,
    pub listener_count: u32,
    pub now_title: Option<String>,
    pub host_user_id: String,
    pub co_hosts: Vec<String>,
    pub settings: RoomSettings,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Listener {
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub is_host: bool,
    pub is_co_host: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ListenEvent {
    State {
        room: Room,
        queue: Vec<RoomSong>,
        listeners: Vec<Listener>,
        playback: Playback,
        repeat: RepeatMode,
    },
    Sync(Playback),
    Queue(Vec<RoomSong>),
    Listeners(u32),
    ListenerJoined(Listener),
    ListenerLeft(String),
    ChatHistory(Vec<ChatMessage>),
    ChatMessage(ChatMessage),
    MessageDeleted(String),
    MessagesPurged,
    Kicked,
    Closed,
    CoHosts(Vec<String>),
    Settings(RoomSettings),
    Repeat(RepeatMode),
    /// A server error message (no command id), shown as is.
    Error(String),
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.trim().to_owned(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
}

fn secs_to_ms(v: &Value, k: &str) -> u64 {
    v.get(k)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x > 0.0)
        .map(|secs| (secs * 1000.0) as u64)
        .unwrap_or(0)
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_cover(v: &Value) -> Option<String> {
    if let Some(u) = opt(v, "coverUrl") {
        if u.to_ascii_lowercase().contains("nosource") {
            return None;
        }
        if u.starts_with("http://") || u.starts_with("https://") {
            return Some(urls::encode_url(&u));
        }
    }
    v.get("coverMedia").and_then(urls::resolve_media_object)
}

fn parse_song(v: &Value) -> Option<RoomSong> {
    if !v.is_object() {
        return None;
    }
    let queue_item_id = opt(v, "queueItemId")?;
    let duration_ms = if v.get("durationSeconds").and_then(Value::as_f64).is_some() {
        secs_to_ms(v, "durationSeconds")
    } else {
        secs_to_ms(v, "duration")
    };
    let audio_url = opt(v, "audioUrl")
        .and_then(|u| urls::resolve_audio_url(&u))
        .unwrap_or_default();
    Some(RoomSong {
        queue_item_id,
        song_id: s(v, "songId"),
        title: s(v, "title"),
        audio_url,
        cover_url: parse_cover(v),
        artists: strings(v, "artists"),
        duration_ms,
        order: v.get("order").and_then(Value::as_u64).map_or(0, |o| o.min(u32::MAX as u64) as u32),
    })
}

fn parse_playback(v: &Value) -> Playback {
    let target = if v.is_object() && v.get("queueItemId").is_none() && v.get("nowPlaying").is_some() {
        v.get("nowPlaying").unwrap_or(&Value::Null)
    } else {
        v
    };
    if !target.is_object() {
        return Playback::default();
    }
    let song = parse_song(target);
    let playing = song.is_some() && target.get("isPlaying").and_then(Value::as_bool).unwrap_or(false);
    let position_ms = if song.is_some() { secs_to_ms(target, "positionSeconds") } else { 0 };
    Playback { song, position_ms, playing }
}

fn parse_queue(v: &Value) -> Vec<RoomSong> {
    let arr = v.as_array().or_else(|| v.get("queue").and_then(Value::as_array));
    arr.map(|a| a.iter().filter_map(parse_song).collect()).unwrap_or_default()
}

fn parse_room(v: &Value) -> Option<Room> {
    if !v.is_object() {
        return None;
    }
    let id = opt(v, "roomId").or_else(|| opt(v, "id"))?;
    let host_avatar = opt(v, "hostAvatarUrl")
        .filter(|u| (u.starts_with("http://") || u.starts_with("https://")) && !u.to_ascii_lowercase().contains("nosource"))
        .map(|u| urls::encode_url(&u));
    let now_title = v
        .get("nowPlaying")
        .filter(|n| n.is_object())
        .and_then(|n| opt(n, "title"));
    Some(Room {
        id,
        name: s(v, "roomName"),
        invite_code: s(v, "inviteCode"),
        host_name: s(v, "hostDisplayName"),
        host_avatar,
        listener_count: v
            .get("listenerCount")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32,
        now_title,
        host_user_id: s(v, "hostUserId"),
        co_hosts: v.get("coHosts").map(parse_ids).unwrap_or_default(),
        settings: parse_settings(v),
    })
}

/// A list of user ids: strings, or objects with `userId`; also `{coHosts:[...]}`.
fn parse_ids(v: &Value) -> Vec<String> {
    let arr = v.as_array().or_else(|| v.get("coHosts").and_then(Value::as_array));
    arr.map(|a| {
        a.iter()
            .filter_map(|x| x.as_str().map(|s| s.trim().to_owned()).or_else(|| opt(x, "userId")))
            .filter(|x| !x.is_empty())
            .collect()
    })
    .unwrap_or_default()
}

fn parse_settings(v: &Value) -> RoomSettings {
    let flag = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
    RoomSettings {
        public: flag("isPublic", true),
        max_listeners: v.get("maxListeners").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32,
        listeners_add: flag("allowListenerAddSongs", false),
        listeners_control: flag("allowListenerSongCommands", false),
    }
}

fn parse_repeat(v: &Value) -> RepeatMode {
    v.as_str()
        .or_else(|| v.get("repeatMode").and_then(Value::as_str))
        .and_then(RepeatMode::from_wire)
        .unwrap_or_default()
}

fn parse_count(v: &Value) -> Option<u32> {
    v.as_u64()
        .or_else(|| v.get("count").and_then(Value::as_u64))
        .or_else(|| v.get("listenerCount").and_then(Value::as_u64))
        .map(|n| n.min(u32::MAX as u64) as u32)
}

fn parse_listener(v: &Value) -> Option<Listener> {
    if !v.is_object() {
        return None;
    }
    let user_id = opt(v, "userId")?;
    let avatar_url = opt(v, "avatarUrl")
        .filter(|u| (u.starts_with("http://") || u.starts_with("https://")) && !u.to_ascii_lowercase().contains("nosource"))
        .map(|u| urls::encode_url(&u));
    Some(Listener {
        user_id,
        display_name: s(v, "displayName"),
        avatar_url,
        is_host: v.get("isHost").and_then(Value::as_bool).unwrap_or(false),
        is_co_host: v.get("isCoHost").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn parse_listeners(v: &Value) -> Vec<Listener> {
    v.as_array()
        .map(|a| a.iter().filter_map(parse_listener).collect())
        .unwrap_or_default()
}

/// One incoming frame. `None` for pongs, unknown types, and anything malformed.
pub fn parse_event(text: &str) -> Option<ListenEvent> {
    let v: Value = serde_json::from_str(text).ok()?;
    let p = v.get("payload").unwrap_or(&Value::Null);
    match v.get("type")?.as_str()? {
        "RoomState" => {
            let room_val = p.get("room")?;
            let room = parse_room(room_val)?;
            let queue = p.get("queue").map(parse_queue).unwrap_or_default();
            let listeners = p.get("listeners").map(parse_listeners).unwrap_or_default();
            let playback = p
                .get("nowPlaying")
                .or_else(|| room_val.get("nowPlaying"))
                .map(parse_playback)
                .unwrap_or_default();
            let repeat = p.get("repeatMode").map(parse_repeat).unwrap_or_default();
            Some(ListenEvent::State { room, queue, listeners, playback, repeat })
        }
        "PlaybackSync" => Some(ListenEvent::Sync(parse_playback(p))),
        "QueueUpdated" => {
            if p.is_array() || p.get("queue").and_then(Value::as_array).is_some() {
                Some(ListenEvent::Queue(parse_queue(p)))
            } else {
                None
            }
        }
        "ListenerCount" => parse_count(p).map(ListenEvent::Listeners),
        "ListenerJoined" => parse_listener(p).map(ListenEvent::ListenerJoined),
        "ListenerLeft" => {
            let id = p.as_str().map(str::to_owned).or_else(|| opt(p, "userId")).or_else(|| opt(p, "id"))?;
            Some(ListenEvent::ListenerLeft(id))
        }
        "ReceiveMessageHistory" => {
            let arr = p.as_array().or_else(|| p.get("messages").and_then(Value::as_array))?;
            Some(ListenEvent::ChatHistory(arr.iter().filter_map(parse_message).collect()))
        }
        "ReceiveMessage" => parse_message(p).map(ListenEvent::ChatMessage),
        "MessageDeleted" => {
            let id = p.as_str().map(str::to_owned).or_else(|| opt(p, "id")).or_else(|| opt(p, "messageId"))?;
            Some(ListenEvent::MessageDeleted(id))
        }
        "MessagesPurged" => Some(ListenEvent::MessagesPurged),
        "Kicked" => Some(ListenEvent::Kicked),
        "RoomClosed" => Some(ListenEvent::Closed),
        "CoHostsUpdated" => Some(ListenEvent::CoHosts(parse_ids(p))),
        "RoomSettingsUpdated" => Some(ListenEvent::Settings(parse_settings(p.get("settings").unwrap_or(p)))),
        "RepeatModeChanged" => Some(ListenEvent::Repeat(parse_repeat(p))),
        "Error" => {
            let msg = p.as_str().map(|s| s.trim().to_owned()).or_else(|| opt(p, "message")).or_else(|| opt(p, "error"))?;
            (!msg.is_empty()).then_some(ListenEvent::Error(msg))
        }
        _ => None,
    }
}

fn parse_rooms_value(v: &Value) -> Result<Vec<Room>, NkError> {
    let Some(arr) = v.as_array().or_else(|| v.get("rooms").and_then(Value::as_array)) else {
        return Err(NkError::Parse("public rooms response is not a list".into()));
    };
    Ok(arr.iter().filter_map(parse_room).collect())
}

pub fn parse_rooms(json: &str) -> Result<Vec<Room>, NkError> {
    let v: Value = serde_json::from_str(json).map_err(|e| NkError::Parse(e.to_string()))?;
    parse_rooms_value(&v)
}

pub fn fetch_public_rooms(client: &Client) -> Result<Vec<Room>, NkError> {
    let limit = std::time::Duration::from_secs(15);
    let unreachable = |e: &NkError| matches!(e, NkError::Network(_));
    parse_rooms_value(&crate::mirror::reach(ROOMS_URL, limit, unreachable, |url, t| client.get_json_within(url, t))?)
}
