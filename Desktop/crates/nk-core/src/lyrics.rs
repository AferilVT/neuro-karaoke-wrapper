//! Song lyrics: NeuroKaraoke's own timed lyrics first, lrclib.net as the fallback.
use crate::api::http::Client;
use crate::models::Song;
use crate::urls::encode_component;
use crate::{endpoints, NkError};
use serde_json::Value;

const LRCLIB: &str = "https://lrclib.net/api";
/// Spacing given to unsynced lines; only used for layout, never for highlighting.
const PLAIN_SPACING_MS: u64 = 3_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub ms: u64,
    /// May contain `\n` (bilingual lines are kept intact).
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsSource {
    NeuroKaraoke,
    Lrclib,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// Timed lines that drive the highlight; plain lyrics are shown without one.
    pub synced: bool,
    pub source: LyricsSource,
}

/// .NET `TimeSpan` text (`[d.]hh:mm:ss[.fffffff]`) in milliseconds.
pub fn parse_timespan(s: &str) -> Option<u64> {
    let mut parts = s.trim().split(':');
    let (head, mm, ss, None) = (parts.next()?, parts.next()?, parts.next()?, parts.next()) else {
        return None;
    };
    let (days, hh) = match head.split_once('.') {
        Some((d, h)) => (d.parse::<u64>().ok()?, h),
        None => (0, head),
    };
    let (hh, mm): (u64, u64) = (hh.parse().ok()?, mm.parse().ok()?);
    let (secs, frac) = ss.split_once('.').unwrap_or((ss, ""));
    let secs: u64 = secs.parse().ok()?;
    if hh >= 24 || mm >= 60 || secs >= 60 {
        return None;
    }
    Some(((days * 24 + hh) * 60 + mm) * 60_000 + secs * 1000 + fraction_ms(frac)?)
}

/// Digits after the decimal point, as milliseconds (`5` → 500, `12` → 120, `1000000` → 100).
fn fraction_ms(frac: &str) -> Option<u64> {
    if frac.is_empty() {
        return Some(0);
    }
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut digits: String = frac.chars().take(3).collect();
    while digits.len() < 3 {
        digits.push('0');
    }
    digits.parse().ok()
}

fn sorted(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.sort_by_key(|l| l.ms); // stable: equal times keep their order
    lines
}

/// `GET /api/songs/{id}/lyrics`: `[{time, text}]`; items without a readable time are skipped.
pub fn parse_first_party(body: &Value) -> Vec<LyricLine> {
    let Some(items) = body.as_array() else { return Vec::new() };
    sorted(
        items
            .iter()
            .filter_map(|item| {
                let ms = parse_timespan(item.get("time")?.as_str()?)?;
                let text = item.get("text").and_then(Value::as_str).unwrap_or("").to_owned();
                Some(LyricLine { ms, text })
            })
            .collect(),
    )
}

/// `mm:ss` or `mm:ss.f…` from an LRC tag.
fn lrc_time(tag: &str) -> Option<u64> {
    let (mm, rest) = tag.split_once(':')?;
    let (ss, frac) = rest.split_once('.').unwrap_or((rest, ""));
    let (mm, ss): (u64, u64) = (mm.trim().parse().ok()?, ss.trim().parse().ok()?);
    (ss < 60).then_some(())?;
    Some(mm * 60_000 + ss * 1000 + fraction_ms(frac)?)
}

/// LRC text. A line may carry several time tags; metadata tags (`[ar:…]`) are skipped and timed
/// empty lines kept (instrumental gaps still move the highlight).
pub fn parse_lrc(s: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for raw in s.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some((tag, tail)) = after.split_once(']') else { break };
            match lrc_time(tag) {
                Some(ms) => times.push(ms),
                None => break,
            }
            rest = tail;
        }
        let text = rest.trim();
        out.extend(times.into_iter().map(|ms| LyricLine { ms, text: text.to_owned() }));
    }
    sorted(out)
}

pub fn parse_plain(s: &str) -> Vec<LyricLine> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, text)| LyricLine { ms: i as u64 * PLAIN_SPACING_MS, text: text.to_owned() })
        .collect()
}

/// The line to highlight at `ms`: the last one that has started. `None` before the first line.
pub fn active_line(lines: &[LyricLine], ms: u64) -> Option<usize> {
    lines.partition_point(|l| l.ms <= ms).checked_sub(1)
}

pub fn first_party_url(song_id: &str) -> String {
    format!("{}/api/songs/{}/lyrics", endpoints::api(), encode_component(song_id))
}

pub fn lrclib_url(title: &str, artist: &str) -> String {
    format!("{LRCLIB}/search?track_name={}&artist_name={}", encode_component(title), encode_component(artist))
}

/// The first result with usable synced lyrics, else the first with plain lyrics.
pub fn parse_lrclib(body: &Value) -> Option<Lyrics> {
    let items = body.as_array()?;
    let text = |item: &Value, key: &str| item.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_owned);
    let synced = items.iter().filter_map(|i| text(i, "syncedLyrics")).map(|s| parse_lrc(&s)).find(|l| !l.is_empty());
    if let Some(lines) = synced {
        return Some(Lyrics { lines, synced: true, source: LyricsSource::Lrclib });
    }
    let plain = items.iter().filter_map(|i| text(i, "plainLyrics")).map(|s| parse_plain(&s)).find(|l| !l.is_empty())?;
    Some(Lyrics { lines: plain, synced: false, source: LyricsSource::Lrclib })
}

/// The sources `fetch` tries, in order. Only songs with a server id can use NeuroKaraoke's own;
/// soundbites have none (their titles would match unrelated songs on LRCLIB).
pub fn sources_for(song: &Song) -> Vec<LyricsSource> {
    let mut v = Vec::with_capacity(2);
    if song.is_soundbite() {
        return v;
    }
    if song.server_id.is_some() {
        v.push(LyricsSource::NeuroKaraoke);
    }
    v.push(LyricsSource::Lrclib);
    v
}

/// Lyrics for `song`, or `Ok(None)` when neither source has any. `Err` only when LRCLIB could
/// not be reached and NeuroKaraoke gave nothing.
pub fn fetch(client: &Client, song: &Song) -> Result<Option<Lyrics>, NkError> {
    for source in sources_for(song) {
        match source {
            LyricsSource::NeuroKaraoke => {
                let Some(id) = &song.server_id else { continue };
                if let Ok(body) = client.get_json(&first_party_url(id)) {
                    let lines = parse_first_party(&body);
                    if !lines.is_empty() {
                        return Ok(Some(Lyrics { lines, synced: true, source }));
                    }
                }
            }
            LyricsSource::Lrclib => {
                let artist = if song.artist.trim().is_empty() { &song.cover_artists } else { &song.artist };
                return match client.get_json(&lrclib_url(&song.title, artist)) {
                    Ok(body) => Ok(parse_lrclib(&body)),
                    Err(NkError::Http(404)) => Ok(None),
                    Err(e) => Err(e),
                };
            }
        }
    }
    Ok(None)
}
