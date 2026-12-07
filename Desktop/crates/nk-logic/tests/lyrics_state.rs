use nk_logic::state::{LyricsState, LyricsStatus};
use nk_core::lyrics::{LyricLine, Lyrics, LyricsSource};
use nk_core::NkError;

fn lyrics(synced: bool) -> Lyrics {
    Lyrics {
        lines: vec![LyricLine { ms: 1000, text: "a".into() }, LyricLine { ms: 2000, text: "b".into() }],
        synced,
        source: LyricsSource::NeuroKaraoke,
    }
}

#[test]
fn stale_lyrics_are_dropped() {
    let mut st = LyricsState::default();
    let g1 = st.request();
    let _g2 = st.request();
    assert!(!st.on_result(g1, Ok(Some(lyrics(true)))));
    assert_eq!(st.status, LyricsStatus::Loading);
    assert!(st.lyrics.is_none());
}

#[test]
fn result_states() {
    let mut st = LyricsState::default();
    assert_eq!(st.status, LyricsStatus::Idle);
    let g = st.request();
    assert!(st.on_result(g, Ok(None)));
    assert_eq!(st.status, LyricsStatus::None);
    let g = st.request();
    assert!(st.on_result(g, Err(NkError::Network("x".into()))));
    assert_eq!(st.status, LyricsStatus::Failed);
    let g = st.request();
    assert!(st.on_result(g, Ok(Some(lyrics(true)))));
    assert_eq!(st.status, LyricsStatus::Ready);
    assert_eq!(st.lyrics.as_ref().map(|l| l.lines.len()), Some(2));
}

#[test]
fn request_clears_previous_lyrics_and_highlight() {
    let mut st = LyricsState::default();
    let g = st.request();
    st.on_result(g, Ok(Some(lyrics(true))));
    st.on_position(1500);
    st.request();
    assert!(st.lyrics.is_none());
    assert_eq!(st.active, None);
}

#[test]
fn position_reports_only_changes() {
    let mut st = LyricsState::default();
    let g = st.request();
    st.on_result(g, Ok(Some(lyrics(true))));
    assert_eq!(st.on_position(500), None);
    assert_eq!(st.on_position(1000), Some(Some(0)));
    assert_eq!(st.on_position(1500), None);
    assert_eq!(st.on_position(2000), Some(Some(1)));
    assert_eq!(st.on_position(0), Some(None), "a seek back before the first line clears it");
}

#[test]
fn unsynced_never_highlights() {
    let mut st = LyricsState::default();
    let g = st.request();
    st.on_result(g, Ok(Some(lyrics(false))));
    assert_eq!(st.on_position(5000), None);
    assert_eq!(st.active, None);
}

fn ready(synced: bool) -> LyricsState {
    let mut st = LyricsState::default();
    let g = st.request();
    assert!(st.on_result(g, Ok(Some(lyrics(synced)))));
    st
}

#[test]
fn seek_target_is_the_line_time_when_synced() {
    assert_eq!(ready(true).seek_target(1), Some(2000));
}

#[test]
fn seek_target_is_none_for_plain_lyrics() {
    assert_eq!(ready(false).seek_target(0), None);
}

#[test]
fn seek_target_is_none_out_of_range() {
    assert_eq!(ready(true).seek_target(2), None);
    assert_eq!(LyricsState::default().seek_target(0), None);
}

#[test]
fn blank_lines_show_a_note() {
    use nk_logic::state::lyric_display;
    assert_eq!(lyric_display(""), "♪");
    assert_eq!(lyric_display("  "), "♪");
    assert_eq!(lyric_display("la"), "la");
}
