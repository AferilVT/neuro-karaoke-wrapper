//! A playlist page's "Search in playlist…" box and its Play from first / from last.
use nk_core::models::Song;

/// Rows of `songs` whose title, artist or cover artists contain `query` (case-insensitive,
/// trimmed); every row when the query is empty.
pub fn filter(songs: &[Song], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            q.is_empty()
                || [&s.title, &s.artist, &s.cover_artists].iter().any(|f| f.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Play order over `len` songs: as listed, or from the last one back to the first; None when
/// there is nothing to play.
pub fn order(len: usize, from_last: bool) -> Option<Vec<usize>> {
    if len == 0 {
        None
    } else if from_last {
        Some((0..len).rev().collect())
    } else {
        Some((0..len).collect())
    }
}
