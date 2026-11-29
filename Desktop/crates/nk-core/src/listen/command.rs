//! Outgoing Listen Along frames (host, co-host and listener commands), shaped like the site's.
use crate::models::Song;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn as_wire(&self) -> &'static str {
        match self {
            RepeatMode::Off => "Off",
            RepeatMode::All => "All",
            RepeatMode::One => "One",
        }
    }

    pub fn from_wire(s: &str) -> Option<RepeatMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(RepeatMode::Off),
            "all" => Some(RepeatMode::All),
            "one" => Some(RepeatMode::One),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct RoomSettings {
    pub public: bool,
    pub max_listeners: u32,
    pub listeners_add: bool,
    pub listeners_control: bool,
}

impl RoomSettings {
    /// `maxListeners` is left out while unknown (0), so the server keeps its own cap.
    fn to_json(&self) -> Value {
        let mut v = json!({
            "isPublic": self.public,
            "allowListenerAddSongs": self.listeners_add,
            "allowListenerSongCommands": self.listeners_control,
        });
        if self.max_listeners > 0 {
            v["maxListeners"] = json!(self.max_listeners);
        }
        v
    }
}

/// One song as the room's queue holds it. URLs are the app's resolved, full URLs: the site's
/// player uses `audioUrl` as the `<audio>` source without adding a base.
#[derive(Clone, PartialEq, Debug)]
pub struct QueueItem {
    pub song_id: String,
    pub title: String,
    pub audio_url: String,
    pub cover_url: Option<String>,
    pub artists: Vec<String>,
    pub duration_secs: f64,
    pub order: u32,
}

fn split_names(s: &str) -> Vec<String> {
    s.split(", ").map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect()
}

impl QueueItem {
    /// `None` when the song has no server id (the room addresses songs by id) or no audio.
    pub fn from_song(song: &Song, order: u32) -> Option<QueueItem> {
        let song_id = song.server_id.as_deref().map(str::trim).filter(|s| !s.is_empty())?.to_owned();
        if song.audio_url.trim().is_empty() {
            return None;
        }
        let mut artists = split_names(&song.cover_artists);
        if artists.is_empty() {
            artists = split_names(&song.artist);
        }
        Some(QueueItem {
            song_id,
            title: song.title.clone(),
            audio_url: song.audio_url.clone(),
            cover_url: song.cover_url.clone(),
            artists,
            duration_secs: song.duration_ms as f64 / 1000.0,
            order,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "songId": self.song_id,
            "title": self.title,
            "audioUrl": self.audio_url,
            "hlsUrl": Value::Null,
            "coverUrl": self.cover_url,
            "coverMedia": Value::Null,
            "artists": self.artists,
            "duration": self.duration_secs,
            "order": self.order,
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    Play,
    Pause,
    Seek(f64),
    SkipNext,
    SkipPrevious,
    PlaySongAt(String),
    PrioritizeSong(String),
    AddSong(QueueItem),
    SetPlaylist(Vec<QueueItem>),
    RemoveSong(String),
    ReorderQueue { song_id: String, new_order: i64 },
    ShuffleQueue,
    SetRepeatMode(RepeatMode),
    UpdateRoomSettings(RoomSettings),
    KickUser(String),
    PromoteCoHost(String),
    DemoteCoHost(String),
    CloseRoom,
    AutoAdvance,
    ReportPosition { position_secs: f64, playing: bool },
    ListenerAddSong(QueueItem),
    ListenerPlaySongAt(String),
    ListenerSkipNext,
}

impl Command {
    fn parts(&self) -> (&'static str, Option<Value>) {
        use Command::*;
        match self {
            Play => ("Play", None),
            Pause => ("Pause", None),
            Seek(secs) => ("Seek", Some(json!(secs))),
            SkipNext => ("SkipNext", None),
            SkipPrevious => ("SkipPrevious", None),
            PlaySongAt(id) => ("PlaySongAt", Some(json!(id))),
            PrioritizeSong(id) => ("PrioritizeSong", Some(json!(id))),
            AddSong(item) => ("AddSong", Some(item.to_json())),
            SetPlaylist(items) => ("SetPlaylist", Some(Value::Array(items.iter().map(QueueItem::to_json).collect()))),
            RemoveSong(id) => ("RemoveSong", Some(json!(id))),
            ReorderQueue { song_id, new_order } => ("ReorderQueue", Some(json!({"songId": song_id, "newOrder": new_order}))),
            ShuffleQueue => ("ShuffleQueue", None),
            SetRepeatMode(m) => ("SetRepeatMode", Some(json!(m.as_wire()))),
            UpdateRoomSettings(s) => ("UpdateRoomSettings", Some(s.to_json())),
            KickUser(id) => ("KickUser", Some(json!(id))),
            PromoteCoHost(id) => ("PromoteCoHost", Some(json!(id))),
            DemoteCoHost(id) => ("DemoteCoHost", Some(json!(id))),
            CloseRoom => ("CloseRoom", None),
            AutoAdvance => ("AutoAdvance", None),
            ReportPosition { position_secs, playing } => {
                ("ReportPosition", Some(json!({"positionSeconds": position_secs, "isPlaying": playing})))
            }
            ListenerAddSong(item) => ("ListenerAddSong", Some(item.to_json())),
            ListenerPlaySongAt(id) => ("ListenerPlaySongAt", Some(json!(id))),
            ListenerSkipNext => ("ListenerSkipNext", None),
        }
    }

    /// The text frame: `{"type":T}` or `{"type":T,"payload":P}`.
    pub fn to_frame(&self) -> String {
        let (t, p) = self.parts();
        match p {
            Some(p) => json!({"type": t, "payload": p}).to_string(),
            None => json!({"type": t}).to_string(),
        }
    }
}
