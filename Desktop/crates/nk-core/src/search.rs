//! In-memory song search over the catalog (≈1,800 songs: a linear scan per keystroke is
//! well under a millisecond, so no debounce or fancier index).
use crate::models::Song;

/// Results shown at most (a blank query lists the first ones).
pub const MAX_RESULTS: usize = 300;

pub struct SearchIndex {
    /// One lowercased `title \n artist \n cover_artists` per song, in catalog order.
    haystacks: Vec<String>,
}

impl SearchIndex {
    pub fn new(songs: &[&Song]) -> Self {
        let haystacks =
            songs.iter().map(|s| format!("{}\n{}\n{}", s.title, s.artist, s.cover_artists).to_lowercase()).collect();
        Self { haystacks }
    }

    /// Indices of songs containing every whitespace-separated term (case-insensitive), in
    /// catalog order, at most `limit`. A blank query returns the first `limit`.
    pub fn query(&self, q: &str, limit: usize) -> Vec<usize> {
        let q = q.to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        self.haystacks
            .iter()
            .enumerate()
            .filter(|(_, h)| terms.iter().all(|t| h.contains(t)))
            .map(|(i, _)| i)
            .take(limit)
            .collect()
    }

    pub fn len(&self) -> usize {
        self.haystacks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.haystacks.is_empty()
    }
}

/// The line under the search field.
pub fn summary(indexed: usize, query: &str, matches: usize, capped: bool) -> String {
    if query.trim().is_empty() {
        return format!("{indexed} songs indexed");
    }
    let noun = if matches == 1 { "match" } else { "matches" };
    let cap = if capped { format!(" (showing first {MAX_RESULTS})") } else { String::new() };
    format!("{matches} {noun}{cap}")
}
