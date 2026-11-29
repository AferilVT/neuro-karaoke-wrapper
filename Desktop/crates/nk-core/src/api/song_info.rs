//! One song's details page: credits, setlist, bio, tags and similar songs (`GET /api/songs/{id}`).
use crate::api::http::Client;
use crate::api::setlists::parse_song;
use crate::models::Song;
use crate::urls::encode_component;
use crate::{endpoints, NkError};
use serde_json::Value;

const SITE: &str = "https://www.neurokaraoke.com";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SongDetail {
    /// Playable, with cover and original artists filled in.
    pub song: Song,
    pub setlist: Option<String>,
    pub play_count: u64,
    pub bio: String,
    pub genres: Vec<String>,
    pub moods: Vec<String>,
    pub themes: Vec<String>,
    pub similar: Vec<Song>,
}

pub fn song_url(id: &str) -> String {
    format!("{}/api/songs/{}", endpoints::api(), encode_component(id))
}

/// The song's page on the website (what "Copy link" copies).
pub fn song_link(id: &str) -> String {
    format!("{SITE}/song/{}", encode_component(id))
}

/// Names from a list of strings or of `{ "name": … }` objects, trimmed, blanks dropped.
fn names(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().or_else(|| x.get("name")?.as_str()))
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_song_detail(body: &Value) -> Result<SongDetail, NkError> {
    let mut song = parse_song(body).ok_or_else(|| NkError::Parse("song details have no audio".into()))?;
    // Here the artists are `{id, name}` objects, which the list parser doesn't read.
    let cover = names(body, "coverArtists");
    if !cover.is_empty() {
        song.cover_artists = cover.join(", ");
        song.singer = crate::singer::classify(&song.cover_artists);
    }
    let original = names(body, "originalArtists");
    if !original.is_empty() {
        song.artist = original.join(", ");
    }
    let similar = body
        .get("similarSongs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_song).collect())
        .unwrap_or_default();
    Ok(SongDetail {
        song,
        setlist: body.get("setlist").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
        play_count: body.get("playCount").and_then(Value::as_u64).unwrap_or(0),
        bio: body
            .get("metadata")
            .and_then(|m| m.get("description"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned(),
        genres: names(body, "genres"),
        moods: names(body, "moods"),
        themes: names(body, "themes"),
        similar,
    })
}

pub fn fetch_song_detail(client: &Client, id: &str) -> Result<SongDetail, NkError> {
    parse_song_detail(&client.get_json(&song_url(id))?)
}
