use nk_core::api::bandle::*;
use serde_json::Value;

fn fx(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/bandle/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn parses_a_fresh_play_status() {
    let s = parse_play_status(&fx("has_played_fresh.json"));
    assert!(!s.has_played && !s.in_progress && s.attempts.is_empty());
}

#[test]
fn parses_play_status_in_progress() {
    let s = parse_play_status(&fx("has_played_in_progress.json"));
    assert!(s.in_progress && !s.has_played);
    assert_eq!(s.attempts.len(), 2);
    let two = s.attempts.iter().find(|a| a.number == 2).unwrap();
    assert_eq!(two.status, Status::Skipped);
    let one = s.attempts.iter().find(|a| a.number == 1).unwrap();
    assert_eq!(one.status, Status::Incorrect);
    assert_eq!(one.guessed_title.as_deref(), Some("Song B"));
}

#[test]
fn parses_today_and_its_invalid_message() {
    let t = parse_today(&fx("today.json")).unwrap();
    assert!(!t.id.is_empty() && t.invalid.is_none());
    assert_eq!(t.date, "2026-11-25T00:00:00");
    let bad = parse_today(&fx("today_invalid.json")).unwrap();
    assert_eq!(bad.invalid.as_deref(), Some("Today's clip was broken, sorry!"));
}

#[test]
fn parses_answer_songs() {
    let s = parse_songs(&fx("songs.json"));
    assert_eq!(s.len(), 3);
    assert_eq!(s[1].id, "song-b");
    assert_eq!(s[1].label, "Artist B - Beta (Evil)");
    assert_eq!(s[2].original_artists, "PinocchioP");
}

#[test]
fn parses_a_clip() {
    let c = parse_clip(&fx("audio.json")).unwrap();
    assert_eq!((c.attempt, c.clip_secs, c.effect), (2, 2, 1));
    assert_eq!(c.url, "https://example.invalid/clip2.mp3");
}

#[test]
fn parses_attempt_reply() {
    let a = parse_attempt(&fx("attempt.json")).unwrap();
    assert_eq!((a.number, a.status, a.clip_secs), (1, Status::Correct, 1));
    assert_eq!(a.guessed_id.as_deref(), Some("song-a"));
}

#[test]
fn parses_finished_loss_with_artist_object() {
    let f = parse_finished(&fx("complete_loss.json")).unwrap();
    assert!(!f.won);
    assert_eq!(f.attempts.len(), 6);
    assert_eq!(f.song_id, "song-c");
    assert_eq!(f.artist, "PinocchioP");
}

#[test]
fn parses_user_data_distribution() {
    let u = parse_user_data(&fx("user_data.json"));
    assert_eq!((u.streak, u.longest_streak, u.played, u.won), (3, 5, 10, 8));
    assert_eq!(u.distribution, [4, 2, 1, 1, 0, 0]);
    let last = u.last.unwrap();
    assert!(last.won);
    assert_eq!(last.artist, "Artist A");
    assert_eq!(u.last_date.as_deref(), Some("2026-11-25T00:00:00Z"));
}

#[test]
fn parses_board_today_rows_like_the_website_table() {
    let page = parse_board(Board::Today, &fx("board_today.json"));
    assert_eq!(page.rows.len(), 2);
    let (a, b) = (&page.rows[0], &page.rows[1]);
    assert_eq!((a.rank, a.name.as_str()), (1, "player_one"));
    assert_eq!((a.score.as_str(), a.middle.as_str(), a.last.as_str(), a.perfect), ("1,000", "1/6", "00:05", true));
    assert_eq!((b.middle.as_str(), b.last.as_str(), b.perfect, b.avatar.as_str()), ("2/6", "01:15", false, ""));
}

#[test]
fn parses_board_today_summary() {
    let page = parse_board(Board::Today, &fx("board_today.json"));
    assert_eq!(page.title, "Wednesday, November 25, 2026");
    let stats: Vec<(&str, &str, &str, Option<bool>)> =
        page.stats.iter().map(|s| (s.label.as_str(), s.value.as_str(), s.rate.as_str(), s.good)).collect();
    assert_eq!(
        stats,
        vec![
            ("Total Players", "3", "", None),
            ("Wins", "2", "67%", Some(true)),
            ("Losses", "1", "33%", Some(false)),
            ("Avg Attempt", "1.5", "", None),
            // The mean of the listed players' times: 5 s and 75 s.
            ("Avg Time", "00:40", "", None),
        ]
    );
}

#[test]
fn parses_board_weekly_rows_and_title() {
    let page = parse_board(Board::Week, &fx("board_weekly.json"));
    let r = &page.rows[0];
    assert_eq!((r.score.as_str(), r.middle.as_str(), r.last.as_str()), ("35,585", "3/3", "100%"));
    assert_eq!(page.title, "Week 48, 2026");
    assert_eq!(page.stats.len(), 1);
    assert_eq!((page.stats[0].label.as_str(), page.stats[0].value.as_str()), ("Total Players", "1"));
}

#[test]
fn parses_board_monthly_and_all_time_titles_and_totals() {
    let month = serde_json::json!({"month": 11, "year": 2026, "monthName": "November", "totalPlayers": 5, "entries": []});
    assert_eq!(parse_board(Board::Month, &month).title, "November 2026");
    let all = serde_json::json!({"totalPlayers": 9, "entries": [
        {"rank": 1, "userId": "u1", "username": "player_one", "totalScore": 1234567, "totalGamesPlayed": 40, "totalGamesWon": 30, "winRate": 75.0}
    ]});
    let page = parse_board(Board::AllTime, &all);
    assert_eq!(page.title, "All time");
    let r = &page.rows[0];
    assert_eq!((r.score.as_str(), r.middle.as_str(), r.last.as_str()), ("1,234,567", "30/40", "75%"));
}

#[test]
fn board_columns_differ_between_today_and_the_rest() {
    assert_eq!(Board::Today.columns(), ["Score", "Attempt", "Time"]);
    assert_eq!(Board::AllTime.columns(), ["Score", "Won", "Win %"]);
}

#[test]
fn parses_ranks_with_zero_as_unranked() {
    let r = parse_ranks(&fx("ranks.json"));
    assert_eq!((r.daily, r.weekly, r.monthly, r.global), (Some(4), None, Some(12), Some(150)));
}

#[test]
fn parses_global_today() {
    let g = parse_global_today(&fx("global_today.json")).unwrap();
    assert_eq!(g.players, 40);
    assert!((g.win_rate - 92.5).abs() < 1e-3 && (g.average_attempt - 1.92).abs() < 1e-3);
}

#[test]
fn complete_body_uses_api_field_names() {
    let attempts = vec![Attempt { number: 1, status: Status::Skipped, guessed_id: None, guessed_title: None, clip_secs: 1 }];
    let b = complete_body(&CompleteBody {
        won: false,
        attempt_number: 1,
        song_id: String::new(),
        song_title: String::new(),
        artist: String::new(),
        attempts,
    });
    assert_eq!(b["excludeFromLeaderboard"], false);
    assert_eq!(b["mode"], 0);
    assert_eq!(b["won"], false);
    assert_eq!(b["attemptNumber"], 1);
    assert_eq!(b["attempts"][0]["attemptNumber"], 1);
    assert_eq!(b["attempts"][0]["status"], 2);
    assert!(b["attempts"][0]["guessedSongId"].is_null());
}

#[test]
fn attempt_body_for_guess_and_skip() {
    let g = attempt_body(2, Some("song-a"));
    assert_eq!((g["attemptNumber"].as_i64(), g["isSkip"].as_bool(), g["guessedSongId"].as_str()), (Some(2), Some(false), Some("song-a")));
    let s = attempt_body(3, None);
    assert_eq!(s["isSkip"], true);
    assert!(s["guessedSongId"].is_null());
    assert_eq!(s["mode"], 0);
}

#[test]
fn guest_headers_and_bearer_headers() {
    let guest = Who { token: None, guest_id: "g1".into() };
    assert_eq!(guest.headers(), vec![("X-Guest-Id", "g1".to_owned())]);
    assert_eq!(guest.public_headers(), vec![("X-Guest-Id", "g1".to_owned())]);
    let me = Who { token: Some("t".into()), guest_id: "g1".into() };
    assert_eq!(me.headers(), vec![("Authorization", "Bearer t".to_owned())]);
    assert_eq!(me.public_headers().len(), 2);
}

#[test]
fn urls_select_normal_mode_and_the_full_song_list() {
    let s = songs_url();
    assert!(s.ends_with("/api/dailychallenge/songs?mode=0&limit=5000"), "{s}");
    assert!(clip_url(3).ends_with("/api/dailychallenge/audio/3?mode=0"));
    assert!(board_url(Board::AllTime).ends_with("/api/dailychallenge/leaderboard/global?mode=0&limit=100"));
    assert!(ranks_url("a b").ends_with("/leaderboard/user/a%20b/ranks"));
}

#[test]
fn effect_labels() {
    assert_eq!(effect_label(0), "");
    assert_eq!(effect_label(1), "Reversed");
    assert_eq!(effect_label(99), "Effect");
}

#[test]
fn guest_ids_are_random_v4_uuids() {
    let a = new_guest_id();
    let b = new_guest_id();
    assert_ne!(a, b);
    let parts: Vec<&str> = a.split('-').collect();
    assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), vec![8, 4, 4, 4, 12]);
    assert!(parts[2].starts_with('4'));
    assert!(matches!(parts[3].chars().next(), Some('8' | '9' | 'a' | 'b')));
    assert!(a.chars().all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
}
