use crate::api::{http::Client, setlists};
use crate::models::{Playlist, Song};
use crate::NkError;
use std::collections::HashSet;

/// Setlists fetched once; search and artists read from here.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub setlists: Vec<Playlist>,
}

impl Catalog {
    /// A song by the server's id (case-insensitive; the stats API's ids are not always lowercase).
    pub fn song_by_server_id(&self, id: &str) -> Option<&Song> {
        self.setlists
            .iter()
            .flat_map(|p| &p.songs)
            .find(|s| s.server_id.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(id)))
    }

    /// A Daily Bandle answer in the catalog. Bandle songs have ids of their own, so this goes by
    /// title, then prefers the same singers, then the same original artists. Takes of one song
    /// uploaded more than once are the same song, so the first is as good as any.
    pub fn song_by_credits(&self, title: &str, artists: &str, singers: &str) -> Option<&Song> {
        let title = title.trim().to_lowercase();
        if title.is_empty() {
            return None;
        }
        let named = self.setlists.iter().flat_map(|p| &p.songs).filter(|s| s.title.trim().to_lowercase() == title);
        let named: Vec<&Song> = named.collect();
        let named = prefer(named, &names(singers), |s| &s.cover_artists);
        prefer(named, &names(artists), |s| &s.artist).into_iter().next()
    }

    /// Every song once (first occurrence wins), in setlist order.
    pub fn all_songs(&self) -> Vec<&Song> {
        let mut seen = HashSet::new();
        self.setlists
            .iter()
            .flat_map(|p| &p.songs)
            .filter(|s| seen.insert(s.key()))
            .collect()
    }

    /// Same setlists and songs, ignoring live counters (play counts change every few seconds,
    /// which would otherwise rebuild the whole UI on almost every launch).
    pub fn same_content(&self, other: &Catalog) -> bool {
        self.setlists.len() == other.setlists.len()
            && self.setlists.iter().zip(&other.setlists).all(|(a, b)| {
                Playlist { play_count: b.play_count, ..a.clone() } == *b
            })
    }
}

pub fn load(client: &Client) -> Result<Catalog, NkError> {
    from_bytes(&fetch_bytes(client)?)
}

/// The raw official-setlists body, so the exact bytes can be cached on disk.
pub fn fetch_bytes(client: &Client) -> Result<Vec<u8>, NkError> {
    client.get_bytes(&setlists::official_url())
}

pub fn from_bytes(bytes: &[u8]) -> Result<Catalog, NkError> {
    let body: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| NkError::Parse(e.to_string()))?;
    Ok(Catalog { setlists: setlists::setlists_from_body(&body)? })
}

/// "Neuro & Evil" and "Neuro, Evil" alike: the names, lowercased and sorted.
fn names(list: &str) -> Vec<String> {
    let mut v: Vec<String> =
        list.split([',', '&']).map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
    v.sort();
    v
}

/// The songs whose `of` names match `want`, or all of them when none do.
fn prefer<'a>(songs: Vec<&'a Song>, want: &[String], of: fn(&Song) -> &str) -> Vec<&'a Song> {
    let same: Vec<&Song> = songs.iter().copied().filter(|s| names(of(s)) == want).collect();
    if same.is_empty() {
        songs
    } else {
        same
    }
}
