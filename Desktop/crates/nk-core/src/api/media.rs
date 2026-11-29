//! Soundbites, quotes, videos and the stats dashboard. All public; the three lists page by
//! 1-based `page` with `pageSize` (the server caps it at 50).
use crate::api::http::Client;
use crate::endpoints::api;
use crate::models::{Singer, Song};
use crate::urls::encode_component;
use crate::NkError;
use serde_json::Value;

pub const PAGE_SIZE: usize = 50;

#[derive(Debug, Clone, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// The server's total for this filter (0 when it didn't say).
    pub total: usize,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn num(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(|n| n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0)
}

/// "2026-10-04T00:00:00" -> "2026-10-04".
fn day(v: &Value, key: &str) -> Option<String> {
    text(v, key).map(|d| d.get(..10).unwrap_or(&d).to_owned())
}

fn page_of<T>(body: &Value, parse: impl Fn(&Value) -> Option<T>) -> Page<T> {
    let items = body
        .get("items")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|v| v.is_object()).filter_map(&parse).collect())
        .unwrap_or_default();
    Page { items, total: num(body, "totalCount") as usize }
}

fn list_url(path: &str, page: usize, extra: &[(&str, String)]) -> String {
    let mut u = format!("{}/api/{path}?page={}&pageSize={PAGE_SIZE}", api(), page.max(1));
    for (k, v) in extra {
        if !v.is_empty() {
            u.push_str(&format!("&{k}={v}"));
        }
    }
    u
}

fn search_param(search: &str) -> String {
    encode_component(search.trim())
}

// ---- soundbites -------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Soundbite {
    pub id: String,
    pub title: String,
    pub duration_s: u64,
    pub audio_url: String,
    pub image_url: Option<String>,
    pub uploaded_by: String,
    pub play_count: u64,
    /// 0 Neuro, 1 Evil, 2 Vedal, 3 Other.
    pub tag: u8,
}

pub fn soundbite_tag_label(tag: u8) -> &'static str {
    match tag {
        0 => "Neuro",
        1 => "Evil",
        2 => "Vedal",
        _ => "Other",
    }
}

impl Soundbite {
    /// Played through the normal player. No server id: soundbite ids are not song ids.
    pub fn to_song(&self) -> Song {
        Song {
            server_id: None,
            title: self.title.clone(),
            artist: soundbite_tag_label(self.tag).to_owned(),
            cover_artists: String::new(),
            cover_url: self.image_url.clone(),
            audio_url: self.audio_url.clone(),
            duration_ms: self.duration_s * 1000,
            singer: if self.tag == 1 { Singer::Evil } else { Singer::Neuro },
            art_credit: None,
        }
    }
}

/// `tag`: "Neuro" / "Evil" / "Vedal" / "Other", or None for all.
pub fn soundbites_url(page: usize, tag: Option<&str>, search: &str) -> String {
    list_url("soundbites", page, &[("tag", tag.unwrap_or("").to_owned()), ("search", search_param(search))])
}

pub fn parse_soundbites(body: &Value) -> Page<Soundbite> {
    page_of(body, |v| {
        Some(Soundbite {
            id: text(v, "id").unwrap_or_default(),
            title: text(v, "title").unwrap_or_else(|| "Soundbite".into()),
            duration_s: num(v, "duration"),
            audio_url: text(v, "audioUrl")?,
            image_url: text(v, "imageUrl"),
            uploaded_by: text(v, "uploadedBy").unwrap_or_default(),
            play_count: num(v, "playCount"),
            tag: num(v, "tag").min(255) as u8,
        })
    })
}

pub fn fetch_soundbites(client: &Client, page: usize, tag: Option<&str>, search: &str) -> Result<Page<Soundbite>, NkError> {
    client.get_json(&soundbites_url(page, tag, search)).map(|b| parse_soundbites(&b))
}

// ---- quotes -----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub id: String,
    pub text: String,
    /// 0 Neuro, 1 Evil, 3 Neuro (Hiyori).
    pub character: u8,
    pub date: Option<String>,
    pub submitter: String,
    pub upvotes: u64,
    pub source_url: Option<String>,
    pub clip_url: Option<String>,
}

pub fn quote_character_label(c: u8) -> &'static str {
    match c {
        1 => "Evil",
        3 => "Neuro (Hiyori)",
        _ => "Neuro",
    }
}

pub fn quotes_url(page: usize, character: Option<u8>, search: &str) -> String {
    let c = character.map(|c| c.to_string()).unwrap_or_default();
    list_url("quotes", page, &[("character", c), ("search", search_param(search))])
}

pub fn parse_quotes(body: &Value) -> Page<Quote> {
    page_of(body, |v| {
        Some(Quote {
            id: text(v, "id").unwrap_or_default(),
            text: text(v, "quoteText")?,
            character: num(v, "character").min(255) as u8,
            date: day(v, "date"),
            submitter: text(v, "submitterName").unwrap_or_default(),
            upvotes: num(v, "upvotes"),
            source_url: text(v, "sourceUrl"),
            clip_url: v.get("video").filter(|x| x.is_object()).and_then(|x| text(x, "url")),
        })
    })
}

pub fn fetch_quotes(client: &Client, page: usize, character: Option<u8>, search: &str) -> Result<Page<Quote>, NkError> {
    client.get_json(&quotes_url(page, character, search)).map(|b| parse_quotes(&b))
}

// ---- videos -----------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    pub id: String,
    pub name: String,
    pub description: String,
    pub url: String,
    pub thumbnail_url: Option<String>,
    pub duration_s: u64,
    pub date: Option<String>,
    pub watchalong: bool,
}

