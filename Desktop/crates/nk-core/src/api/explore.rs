//! Community playlists (Explore): the public list from the API, song details from idk
//! (`/api/playlist/{id}` needs auth; idk's public detail does not).
use crate::api::http::Client;
use crate::credits::names;
use crate::endpoints::{api, IDK};
use crate::models::{Playlist, Song};
use crate::singer::classify;
use crate::urls::{encode_component, resolve_audio_url, resolve_cover_art, resolve_media_object};
use crate::NkError;
use serde_json::Value;

pub const PAGE_SIZE: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Updated,
    Plays,
    Name,
}

impl Sort {
    fn api_value(self) -> &'static str {
        match self {
            Sort::Updated => "UpdatedAt",
            Sort::Plays => "PlayCount",
            Sort::Name => "Name",
        }
    }

    /// The API wants capitalised booleans.
    fn descending(self) -> &'static str {
        if self == Sort::Name { "False" } else { "True" }
    }
}

pub fn page_url(start: usize, search: &str, sort: Sort) -> String {
    format!(
        "{}/api/playlist/public?startIndex={start}&pageSize={PAGE_SIZE}&search={}&sortBy={}&sortDescending={}",
        api(),
        encode_component(search.trim()),
        sort.api_value(),
        sort.descending()
    )
}

pub fn detail_url(id: &str) -> String {
    format!("{IDK}/public/playlist/{id}")
}

pub fn fetch_page(client: &Client, start: usize, search: &str, sort: Sort) -> Result<Vec<Playlist>, NkError> {
    parse_page(&client.get_json(&page_url(start, search, sort))?)
}

pub fn fetch_detail(client: &Client, id: &str) -> Result<Vec<Song>, NkError> {
    parse_detail(&client.get_json(&detail_url(id))?)
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn count(v: &Value, key: &str) -> u32 {
    v.get(key).and_then(Value::as_u64).map_or(0, |n| n.min(u32::MAX as u64) as u32)
}

/// One page of playlists. Songs are not included (`songListDTOs: null`); see `parse_detail`.
pub fn parse_page(body: &Value) -> Result<Vec<Playlist>, NkError> {
    let items = body.as_array().ok_or_else(|| NkError::Parse("public playlists: expected a list".into()))?;
    Ok(items
        .iter()
        .filter_map(|p| {
            let id = text(p, "id")?.to_owned();
            let description = match (text(p, "description"), text(p, "createdBy")) {
                (Some(d), _) => d.to_owned(),
                (None, Some(by)) => format!("by {by}"),
                (None, None) => String::new(),
            };
            Some(Playlist {
                id,
                title: text(p, "name").unwrap_or("Untitled").to_owned(),
                description,
                cover_url: p.get("media").and_then(resolve_media_object),
                mosaic_urls: p
                    .get("mosaicMedia")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(resolve_media_object).collect())
                    .unwrap_or_default(),
                songs: Vec::new(),
                song_count: count(p, "songCount"),
                play_count: count(p, "playCount"),
                set_list_date: None,
                is_public: true,
            })
        })
        .collect())
}

/// Songs of one public playlist (idk shape). Songs without a playable URL are skipped.
pub fn parse_detail(body: &Value) -> Result<Vec<Song>, NkError> {
    let songs = body
        .get("songs")
        .and_then(Value::as_array)
        .ok_or_else(|| NkError::Parse("playlist detail has no songs list".into()))?;
    let playlist_credit = text(body, "artCredit");
    Ok(songs
        .iter()
        .filter_map(|s| {
            let audio_url = resolve_audio_url(text(s, "audioUrl")?)?;
            let cover_artists = names(s, "coverArtists");
            Some(Song {
                server_id: None,
                title: text(s, "title").unwrap_or("Unknown").to_owned(),
                artist: names(s, "originalArtists"),
                singer: classify(&cover_artists),
                cover_artists,
                cover_url: s.get("coverArt").and_then(resolve_cover_art),
                audio_url,
                duration_ms: 0,
                art_credit: text(s, "artCredit").or(playlist_credit).map(str::to_owned),
            })
        })
        .collect())
}
