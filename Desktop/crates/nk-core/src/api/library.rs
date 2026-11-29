//! The signed-in user's library: favourite songs and their own playlists. Every call needs a token;
//! a 401 (`NkError::Http(401)`) means the session expired.
use crate::api::http::{Client, Method};
use crate::api::setlists::{parse_playlist, parse_song};
use crate::models::{Playlist, Song};
use crate::urls::encode_component;
use crate::{endpoints, NkError};
use serde_json::Value;

pub fn favorites_url() -> String {
    format!("{}/api/favorites/type?type=0", endpoints::api())
}

pub fn favorite_url(song_id: &str) -> String {
    format!("{}/api/user/favorites/{}", endpoints::api(), encode_component(song_id))
}

pub fn playlists_url() -> String {
    format!("{}/api/user/playlists", endpoints::api())
}

pub fn playlist_url(id: &str) -> String {
    format!("{}/api/playlist/{}", endpoints::api(), encode_component(id))
}

/// Favourites in saved order. The list replaces what is shown, so a response we can't read is an
/// error rather than "no favourites".
pub fn parse_favorites(body: &Value) -> Result<Vec<Song>, NkError> {
    let items = body
        .as_array()
        .or_else(|| ["songs", "items", "favorites", "data"].iter().find_map(|k| body.get(*k)?.as_array()))
        .ok_or_else(|| NkError::Parse("favorites response is not a list".into()))?;
    let songs: Vec<Song> = items.iter().filter_map(|item| parse_song(item.get("song").unwrap_or(item))).collect();
    if songs.is_empty() && !items.is_empty() {
        return Err(NkError::Parse("unrecognized favorites".into()));
    }
    Ok(songs)
}

/// Playlist summaries (songs arrive with `parse_playlist_detail`).
pub fn parse_playlists(body: &Value) -> Result<Vec<Playlist>, NkError> {
    let items = body.as_array().ok_or_else(|| NkError::Parse("playlists response is not a list".into()))?;
    Ok(items.iter().filter_map(parse_playlist).collect())
}

pub fn parse_playlist_detail(body: &Value) -> Result<Playlist, NkError> {
    parse_playlist(body).ok_or_else(|| NkError::Parse("playlist response has no id".into()))
}

pub fn fetch_favorites(client: &Client, token: &str) -> Result<Vec<Song>, NkError> {
    parse_favorites(&client.get_json_authed(&favorites_url(), token)?)
}

pub fn fetch_playlists(client: &Client, token: &str) -> Result<Vec<Playlist>, NkError> {
    parse_playlists(&client.get_json_authed(&playlists_url(), token)?)
}

pub fn fetch_playlist(client: &Client, token: &str, id: &str) -> Result<Playlist, NkError> {
    parse_playlist_detail(&client.get_json_authed(&playlist_url(id), token)?)
}

/// Adds (`on`) or removes a favourite. `song_id` is the song's `server_id`, never its audio URL.
pub fn set_favorite(client: &Client, token: &str, song_id: &str, on: bool) -> Result<(), NkError> {
    let method = if on { Method::Put } else { Method::Delete };
    client.send_authed(method, &favorite_url(song_id), token)
}

// ---- editing playlists ----------------------------------------------------------------------

pub fn save_playlist_url() -> String {
    format!("{}/api/playlist/save", endpoints::api())
}

pub fn add_song_url(playlist_id: &str, song_id: &str) -> String {
    format!(
        "{}/api/user/playlists/{}?songId={}",
        endpoints::api(),
        encode_component(playlist_id),
        encode_component(song_id)
    )
}

pub fn remove_song_url(playlist_id: &str, song_id: &str) -> String {
    format!("{}/api/playlist/{}/song/{}", endpoints::api(), encode_component(playlist_id), encode_component(song_id))
}

pub fn save_order_url(playlist_id: &str) -> String {
    format!("{}/api/user/playlists/{}/save-order", endpoints::api(), encode_component(playlist_id))
}

/// `POST /api/playlist/save`: no id creates a playlist, an id edits that one.
pub fn playlist_body(id: Option<&str>, name: &str, description: &str, public: bool) -> Value {
    let mut body = serde_json::json!({
        "name": name.trim(),
        "description": description.trim(),
        "isPublic": public,
        "isSetList": false,
    });
    if let Some(id) = id {
        body["id"] = id.into();
    }
    body
}

/// The save reply is the playlist id, as a JSON string or bare text.
pub fn parse_saved_id(text: &str) -> Option<String> {
    let t = text.trim();
    let id = serde_json::from_str::<String>(t).unwrap_or_else(|_| t.to_owned());
    let id = id.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

/// Every song's position after a move (`before` and `after` hold the same server ids).
pub fn save_order_body(before: &[String], after: &[String]) -> Value {
    Value::Array(
        after
            .iter()
            .enumerate()
            .map(|(new, id)| {
                // The n-th copy of a song in `after` is the n-th copy in `before`.
                let nth = after[..new].iter().filter(|a| *a == id).count();
                let old = before.iter().enumerate().filter(|(_, b)| *b == id).nth(nth).map_or(new, |(i, _)| i);
                serde_json::json!({ "songId": id, "order": new, "oldOrder": old, "newOrder": new })
            })
            .collect(),
    )
}

/// Creates (`id` None) or edits a playlist; returns its id.
pub fn save_playlist(
    client: &Client,
    token: &str,
    id: Option<&str>,
    name: &str,
    description: &str,
    public: bool,
) -> Result<String, NkError> {
    let reply = client.send_json_authed(Method::Post, &save_playlist_url(), token, &playlist_body(id, name, description, public))?;
    match id {
        Some(id) => Ok(parse_saved_id(&reply).unwrap_or_else(|| id.to_owned())),
        None => parse_saved_id(&reply).ok_or_else(|| NkError::Parse("no playlist id in the reply".into())),
    }
}

pub fn delete_playlist(client: &Client, token: &str, id: &str) -> Result<(), NkError> {
    client.send_authed(Method::Delete, &playlist_url(id), token)
}

pub fn add_song(client: &Client, token: &str, playlist_id: &str, song_id: &str) -> Result<(), NkError> {
    client.send_authed(Method::Put, &add_song_url(playlist_id, song_id), token)
}

pub fn remove_song(client: &Client, token: &str, playlist_id: &str, song_id: &str) -> Result<(), NkError> {
    client.send_authed(Method::Delete, &remove_song_url(playlist_id, song_id), token)
}

pub fn save_order(client: &Client, token: &str, playlist_id: &str, before: &[String], after: &[String]) -> Result<(), NkError> {
    client
        .send_json_authed(Method::Post, &save_order_url(playlist_id), token, &save_order_body(before, after))
        .map(drop)
}
