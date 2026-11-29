//! Song credits (original artist, cover artists). `/api/playlists` stopped filling these
//! (empty arrays for every song), so they come from `idk…/public/playlist/{id}` per setlist,
//! cached on disk by setlist id and refetched only for new or changed setlists.
use crate::catalog::Catalog;
use crate::endpoints::IDK;
use crate::models::Song;
use crate::singer::classify;
use crate::urls::resolve_audio_url;
use crate::NkError;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SongCredit {
    pub artist: String,
    pub cover_artists: String,
}

pub type Credits = HashMap<String, SongCredit>;

pub fn credits_url(setlist_id: &str) -> String {
    format!("{IDK}/public/playlist/{setlist_id}")
}

pub fn fetch(client: &crate::api::http::Client, setlist_id: &str) -> Result<Credits, NkError> {
    parse(&client.get_json(&credits_url(setlist_id))?)
}

/// One key for a song however its URL is spelled (raw spaces vs `%20`): the percent-decoded URL.
pub fn match_key(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A field that is either `"A, B"` or `["A", "B"]`.
pub(crate) fn names(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

pub fn parse(body: &Value) -> Result<Credits, NkError> {
    let songs = body
        .get("songs")
        .and_then(Value::as_array)
        .ok_or_else(|| NkError::Parse("playlist detail has no songs list".into()))?;
    Ok(songs
        .iter()
        .filter_map(|s| {
            let url = resolve_audio_url(s.get("audioUrl")?.as_str()?)?;
            Some((match_key(&url), SongCredit { artist: names(s, "originalArtists"), cover_artists: names(s, "coverArtists") }))
        })
        .collect())
}

pub fn apply(song: &mut Song, c: &SongCredit) {
    if !c.artist.is_empty() {
        song.artist = c.artist.clone();
    }
    if !c.cover_artists.is_empty() {
        song.cover_artists = c.cover_artists.clone();
        song.singer = classify(&c.cover_artists);
    }
}

#[derive(Debug, Clone, Default)]
pub struct CreditsCache {
    /// setlist id -> (song count when fetched, credits by match key)
    setlists: HashMap<String, (usize, Credits)>,
}

impl CreditsCache {
    pub fn insert(&mut self, setlist_id: &str, song_count: usize, credits: Credits) {
        self.setlists.insert(setlist_id.to_owned(), (song_count, credits));
    }

    /// Setlist ids with no cached credits, or whose song count changed since they were fetched.
    pub fn missing(&self, catalog: &Catalog) -> Vec<String> {
        catalog
            .setlists
            .iter()
            .filter(|p| self.setlists.get(&p.id).is_none_or(|(n, _)| *n != p.songs.len()))
            .map(|p| p.id.clone())
            .collect()
    }

    pub fn lookup(&self, setlist_id: &str, audio_url: &str) -> Option<&SongCredit> {
        self.setlists.get(setlist_id)?.1.get(&match_key(audio_url))
    }

    /// Fills credits into copies of one setlist's songs (e.g. the play queue); returns the count.
    pub fn apply_songs(&self, setlist_id: &str, songs: &mut [Song]) -> usize {
        let mut n = 0;
        for s in songs {
            if let Some(c) = self.lookup(setlist_id, &s.audio_url) {
                apply(s, c);
                n += 1;
            }
        }
        n
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let lists: Map<String, Value> = self
            .setlists
            .iter()
            .map(|(id, (n, credits))| {
                let songs: Map<String, Value> =
                    credits.iter().map(|(k, c)| (k.clone(), json!([c.artist, c.cover_artists]))).collect();
                (id.clone(), json!({ "count": n, "songs": songs }))
            })
            .collect();
        Value::Object(lists).to_string().into_bytes()
    }

    /// Anything unreadable is an empty cache (credits are simply fetched again).
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let Ok(Value::Object(lists)) = serde_json::from_slice::<Value>(bytes) else { return Self::default() };
        let setlists = lists
            .iter()
            .filter_map(|(id, v)| {
                let n = v.get("count")?.as_u64()? as usize;
                let songs = v.get("songs")?.as_object()?;
                let credits = songs
                    .iter()
                    .filter_map(|(k, pair)| {
                        let a = pair.as_array()?;
                        Some((k.clone(), SongCredit {
                            artist: a.first()?.as_str()?.to_owned(),
                            cover_artists: a.get(1)?.as_str()?.to_owned(),
                        }))
                    })
                    .collect();
                Some((id.clone(), (n, credits)))
            })
            .collect();
        Self { setlists }
    }
}

impl Catalog {
    /// Fills credits from the cache; returns how many songs were updated.
    pub fn apply_credits(&mut self, cache: &CreditsCache) -> usize {
        let mut n = 0;
        for p in &mut self.setlists {
            n += cache.apply_songs(&p.id, &mut p.songs);
        }
        n
    }
}
