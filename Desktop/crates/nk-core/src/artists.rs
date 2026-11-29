//! Artists derived from the catalog's song credits, with biographies merged in.
use crate::api::artists::ArtistInfo;
use crate::models::Song;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artist {
    pub name: String,
    pub summary: String,
    pub image_url: Option<String>,
    /// Indices into the `songs` slice given to `group` (catalog `all_songs` order).
    pub songs: Vec<usize>,
}

/// One entry per original artist (`Song::artist` split on commas), matched case-insensitively
/// (first spelling wins), biographies merged by name; most covered first, then by name.
pub fn group(songs: &[&Song], bios: &[ArtistInfo]) -> Vec<Artist> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Artist> = Vec::new();
    for (i, s) in songs.iter().enumerate() {
        for name in s.artist.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let slot = *by_key.entry(name.to_lowercase()).or_insert_with(|| {
                out.push(Artist { name: name.to_owned(), summary: String::new(), image_url: None, songs: Vec::new() });
                out.len() - 1
            });
            let a = &mut out[slot];
            if a.songs.last() != Some(&i) {
                a.songs.push(i);
            }
        }
    }
    for b in bios {
        if let Some(&slot) = by_key.get(&b.name.to_lowercase()) {
            let a = &mut out[slot];
            if a.summary.is_empty() {
                a.summary = b.summary.clone();
            }
            if a.image_url.is_none() {
                a.image_url = b.image_url.clone();
            }
        }
    }
    out.sort_by(|a, b| b.songs.len().cmp(&a.songs.len()).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}
