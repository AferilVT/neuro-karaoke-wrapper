//! The Daily Bandle Challenge (`/api/dailychallenge/*`): guess today's song in 6 tries.
//! Normal mode only. Callers are a signed-in user (bearer token) or a guest (`X-Guest-Id`).
use crate::api::http::Client;
use crate::urls::encode_component;
use crate::{endpoints, NkError};
use serde_json::{json, Value};

pub const MODE: i32 = 0;

/// Who is playing: the bearer token when signed in, and the guest id (always present).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Who {
    pub token: Option<String>,
    pub guest_id: String,
}

impl Who {
    /// Identity for session calls: the token if signed in, otherwise the guest id.
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        match &self.token {
            Some(t) => vec![("Authorization", format!("Bearer {t}"))],
            None => vec![("X-Guest-Id", self.guest_id.clone())],
        }
    }

    /// For `/today` and `/songs`: the guest id always (they fail without one), plus the token.
    pub fn public_headers(&self) -> Vec<(&'static str, String)> {
        let mut h = vec![("X-Guest-Id", self.guest_id.clone())];
        if let Some(t) = &self.token {
            h.push(("Authorization", format!("Bearer {t}")));
        }
        h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Correct,
    Incorrect,
    Skipped,
}

impl Status {
    fn from_code(n: i64) -> Self {
        match n {
            0 => Self::Correct,
            2 => Self::Skipped,
            _ => Self::Incorrect,
        }
    }
    fn code(self) -> i64 {
        match self {
            Self::Correct => 0,
            Self::Incorrect => 1,
            Self::Skipped => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub number: u8,
    pub status: Status,
    pub guessed_id: Option<String>,
    pub guessed_title: Option<String>,
    pub clip_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Today {
    pub id: String,
    pub date: String,
    /// Why today's challenge can't be played, when it can't.
    pub invalid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayStatus {
    pub has_played: bool,
    pub in_progress: bool,
    pub attempts: Vec<Attempt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub attempt: u8,
    pub clip_secs: u32,
    pub url: String,
    pub effect: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerSong {
    pub id: String,
    pub title: String,
    pub original_artists: String,
    pub cover_artists: String,
    /// "Artist - Title (Singer)", as the site's guess box shows it.
    pub label: String,
}

/// A finished game: from `/complete`, or `user/data`'s last result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub won: bool,
    pub attempts: Vec<Attempt>,
    pub song_id: String,
    pub song_title: String,
    pub artist: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UserData {
    pub streak: u32,
    pub longest_streak: u32,
    pub played: u32,
    pub won: u32,
    /// Wins on attempt 1..=6.
    pub distribution: [u32; 6],
    pub last: Option<Finished>,
    /// The last result's challenge date.
    pub last_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GlobalToday {
    pub players: u32,
    pub win_rate: f32,
    pub average_attempt: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Board {
    Today,
    Week,
    Month,
    AllTime,
}

impl Board {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Week,
            2 => Self::Month,
            3 => Self::AllTime,
            _ => Self::Today,
        }
    }
    fn path(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Week => "weekly",
            Self::Month => "monthly",
            Self::AllTime => "global",
        }
    }
    /// The table's three figure columns, as the website heads them.
    pub fn columns(self) -> [&'static str; 3] {
        match self {
            Self::Today => ["Score", "Attempt", "Time"],
            _ => ["Score", "Won", "Win %"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRow {
    pub rank: u32,
    pub user_id: String,
    pub name: String,
    pub avatar: String,
    /// "11,946"
    pub score: String,
    /// Today: the winning attempt ("1/6"); the other boards: games won of played ("3/4").
    pub middle: String,
    /// Today: time taken ("00:05"); the other boards: win rate ("75%").
    pub last: String,
    /// Today: solved on the first clip (the website's star).
    pub perfect: bool,
}

/// One figure over the table ("Wins 40 87%"). `good` colours the rate: green, red or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardStat {
    pub label: String,
    pub value: String,
    pub rate: String,
    pub good: Option<bool>,
}

/// A leaderboard: what it covers ("Saturday, November 28, 2026", "Week 48, 2026"), the figures
/// over it, and its rows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoardPage {
    pub title: String,
    pub stats: Vec<BoardStat>,
    pub rows: Vec<BoardRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ranks {
    pub daily: Option<u32>,
    pub weekly: Option<u32>,
    pub monthly: Option<u32>,
    pub global: Option<u32>,
}

pub struct CompleteBody {
    pub won: bool,
    pub attempt_number: u8,
    pub song_id: String,
    pub song_title: String,
    pub artist: String,
    pub attempts: Vec<Attempt>,
}

/// A new guest id: a random (v4) UUID, as the website makes with `crypto.randomUUID()`.
pub fn new_guest_id() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("OS random source");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

// ---- URLs ---------------------------------------------------------------------------------------

fn base() -> String {
    format!("{}/api/dailychallenge", endpoints::api())
}

pub fn has_played_url() -> String {
    format!("{}/has-played?mode={MODE}", base())
}
pub fn user_data_url() -> String {
    format!("{}/user/data?mode={MODE}", base())
}
pub fn today_url() -> String {
    format!("{}/today?mode={MODE}", base())
}
pub fn start_url() -> String {
    format!("{}/start?mode={MODE}", base())
}
pub fn clip_url(attempt: u8) -> String {
    format!("{}/audio/{attempt}?mode={MODE}", base())
}
/// The whole answer list: without a big `limit` the server leaves songs out, even today's answer.
pub fn songs_url() -> String {
    format!("{}/songs?mode={MODE}&limit=5000", base())
}
pub fn attempt_url() -> String {
    format!("{}/attempt", base())
}
pub fn complete_url() -> String {
    format!("{}/complete", base())
}
pub fn board_url(board: Board) -> String {
    format!("{}/leaderboard/{}?mode={MODE}&limit=100", base(), board.path())
}
pub fn ranks_url(user_id: &str) -> String {
    format!("{}/leaderboard/user/{}/ranks", base(), encode_component(user_id))
}
/// Includes today's answer: only call it once the game is over.
pub fn global_today_url() -> String {
    format!("{}/stats/global/today", base())
}

// ---- bodies -------------------------------------------------------------------------------------

pub fn start_body() -> Value {
    json!({ "excludeFromLeaderboard": false, "mode": MODE })
}

/// A guess (`Some(song id)`) or a skip (`None`).
pub fn attempt_body(attempt: u8, guess: Option<&str>) -> Value {
    json!({ "attemptNumber": attempt, "guessedSongId": guess, "isSkip": guess.is_none(), "mode": MODE })
}

fn attempt_json(a: &Attempt) -> Value {
    json!({
        "attemptNumber": a.number,
        "status": a.status.code(),
        "guessedSongId": a.guessed_id,
        "guessedSongTitle": a.guessed_title,
        "clipLength": a.clip_secs,
    })
}

pub fn complete_body(b: &CompleteBody) -> Value {
    json!({
        "won": b.won,
        "attemptNumber": b.attempt_number,
        "songId": b.song_id,
        "songTitle": b.song_title,
        "artist": b.artist,
        "attempts": b.attempts.iter().map(attempt_json).collect::<Vec<_>>(),
        "excludeFromLeaderboard": false,
        "mode": MODE,
    })
}

// ---- parsers ------------------------------------------------------------------------------------

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}
fn opt_s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|x| !x.is_empty()).map(str::to_owned)
}
fn n(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(|x| x.as_u64().or_else(|| x.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0)
}
fn f(v: &Value, key: &str) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn parse_attempt_value(v: &Value) -> Option<Attempt> {
    let number = v.get("attemptNumber")?.as_u64()? as u8;
    Some(Attempt {
        number,
        status: Status::from_code(v.get("status").and_then(Value::as_i64).unwrap_or(1)),
        guessed_id: opt_s(v, "guessedSongId"),
        guessed_title: opt_s(v, "guessedSongTitle"),
        clip_secs: n(v, "clipLength") as u32,
    })
}

fn attempts(v: Option<&Value>) -> Vec<Attempt> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(parse_attempt_value).collect()).unwrap_or_default()
}

pub fn parse_play_status(v: &Value) -> PlayStatus {
    PlayStatus {
        has_played: v.get("hasPlayed").and_then(Value::as_bool).unwrap_or(false),
        in_progress: v.get("inProgress").and_then(Value::as_bool).unwrap_or(false),
        attempts: attempts(v.get("progress").and_then(|p| p.get("attempts"))),
    }
}

pub fn parse_today(v: &Value) -> Result<Today, NkError> {
    let id = opt_s(v, "id").ok_or_else(|| NkError::Parse("no challenge today".into()))?;
    let invalid = v
        .get("isInvalid")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        .then(|| opt_s(v, "invalidationMessage").unwrap_or_else(|| "Today's challenge isn't available.".into()));
    Ok(Today { id, date: s(v, "date"), invalid })
}

pub fn parse_songs(v: &Value) -> Vec<AnswerSong> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let id = opt_s(x, "songId")?;
                    let title = s(x, "title");
                    let label = opt_s(x, "formattedName").unwrap_or_else(|| title.clone());
                    Some(AnswerSong {
                        id,
                        title,
                        original_artists: s(x, "originalArtists"),
                        cover_artists: s(x, "coverArtists"),
                        label,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_clip(v: &Value) -> Result<Clip, NkError> {
    let url = opt_s(v, "audioUrl").ok_or_else(|| NkError::Parse("clip has no audio".into()))?;
    Ok(Clip {
        attempt: n(v, "attemptNumber") as u8,
        clip_secs: n(v, "clipLength") as u32,
        url,
        effect: v.get("effect").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

pub fn parse_attempt(v: &Value) -> Result<Attempt, NkError> {
    parse_attempt_value(v).ok_or_else(|| NkError::Parse("attempt reply has no attempt number".into()))
}

/// `artist` comes as a string or as an `{ name }` object.
fn artist(v: &Value) -> String {
    match v.get("artist") {
        Some(Value::String(a)) => a.clone(),
        Some(o @ Value::Object(_)) => s(o, "name"),
        _ => String::new(),
    }
}

pub fn parse_finished(v: &Value) -> Result<Finished, NkError> {
    if !v.is_object() {
        return Err(NkError::Parse("no result".into()));
    }
    Ok(Finished {
        won: v.get("won").and_then(Value::as_bool).unwrap_or(false),
        attempts: attempts(v.get("attempts")),
        song_id: s(v, "songId"),
        song_title: s(v, "songTitle"),
        artist: artist(v),
    })
}

pub fn parse_user_data(v: &Value) -> UserData {
    let mut distribution = [0u32; 6];
    if let Some(d) = v.get("attemptDistribution") {
        for (i, slot) in distribution.iter_mut().enumerate() {
            *slot = n(d, &(i + 1).to_string()) as u32;
        }
    }
    let last = v.get("lastResult").filter(|x| x.is_object());
    UserData {
        streak: n(v, "streak") as u32,
        longest_streak: n(v, "longestStreak") as u32,
        played: n(v, "gamesPlayed") as u32,
        won: n(v, "gamesWon") as u32,
        distribution,
        last: last.and_then(|l| parse_finished(l).ok()),
        last_date: last.and_then(|l| opt_s(l, "challengeDate")),
    }
}

pub fn parse_global_today(v: &Value) -> Result<GlobalToday, NkError> {
    if !v.is_object() {
        return Err(NkError::Parse("no stats".into()));
    }
    Ok(GlobalToday { players: n(v, "totalPlayers") as u32, win_rate: f(v, "winRate"), average_attempt: f(v, "averageAttempt") })
}

fn grouped(x: u64) -> String {
    let digits = x.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "00:01:15.5" in seconds.
fn span_secs(text: &str) -> u64 {
    let mut parts = text.split(':');
    let h: u64 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let m: u64 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let sec: u64 = parts.next().and_then(|x| x.split('.').next()?.parse().ok()).unwrap_or(0);
    h * 3600 + m * 60 + sec
}

/// 75 → "01:15", as the website's table shows times; with hours, "1:02:03".
fn mm_ss(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// "2026-11-28T00:00:00Z" → "Saturday, November 28, 2026" ("" if it isn't a date).
fn long_date(date: &str) -> String {
    let field = |a: usize, b: usize| date.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (field(0, 4), field(5, 7), field(8, 10)) else { return String::new() };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return String::new();
    }
    // Howard Hinnant's days-from-civil; day 0 (1970-01-01) was a Thursday.
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    format!("{}, {} {d}, {y}", DAYS[days.rem_euclid(7) as usize], MONTHS[m as usize - 1])
}

fn percent(x: f32) -> String {
    format!("{}%", x.round() as i64)
}

fn plain(label: &str, value: String) -> BoardStat {
    BoardStat { label: label.to_owned(), value, rate: String::new(), good: None }
}

pub fn parse_board(board: Board, v: &Value) -> BoardPage {
    let entries = v.get("entries").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let rows: Vec<BoardRow> = entries
        .iter()
        .map(|e| {
            let score = if e.get("totalScore").is_some() { n(e, "totalScore") } else { n(e, "score") };
            let (middle, last) = match board {
                Board::Today => (format!("{}/6", n(e, "attemptNumber")), mm_ss(span_secs(&s(e, "timeSpent")))),
                _ => {
                    let pick = |a: &str, b: &str| if e.get(a).is_some() { n(e, a) } else { n(e, b) };
                    let (won, played) = (pick("gamesWon", "totalGamesWon"), pick("gamesPlayed", "totalGamesPlayed"));
                    (format!("{won}/{played}"), percent(f(e, "winRate")))
                }
            };
            BoardRow {
                rank: n(e, "rank") as u32,
                user_id: s(e, "userId"),
                name: s(e, "username"),
                avatar: s(e, "userAvatarUrl"),
                score: grouped(score),
                middle,
                last,
                perfect: board == Board::Today && e.get("isPerfect").and_then(Value::as_bool).unwrap_or(false),
            }
        })
        .collect();
    let players = if v.get("totalPlaysIncludingGuests").is_some() { n(v, "totalPlaysIncludingGuests") } else { n(v, "totalPlayers") };
    let (title, stats) = match board {
        Board::Today => {
            let times: Vec<u64> = entries.iter().map(|e| span_secs(&s(e, "timeSpent"))).collect();
            let avg_time = if times.is_empty() { "–".to_owned() } else { mm_ss(times.iter().sum::<u64>() / times.len() as u64) };
            let stats = vec![
                plain("Total Players", grouped(players)),
                BoardStat { label: "Wins".into(), value: grouped(n(v, "totalWins")), rate: percent(f(v, "winRate")), good: Some(true) },
                BoardStat { label: "Losses".into(), value: grouped(n(v, "totalLosses")), rate: percent(f(v, "lossRate")), good: Some(false) },
                plain("Avg Attempt", format!("{:.1}", f(v, "averageAttempt"))),
                plain("Avg Time", avg_time),
            ];
            (long_date(&s(v, "date")), stats)
        }
        Board::Week => (format!("Week {}, {}", n(v, "weekNumber"), n(v, "year")), vec![plain("Total Players", grouped(players))]),
        Board::Month => (format!("{} {}", s(v, "monthName"), n(v, "year")), vec![plain("Total Players", grouped(players))]),
        Board::AllTime => ("All time".to_owned(), vec![plain("Total Players", grouped(players))]),
    };
    BoardPage { title, stats, rows }
}

pub fn parse_ranks(v: &Value) -> Ranks {
    let r = |k: &str| Some(n(v, k) as u32).filter(|&x| x > 0);
    Ranks { daily: r("dailyRank"), weekly: r("weeklyRank"), monthly: r("monthlyRank"), global: r("globalRank") }
}

/// What the clip's audio effect is called on screen ("" for none).
pub fn effect_label(effect: i32) -> &'static str {
    match effect {
        0 => "",
        1 => "Reversed",
        2 => "Pitch shifted",
        3 => "Speed changed",
        4 => "Muffled",
        5 => "Mixed",
        6 => "Gradual reveal",
        7 => "Vocals only",
        8 => "Distorted",
        9 => "Echo",
        10 => "Chorus",
        11 => "Flanger",
        12 => "Telephone",
        13 => "Slow motion",
        14 => "Stutter",
        15 => "The voices",
        16 => "Shuffled",
        17 => "Whisper",
        18 => "Bit-crushed",
        19 => "Band-pass",
        20 => "Cassette damage",
        21 => "Robot",
        22 => "Looped",
        _ => "Effect",
    }
}

// ---- calls --------------------------------------------------------------------------------------

pub fn has_played(c: &Client, who: &Who) -> Result<PlayStatus, NkError> {
    Ok(parse_play_status(&c.get_json_with(&has_played_url(), &who.headers())?))
}
pub fn user_data(c: &Client, who: &Who) -> Result<UserData, NkError> {
    Ok(parse_user_data(&c.get_json_with(&user_data_url(), &who.headers())?))
}
pub fn today(c: &Client, who: &Who) -> Result<Today, NkError> {
    parse_today(&c.get_json_with(&today_url(), &who.public_headers())?)
}
/// Starts today's game; a 409 (already finished today) stays `NkError::Http(409)`.
pub fn start(c: &Client, who: &Who) -> Result<(), NkError> {
    c.post_json_with(&start_url(), &who.headers(), &start_body()).map(drop)
}
pub fn clip(c: &Client, who: &Who, attempt: u8) -> Result<Clip, NkError> {
    parse_clip(&c.get_json_with(&clip_url(attempt), &who.headers())?)
}
pub fn songs(c: &Client, who: &Who) -> Result<Vec<AnswerSong>, NkError> {
    Ok(parse_songs(&c.get_json_with(&songs_url(), &who.public_headers())?))
}
pub fn attempt(c: &Client, who: &Who, number: u8, guess: Option<&str>) -> Result<Attempt, NkError> {
    parse_attempt(&c.post_json_with(&attempt_url(), &who.headers(), &attempt_body(number, guess))?)
}
pub fn complete(c: &Client, who: &Who, body: &CompleteBody) -> Result<Finished, NkError> {
    parse_finished(&c.post_json_with(&complete_url(), &who.headers(), &complete_body(body))?)
}
pub fn board(c: &Client, b: Board) -> Result<BoardPage, NkError> {
    Ok(parse_board(b, &c.get_json(&board_url(b))?))
}
pub fn ranks(c: &Client, user_id: &str) -> Result<Ranks, NkError> {
    Ok(parse_ranks(&c.get_json(&ranks_url(user_id))?))
}
pub fn global_today(c: &Client) -> Result<GlobalToday, NkError> {
    parse_global_today(&c.get_json(&global_today_url())?)
}
