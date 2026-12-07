//! The Daily Bandle Challenge as a plain model: attempts so far, what comes next, whether the game
//! is over; the guess box's suggestions; the countdown to the next challenge (00:00 UTC).
use nk_core::api::bandle::{AnswerSong, Attempt, Status, Who};

pub const MAX_ATTEMPTS: u8 = 6;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Game {
    attempts: Vec<Attempt>,
}

impl Game {
    pub fn new() -> Self {
        Self::default()
    }

    /// Picks up a game from the server's progress (any order, duplicates dropped).
    pub fn resume(mut attempts: Vec<Attempt>) -> Self {
        attempts.sort_by_key(|a| a.number);
        attempts.dedup_by_key(|a| a.number);
        let mut g = Self::new();
        for a in attempts {
            if !g.record(a) {
                break;
            }
        }
        g
    }

    pub fn attempts(&self) -> &[Attempt] {
        &self.attempts
    }

    /// The attempt to play next; None once the game is over.
    pub fn next_attempt(&self) -> Option<u8> {
        (!self.finished()).then(|| self.attempts.len() as u8 + 1)
    }

    /// Adds the server's reply for the expected attempt; false (and ignored) otherwise.
    pub fn record(&mut self, a: Attempt) -> bool {
        if self.next_attempt() != Some(a.number) {
            return false;
        }
        self.attempts.push(a);
        true
    }

    pub fn won(&self) -> bool {
        self.attempts.iter().any(|a| a.status == Status::Correct)
    }

    pub fn finished(&self) -> bool {
        self.won() || self.attempts.len() >= MAX_ATTEMPTS as usize
    }

    /// Today's answer (id, title), known only from a correct guess.
    pub fn answer_from_win(&self) -> Option<(String, String)> {
        let a = self.attempts.iter().find(|a| a.status == Status::Correct)?;
        Some((a.guessed_id.clone()?, a.guessed_title.clone().unwrap_or_default()))
    }
}

/// Rows of `songs` whose label contains `query` (case-insensitive, trimmed), labels starting with
/// it first; at most `max`. A blank query suggests nothing.
pub fn suggestions(songs: &[AnswerSong], query: &str, max: usize) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(bool, usize)> = songs
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let label = s.label.to_lowercase();
            label.contains(&q).then(|| (!label.starts_with(&q), i))
        })
        .collect();
    hits.sort();
    hits.into_iter().take(max).map(|(_, i)| i).collect()
}

const DAY: u64 = 86_400;

/// Seconds until the next 00:00 UTC (a full day exactly at midnight).
pub fn secs_to_next_utc_day(now_unix: u64) -> u64 {
    DAY - now_unix % DAY
}

/// "hh:mm:ss".
pub fn countdown(secs: u64) -> String {
    format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// "YYYY-MM-DD" of a Unix time, UTC.
fn utc_date(unix: u64) -> String {
    // Howard Hinnant's days-to-civil.
    let z = (unix / DAY) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Whether an API date ("2026-11-25T00:00:00Z" or without the Z) is today, UTC.
pub fn is_today(date: &str, now_unix: u64) -> bool {
    date.len() >= 10 && date[..10] == utc_date(now_unix)
}

/// How long to wait before asking again when the server is still on yesterday's challenge.
pub const RECHECK_SECS: u64 = 30;

/// When a load of today's state started, and for whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadMark {
    pub started_at: u64,
    pub who: Who,
}

/// Whether the Quiz page should load today's state again: never loaded, a different player
/// (signed in or out), a new UTC day since the last load started, or a server that still
/// answered with yesterday's challenge a little while ago. Marking the start (not the answer)
/// keeps a slow or failed load from being restarted every second.
pub fn needs_reload(mark: Option<&LoadMark>, who: &Who, server_date: Option<&str>, now: u64) -> bool {
    let Some(mark) = mark else { return true };
    if mark.who != *who || mark.started_at / 86_400 != now / 86_400 {
        return true;
    }
    server_date.is_some_and(|d| !is_today(d, now)) && now.saturating_sub(mark.started_at) >= RECHECK_SECS
}

/// The website's clip lengths in seconds, attempt 1..=6.
pub const CLIP_SCHEDULE: [u32; 6] = [3, 6, 9, 15, 30, 60];

/// Each attempt's clip length: the server's figure where an attempt or the current clip
/// (attempt, seconds) carries one, else the website's schedule.
pub fn clip_lengths(attempts: &[Attempt], current: Option<(u8, u32)>) -> [u32; 6] {
    let mut lens = CLIP_SCHEDULE;
    let known = attempts.iter().map(|a| (a.number, a.clip_secs)).chain(current);
    for (n, secs) in known {
        if let Some(slot) = (n as usize).checked_sub(1).and_then(|i| lens.get_mut(i)) {
            if secs > 0 {
                *slot = secs;
            }
        }
    }
    lens
}

/// "Skip (+Ns)": how much longer the next clip is. Plain "Skip" on the last try, once the game
/// is over, or when the next clip isn't longer.
pub fn skip_label(lens: &[u32; 6], next_attempt: Option<u8>) -> String {
    let i = next_attempt.map_or(usize::MAX, |n| n as usize);
    match (i.checked_sub(1).and_then(|c| lens.get(c)), lens.get(i)) {
        (Some(&now), Some(&next)) if next > now => format!("Skip (+{}s)", next - now),
        _ => "Skip".to_owned(),
    }
}

fn m_ss(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

/// "0:12 / 0:30" for a clip `ms` into `total_ms`.
pub fn clip_time(ms: u64, total_ms: u64) -> String {
    format!("{} / {}", m_ss(ms.min(total_ms)), m_ss(total_ms))
}

/// Games won as a whole percentage (0 with no games).
pub fn win_percent(played: u32, won: u32) -> u32 {
    if played == 0 {
        0
    } else {
        (won as f32 * 100.0 / played as f32).round() as u32
    }
}
