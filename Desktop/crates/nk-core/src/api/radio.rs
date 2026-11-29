//! Live radio: the AzuraCast MP3 stream and the NeuroKaraoke now-playing state.
//! Radio songs have no API id; never send `RadioSong::id` to the main API.
use crate::api::http::Client;
use crate::endpoints::{CF_ACCOUNT_HASH, IMAGES};
use crate::models::Song;
use crate::{singer, urls, NkError};
use serde_json::Value;
use std::sync::OnceLock;

pub const STREAM_URL: &str = "https://radio.twinskaraoke.com/listen/neuro_21/radio.mp3";
pub const STATE_URL: &str = "https://socket.neurokaraoke.com/api/radio/current-state";

/// The stream to play. `NK_RADIO_STREAM` overrides it (read once) for testing connection loss.
pub fn stream_url() -> &'static str {
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| {
        std::env::var("NK_RADIO_STREAM")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| STREAM_URL.to_owned())
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct RadioSong {
    pub id: String,
    pub title: String,
    pub original_artists: Vec<String>,
    pub cover_artists: Vec<String>,
    pub duration_ms: u64,
    pub cover_url: Option<String>,
    pub art_credit: Option<String>,
}

impl RadioSong {
    pub fn cover_artist_display(&self) -> String {
        let joined = self.cover_artists.join(", ");
        if joined.trim().is_empty() { "Neuro-sama".to_owned() } else { joined }
    }

    /// As a playable song: the stream URL, no server id.
    pub fn to_song(&self) -> Song {
        let cover_artists = self.cover_artists.join(", ");
        Song {
            server_id: None,
            title: self.title.clone(),
            artist: self.original_artists.join(", "),
            singer: singer::classify(&cover_artists),
            cover_artists,
            cover_url: self.cover_url.clone(),
            audio_url: stream_url().to_owned(),
            duration_ms: self.duration_ms,
            art_credit: self.art_credit.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RadioState {
    pub current: Option<RadioSong>,
    pub upcoming: Vec<RadioSong>,
    pub history: Vec<RadioSong>,
    pub listener_count: u32,
    pub offline: bool,
    pub playlist_name: String,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("").to_owned()
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Radio art uses the `/public` variant (spec: "badge icons and radio cover art → /public").
fn cover_url(song: &Value) -> Option<String> {
    let art = song.get("coverArt")?;
    let cf = art.get("cloudflareId").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if !cf.is_empty() && cf != "null" {
        return Some(format!("{IMAGES}/{CF_ACCOUNT_HASH}/{cf}/public"));
    }
    urls::resolve_cover_art(art)
}

fn song(v: &Value) -> Option<RadioSong> {
    let title = text(v, "title");
    if !v.is_object() || title.is_empty() {
        return None;
    }
    Some(RadioSong {
        id: text(v, "id"),
        title,
        original_artists: strings(v, "originalArtists"),
        cover_artists: strings(v, "coverArtists"),
        duration_ms: v.get("duration").and_then(Value::as_u64).unwrap_or(0) * 1000,
        cover_url: cover_url(v),
        art_credit: crate::api::setlists::parse_art_credit(v),
    })
}

fn songs(v: &Value, key: &str) -> Vec<RadioSong> {
    v.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(song).collect()).unwrap_or_default()
}

pub fn parse(body: &Value) -> Result<RadioState, NkError> {
    if !body.is_object() {
        return Err(NkError::Parse("radio state is not an object".into()));
    }
    Ok(RadioState {
        current: body.get("current").and_then(song),
        upcoming: songs(body, "upcoming"),
        history: songs(body, "history"),
        listener_count: body
            .get("listenerCount")
            .and_then(Value::as_u64)
            .map_or(0, |n| n.min(u32::MAX as u64) as u32),
        offline: body.get("offline").and_then(Value::as_bool).unwrap_or(false),
        playlist_name: text(body, "playlistName"),
    })
}

pub fn fetch(client: &Client) -> Result<RadioState, NkError> {
    parse(&client.get_json(STATE_URL)?)
}