pub fn videos_url(page: usize, search: &str) -> String {
    list_url("videos", page, &[("search", search_param(search))])
}

pub fn parse_videos(body: &Value) -> Page<Video> {
    page_of(body, |v| {
        Some(Video {
            id: text(v, "id").unwrap_or_default(),
            name: text(v, "name").unwrap_or_else(|| "Video".into()),
            description: text(v, "description").unwrap_or_default(),
            url: text(v, "url")?,
            thumbnail_url: text(v, "thumbnailUrl"),
            duration_s: num(v, "duration"),
            date: day(v, "createdDate"),
            watchalong: v.get("isWatchalong").and_then(Value::as_bool).unwrap_or(false),
        })
    })
}

pub fn fetch_videos(client: &Client, page: usize, search: &str) -> Result<Page<Video>, NkError> {
    client.get_json(&videos_url(page, search)).map(|b| parse_videos(&b))
}

// ---- stats dashboard --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Range {
    #[default]
    Today,
    Week,
    Month,
    All,
}

impl Range {
    pub fn param(self) -> &'static str {
        match self {
            Range::Today => "today",
            Range::Week => "7d",
            Range::Month => "30d",
            Range::All => "all",
        }
    }

    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Range::Week,
            2 => Range::Month,
            3 => Range::All,
            _ => Range::Today,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TopSong {
    pub server_id: String,
    /// "Artist - Title (Singer)", as the server formats it.
    pub title: String,
    pub plays: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dashboard {
    pub plays: u64,
    pub listeners: u64,
    pub avg_session: String,
    pub top_genre: String,
    pub unique_songs: u64,
    pub plays_trend: Option<f64>,
    pub listeners_trend: Option<f64>,
    pub top_songs: Vec<TopSong>,
    pub top_artists: Vec<(String, u64)>,
    pub cover_artists: Vec<(String, u64)>,
    pub genres: Vec<(String, u64)>,
    pub over_time: Vec<(String, u64)>,
}

pub fn dashboard_url(range: Range) -> String {
    format!("{}/api/dashboard/summary?range={}", api(), range.param())
}

fn named(body: &Value, outer: &str, inner: &str) -> Vec<(String, u64)> {
    body.get(outer)
        .and_then(|o| o.get(inner))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| Some((text(v, "name")?, num(v, "plays")))).collect())
        .unwrap_or_default()
}

pub fn parse_dashboard(body: &Value) -> Option<Dashboard> {
    let stats = body.get("stats").filter(|s| s.is_object())?;
    let trends = stats.get("trends");
    let trend = |k: &str| trends.and_then(|t| t.get(k)).and_then(Value::as_f64);
    let over = body.get("playsOverTime");
    let labels = over.and_then(|o| o.get("labels")).and_then(Value::as_array);
    let data = over.and_then(|o| o.get("data")).and_then(Value::as_array);
    let over_time = match (labels, data) {
        (Some(l), Some(d)) => l
            .iter()
            .zip(d)
            .map(|(l, d)| (l.as_str().unwrap_or("").to_owned(), d.as_u64().unwrap_or(0)))
            .collect(),
        _ => Vec::new(),
    };
    let top_songs = body
        .get("topSongs")
        .and_then(|o| o.get("songs"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| Some(TopSong { server_id: text(v, "id")?, title: text(v, "title")?, plays: num(v, "plays") }))
                .collect()
        })
        .unwrap_or_default();
    Some(Dashboard {
        plays: num(stats, "plays"),
        listeners: num(stats, "uniqueListeners"),
        avg_session: text(stats, "avgSession").unwrap_or_default(),
        top_genre: text(stats, "topGenre").unwrap_or_default(),
        unique_songs: num(stats, "uniqueSongsPlayed"),
        plays_trend: trend("playsVsPrev"),
        listeners_trend: trend("uniqueListenersVsPrev"),
        top_songs,
        top_artists: named(body, "topArtists", "artists"),
        cover_artists: named(body, "coverArtists", "coverArtists"),
        genres: named(body, "genres", "genres"),
        over_time,
    })
}

pub fn fetch_dashboard(client: &Client, range: Range) -> Result<Dashboard, NkError> {
    let body = client.get_json(&dashboard_url(range))?;
    parse_dashboard(&body).ok_or_else(|| NkError::Decode("unexpected stats response".into()))
}

/// "▲ 10.4% vs previous", one decimal at most.
pub fn trend_label(t: Option<f64>) -> String {
    match t {
        None => String::new(),
        Some(t) if t.abs() < 0.05 => "No change vs previous".into(),
        Some(t) => {
            let n = format!("{:.1}", t.abs());
            let n = n.strip_suffix(".0").unwrap_or(&n);
            format!("{} {n}% vs previous", if t > 0.0 { "▲" } else { "▼" })
        }
    }
}

/// "0:14", "1:02:05"; empty for 0.
pub fn duration_label(secs: u64) -> String {
    match (secs / 3600, secs % 3600 / 60, secs % 60) {
        (0, 0, 0) => String::new(),
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

/// "YYYY-MM-DD" (UTC) for a Unix time (Howard Hinnant's civil_from_days).
pub fn iso_day(unix_secs: u64) -> String {
    let z = (unix_secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today in UTC, as `iso_day`.
pub fn today() -> String {
    iso_day(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// `date` unless it is after `today` (some videos carry impossible future dates).
pub fn not_after(date: Option<&str>, today: &str) -> Option<String> {
    date.filter(|d| *d <= today).map(str::to_owned)
}
