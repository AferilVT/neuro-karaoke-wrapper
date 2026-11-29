use nk_core::lyrics::{self, LyricLine, LyricsSource};
use nk_core::models::Song;
use serde_json::{json, Value};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn pairs(lines: &[LyricLine]) -> Vec<(u64, &str)> {
    lines.iter().map(|l| (l.ms, l.text.as_str())).collect()
}

fn line(ms: u64) -> LyricLine {
    LyricLine { ms, text: format!("{ms}") }
}

#[test]
fn timespan_forms() {
    assert_eq!(lyrics::parse_timespan("00:00:16.1000000"), Some(16_100));
    assert_eq!(lyrics::parse_timespan("00:03:04"), Some(184_000));
    assert_eq!(lyrics::parse_timespan("1.00:00:01.5"), Some(86_401_500));
    assert_eq!(lyrics::parse_timespan("x"), None);
    assert_eq!(lyrics::parse_timespan("00:61"), None);
}

#[test]
fn first_party_fixture_parses_sorted() {
    let lines = lyrics::parse_first_party(&fixture("lyrics_first_party.json"));
    assert_eq!(lines.len(), 49);
    assert_eq!(lines[0].ms, 28_880);
    assert!(lines.windows(2).all(|w| w[0].ms <= w[1].ms));
}

#[test]
fn bilingual_text_kept() {
    let lines = lyrics::parse_first_party(&json!([{"time":"00:00:01","text":"a\nb"}, {"time":"bad","text":"x"}]));
    assert_eq!(pairs(&lines), [(1000, "a\nb")]);
}

#[test]
fn lrc_tags_and_fractions() {
    let lines = lyrics::parse_lrc("[ar:x]\n[00:01.50]a\n[00:02.123]b\n[00:03][00:05.00]c\n[00:04.00]");
    assert_eq!(pairs(&lines), [(1500, "a"), (2123, "b"), (3000, "c"), (4000, ""), (5000, "c")]);
}

#[test]
fn plain_lines_spaced() {
    assert_eq!(pairs(&lyrics::parse_plain("a\n\nb")), [(0, "a"), (3000, "b")]);
}

#[test]
fn active_line_boundaries() {
    let lines = [line(1000), line(2000), line(3000)];
    assert_eq!(lyrics::active_line(&lines, 999), None);
    assert_eq!(lyrics::active_line(&lines, 1000), Some(0));
    assert_eq!(lyrics::active_line(&lines, 2999), Some(1));
    assert_eq!(lyrics::active_line(&lines, 9999), Some(2));
    assert_eq!(lyrics::active_line(&[], 5), None);
}

#[test]
fn lrclib_prefers_synced_then_plain() {
    let l = lyrics::parse_lrclib(&fixture("lrclib_search.json")).unwrap();
    assert!(l.synced);
    assert_eq!(l.source, LyricsSource::Lrclib);
    assert_eq!(l.lines[0].ms, 28_880);
    let plain = lyrics::parse_lrclib(&json!([{"syncedLyrics":null,"plainLyrics":"a\nb"}])).unwrap();
    assert!(!plain.synced);
    assert_eq!(plain.lines.len(), 2);
    assert!(lyrics::parse_lrclib(&json!([])).is_none());
    assert!(lyrics::parse_lrclib(&json!({})).is_none());
}

#[test]
fn no_server_id_skips_first_party() {
    let mut s = Song::default();
    assert_eq!(lyrics::sources_for(&s), [LyricsSource::Lrclib]);
    s.server_id = Some("1".into());
    assert_eq!(lyrics::sources_for(&s), [LyricsSource::NeuroKaraoke, LyricsSource::Lrclib]);
}

#[test]
fn urls_encode() {
    assert!(lyrics::lrclib_url("A&B", "C D").contains("track_name=A%26B&artist_name=C%20D"));
    assert!(lyrics::first_party_url("a/b").ends_with("/api/songs/a%2Fb/lyrics"));
}

#[test]
fn soundbites_have_no_lyrics_sources() {
    let s = Song {
        audio_url: "https://storage.neurokaraoke.com/soundbites/Neuro/09e39e35.mp3".into(),
        title: "Neuro-Dun-dun".into(),
        artist: "Neuro".into(),
        ..Song::default()
    };
    assert!(s.is_soundbite());
    assert!(lyrics::sources_for(&s).is_empty(), "no LRCLIB lookup for a soundbite title");
    let song = Song { audio_url: "https://storage.neurokaraoke.com/songs/x.mp3".into(), ..Song::default() };
    assert!(!song.is_soundbite());
}
