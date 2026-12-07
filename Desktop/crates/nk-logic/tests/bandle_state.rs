use nk_logic::bandle_state::*;
use nk_core::api::bandle::{AnswerSong, Attempt, Status};

fn att(number: u8, status: Status) -> Attempt {
    let guessed = (status != Status::Skipped).then(|| format!("s{number}"));
    Attempt { number, status, guessed_title: guessed.clone().map(|g| format!("Title {g}")), guessed_id: guessed, clip_secs: number as u32 }
}

fn song(id: &str, label: &str) -> AnswerSong {
    AnswerSong { id: id.into(), title: label.into(), original_artists: String::new(), cover_artists: String::new(), label: label.into() }
}

#[test]
fn a_new_game_starts_at_attempt_one() {
    let g = Game::new();
    assert_eq!(g.next_attempt(), Some(1));
    assert!(!g.finished() && !g.won());
}

#[test]
fn recording_out_of_order_is_refused() {
    let mut g = Game::new();
    assert!(!g.record(att(2, Status::Incorrect)));
    assert!(g.record(att(1, Status::Incorrect)));
    assert!(!g.record(att(1, Status::Skipped)));
    assert_eq!(g.next_attempt(), Some(2));
}

#[test]
fn a_correct_guess_finishes_and_wins() {
    let mut g = Game::new();
    g.record(att(1, Status::Skipped));
    g.record(att(2, Status::Correct));
    assert!(g.finished() && g.won());
    assert_eq!(g.next_attempt(), None);
    assert_eq!(g.answer_from_win(), Some(("s2".to_owned(), "Title s2".to_owned())));
    assert!(!g.record(att(3, Status::Incorrect)));
}

#[test]
fn six_misses_finish_without_a_win() {
    let mut g = Game::new();
    for n in 1..=MAX_ATTEMPTS {
        assert!(g.record(att(n, Status::Incorrect)));
    }
    assert!(g.finished() && !g.won());
    assert_eq!(g.next_attempt(), None);
    assert_eq!(g.answer_from_win(), None);
}

