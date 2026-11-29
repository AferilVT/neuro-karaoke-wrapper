use super::http::Client;
use crate::models::{Playlist, Song};
use crate::singer::classify;
use crate::urls::{resolve_audio_url, resolve_cover_art, resolve_media_object};
use crate::{endpoints, NkError};
use serde_json::Value;

const PAGE_SIZE: u32 = 200;

/// Official setlists. The endpoint returns a top-level ARRAY of playlists.
pub fn official_url() -> String {
    format!("{}/api/playlists?startIndex=0&pageSize={PAGE_SIZE}&isSetlist=True&year=0", endpoints::api())
}

pub fn fetch_official(client: &Client) -> Result<Vec<Playlist>, NkError> {
    setlists_from_body(&client.get_json(&official_url())?)
}

/// Like `parse_setlists`, but a body that isn't an array (an error object, a changed API) is an
/// error the UI can show with Retry, instead of an empty, silent catalog.
pub fn setlists_from_body(body: &Value) -> Result<Vec<Playlist>, NkError> {
    if !body.is_array() {
        return Err(NkError::Parse("setlists response is not a list".into()));
    }
    // An empty result would replace a good cached catalog with nothing; treat it as a bad response.
    let lists = parse_setlists(body);
    if lists.is_empty() {
        return Err(NkError::Parse("no setlists in response".into()));
    }
    Ok(lists)
}

pub fn parse_setlists(body: &Value) -> Vec<Playlist> {
    let Some(items) = body.as_array() else { return Vec::new() };
    items.iter().filter_map(parse_playlist).collect()
}

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn u32_of(v: &Value, key: &str) -> Option<u32> {
    v.get(key).and_then(Value::as_u64).map(|n| n.min(u32::MAX as u64) as u32)
}

fn join_strings(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .unwrap_or_default()
}

pub fn parse_playlist(item: &Value) -> Option<Playlist> {
    let id = s(item, "id").filter(|v| !v.is_empty())?.to_owned();
    let songs = parse_song_list(item, &["songListDTOs", "songs"]);
    Some(Playlist {
        id,
        title: s(item, "name").unwrap_or("Unknown Playlist").to_owned(),
        description: s(item, "description").unwrap_or("").to_owned(),
        cover_url: item.get("media").and_then(resolve_media_object),
        mosaic_urls: item
            .get("mosaicMedia")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(resolve_media_object).collect())
            .unwrap_or_default(),
        song_count: u32_of(item, "songCount").unwrap_or(songs.len() as u32),
        play_count: u32_of(item, "playCount").unwrap_or(0),
        set_list_date: s(item, "setListDate").map(str::to_owned),
        is_public: item.get("isPublic").and_then(Value::as_bool).unwrap_or(false),
        songs,
    })
}

/// Shared catalog song shape (setlists and community playlists).
pub fn parse_song_list(parent: &Value, keys: &[&str]) -> Vec<Song> {
    let Some(arr) = keys.iter().find_map(|k| parent.get(*k).and_then(Value::as_array)) else {
        return Vec::new();
    };
    arr.iter().filter(|v| v.is_object()).filter_map(parse_song).collect()
}

pub fn parse_song(v: &Value) -> Option<Song> {
    let audio_url = resolve_audio_url(s(v, "absolutePath")?)?;
    let cover_artists = join_strings(v, "coverArtists");
    Some(Song {
        server_id: s(v, "id").filter(|id| !id.is_empty()).map(str::to_owned),
        title: s(v, "title").map(str::trim).filter(|t| !t.is_empty()).unwrap_or("Unknown").to_owned(),
        artist: join_strings(v, "originalArtists"),
        singer: classify(&cover_artists),
        cover_artists,
        cover_url: v.get("coverArt").and_then(resolve_cover_art),
        audio_url,
        duration_ms: v.get("duration").and_then(Value::as_u64).unwrap_or(0) * 1000,
        art_credit: parse_art_credit(v),
    })
}

pub(crate) fn parse_art_credit(song: &Value) -> Option<String> {
    let cover_art = song.get("coverArt").filter(|c| c.is_object())?;
    if let Some(credit) = s(cover_art, "credit") {
        let t = credit.trim();
        if !t.is_empty() && !t.eq_ignore_ascii_case("null") {
            return Some(t.to_owned());
        }
    }
    let artist = cover_art.get("artist").filter(|a| a.is_object())?;
    let name = s(artist, "name").map(str::trim).filter(|n| !n.is_empty())?;
    match s(artist, "socialLink").map(str::trim).filter(|l| !l.is_empty()) {
        Some(link) => Some(format!("Art by {name} - {link}")),
        None => Some(format!("Art by {name}")),
    }
}
