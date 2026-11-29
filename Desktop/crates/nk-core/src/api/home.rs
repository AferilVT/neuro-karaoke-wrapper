//! Home screen data: trending songs, cover distribution and top genres. All public, no sign-in.
use crate::api::http::Client;
use crate::api::setlists::parse_song;
use crate::endpoints::api;
use crate::models::Song;
use crate::NkError;
use serde_json::Value;

pub fn trending_url() -> String {
    format!("{}/api/explore/trendings?days=7", api())
}

pub fn cover_distribution_url() -> String {
    format!("{}/api/stats/cover-distribution", api())
}

pub fn genres_url() -> String {
    format!("{}/api/genres/explore", api())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trending {
    pub song: Song,
    pub plays: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverDistribution {
    pub total: u32,
    pub neuro: u32,
    pub evil: u32,
    pub duet: u32,
    pub other: u32,
}

impl CoverDistribution {
    /// Neuro, Evil, Duet, Other as shares of their sum (the bar's segments).
    pub fn fractions(&self) -> [f32; 4] {
        let parts = [self.neuro, self.evil, self.duet, self.other];
        let sum: u32 = parts.iter().sum();
        if sum == 0 {
            return [0.0; 4];
        }
        parts.map(|p| p as f32 / sum as f32)
    }
}

/// The most played songs of the last 7 days, most played first, at most `limit`.
pub fn parse_trending(body: &Value, limit: usize) -> Vec<Trending> {
    let Some(arr) = body.as_array() else { return Vec::new() };
    arr.iter()
        .filter(|v| v.is_object())
        .filter_map(|v| {
            let song = parse_song(v)?;
            Some(Trending { song, plays: v.get("playCount").and_then(Value::as_u64).unwrap_or(0) })
        })
        .take(limit)
        .collect()
}

pub fn parse_cover_distribution(body: &Value) -> Option<CoverDistribution> {
    let n = |k: &str| body.get(k).and_then(Value::as_u64).map(|v| v.min(u32::MAX as u64) as u32);
    let total = n("totalSongs").filter(|&t| t > 0)?;
    Some(CoverDistribution {
        total,
        neuro: n("neuroCount").unwrap_or(0),
        evil: n("evilCount").unwrap_or(0),
        duet: n("duetCount").unwrap_or(0),
        other: n("otherCount").unwrap_or(0),
    })
}

/// (genre, song count), biggest first, at most `limit`.
pub fn parse_genres(body: &Value, limit: usize) -> Vec<(String, u32)> {
    let Some(arr) = body.as_array() else { return Vec::new() };
    let mut g: Vec<(String, u32)> = arr
        .iter()
        .filter_map(|v| {
            let name = v.get("name")?.as_str()?.trim();
            let count = v.get("songCount")?.as_u64()?;
            (!name.is_empty()).then(|| (name.to_owned(), count.min(u32::MAX as u64) as u32))
        })
        .collect();
    g.sort_by(|a, b| b.1.cmp(&a.1));
    g.truncate(limit);
    g
}

/// Everything the Home screen shows below the radio card. Each part fails on its own.
#[derive(Debug, Clone)]
pub struct HomeData {
    pub trending: Result<Vec<Trending>, String>,
    pub distribution: Option<CoverDistribution>,
    pub genres: Vec<(String, u32)>,
}

pub const TRENDING_SHOWN: usize = 10;
pub const GENRES_SHOWN: usize = 8;

/// Fetches the three parts in turn (blocking; call off the UI thread).
pub fn fetch(client: &Client) -> HomeData {
    let trending = client
        .get_json(&trending_url())
        .map(|b| parse_trending(&b, TRENDING_SHOWN))
        .map_err(|e: NkError| e.to_string());
    let distribution = client.get_json(&cover_distribution_url()).ok().and_then(|b| parse_cover_distribution(&b));
    let genres = client.get_json(&genres_url()).map(|b| parse_genres(&b, GENRES_SHOWN)).unwrap_or_default();
    HomeData { trending, distribution, genres }
}