#[test]
fn resume_continues_after_the_last_attempt() {
    let g = Game::resume(vec![att(2, Status::Skipped), att(1, Status::Incorrect)]);
    assert_eq!(g.attempts().iter().map(|a| a.number).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(g.next_attempt(), Some(3));
}

#[test]
fn resume_drops_duplicate_attempts() {
    let g = Game::resume(vec![att(1, Status::Incorrect), att(1, Status::Incorrect), att(2, Status::Skipped)]);
    assert_eq!(g.attempts().len(), 2);
    assert_eq!(g.next_attempt(), Some(3));
}

#[test]
fn suggestions_match_case_insensitively_and_prefer_prefixes() {
    let songs = [song("a", "Neuro - Life (Neuro)"), song("b", "LIFE GOES ON"), song("c", "Other")];
    assert_eq!(suggestions(&songs, "  life ", 8), vec![1, 0]);
    assert_eq!(suggestions(&songs, "life", 1), vec![1]);
}

#[test]
fn suggestions_for_blank_query_are_empty() {
    let songs = [song("a", "Life")];
    assert!(suggestions(&songs, "   ", 8).is_empty());
}

#[test]
fn countdown_to_midnight_utc() {
    let midnight = 1_795_600_000 - 1_795_600_000 % 86_400;
    assert_eq!(secs_to_next_utc_day(midnight + 3_600), 82_800);
    assert_eq!(secs_to_next_utc_day(midnight), 86_400);
    assert_eq!(countdown(36_281), "10:04:41");
    assert_eq!(countdown(5), "00:00:05");
}

#[test]
fn is_today_handles_both_date_shapes() {
    let midnight = 1_795_600_000 - 1_795_600_000 % 86_400; // 2026-11-25 00:00 UTC
    let now = midnight + 50_000;
    assert!(is_today("2026-11-25T00:00:00Z", now));
    assert!(is_today("2026-11-25T00:00:00", now));
    assert!(!is_today("2026-11-24T00:00:00Z", now));
    assert!(!is_today("", now));
}

fn guest(id: &str) -> nk_core::api::bandle::Who {
    nk_core::api::bandle::Who { token: None, guest_id: id.into() }
}

// 2026-11-25 23:59:50 UTC and ten seconds later.
const BEFORE_MIDNIGHT: u64 = 1_795_651_190;
const AFTER_MIDNIGHT: u64 = BEFORE_MIDNIGHT + 10;

#[test]
fn reloads_the_first_time_and_after_a_new_day_starts() {
    let me = guest("g");
    assert!(needs_reload(None, &me, None, BEFORE_MIDNIGHT));
    let mark = LoadMark { started_at: BEFORE_MIDNIGHT, who: me.clone() };
    assert!(!needs_reload(Some(&mark), &me, Some("2026-11-25T00:00:00Z"), BEFORE_MIDNIGHT + 5));
    assert!(needs_reload(Some(&mark), &me, Some("2026-11-25T00:00:00Z"), AFTER_MIDNIGHT));
}

#[test]
fn a_load_that_has_not_answered_or_failed_is_not_restarted_every_second() {
    // The mark is set when a load starts, so a slow or failed load on the new day waits.
    let me = guest("g");
    let mark = LoadMark { started_at: AFTER_MIDNIGHT, who: me.clone() };
    assert!(!needs_reload(Some(&mark), &me, None, AFTER_MIDNIGHT + 1));
    assert!(!needs_reload(Some(&mark), &me, None, AFTER_MIDNIGHT + 300));
}

#[test]
fn signing_in_or_out_reloads() {
    let mark = LoadMark { started_at: BEFORE_MIDNIGHT, who: guest("g") };
    let signed_in = nk_core::api::bandle::Who { token: Some("t".into()), guest_id: "g".into() };
    assert!(needs_reload(Some(&mark), &signed_in, Some("2026-11-25T00:00:00Z"), BEFORE_MIDNIGHT + 1));
}

#[test]
fn a_server_still_on_yesterday_is_asked_again_after_a_short_wait() {
    // The local clock ran a little fast: the server answered with yesterday's challenge.
    let me = guest("g");
    let mark = LoadMark { started_at: AFTER_MIDNIGHT, who: me.clone() };
    let yesterday = Some("2026-11-25T00:00:00Z");
    assert!(!needs_reload(Some(&mark), &me, yesterday, AFTER_MIDNIGHT + 5));
    assert!(needs_reload(Some(&mark), &me, yesterday, AFTER_MIDNIGHT + RECHECK_SECS));
    assert!(!needs_reload(Some(&mark), &me, Some("2026-11-26T00:00:00Z"), AFTER_MIDNIGHT + RECHECK_SECS));
}

#[test]
fn clip_lengths_follow_the_website_schedule_until_the_server_says_otherwise() {
    assert_eq!(clip_lengths(&[], None), [3, 6, 9, 15, 30, 60]);
    let mut first = att(1, Status::Skipped);
    first.clip_secs = 2;
    let mut unknown = att(2, Status::Incorrect);
    unknown.clip_secs = 0;
    assert_eq!(clip_lengths(&[first, unknown], Some((3, 10))), [2, 6, 10, 15, 30, 60]);
}

#[test]
fn skip_says_how_much_longer_the_next_clip_is() {
    let lens = [3, 6, 9, 15, 30, 60];
    assert_eq!(skip_label(&lens, Some(1)), "Skip (+3s)");
    assert_eq!(skip_label(&lens, Some(5)), "Skip (+30s)");
    // The last try, a finished game, or a schedule that doesn't grow: just "Skip".
    assert_eq!(skip_label(&lens, Some(6)), "Skip");
    assert_eq!(skip_label(&lens, None), "Skip");
    assert_eq!(skip_label(&[5, 5, 9, 15, 30, 60], Some(1)), "Skip");
}

#[test]
fn clip_time_reads_like_a_player() {
    assert_eq!(clip_time(0, 30_000), "0:00 / 0:30");
    assert_eq!(clip_time(12_400, 30_000), "0:12 / 0:30");
    assert_eq!(clip_time(61_000, 60_000), "1:00 / 1:00");
}

#[test]
fn win_percent_rounds_and_survives_no_games() {
    assert_eq!(win_percent(46, 37), 80);
    assert_eq!(win_percent(3, 2), 67);
    assert_eq!(win_percent(0, 0), 0);
}
