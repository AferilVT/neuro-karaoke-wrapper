//! The sleep timer (tray menu and Settings): pauses playback after a chosen time.
use std::time::{Duration, Instant};

/// Minutes offered on the player bar, in the tray menu and in Settings.
pub const CHOICES: [u32; 7] = [5, 10, 15, 30, 45, 60, 120];
/// Longest custom length (10 hours).
pub const MAX_CUSTOM: u32 = 600;

/// "5 min", "1 h", "1 h 30 min".
pub fn choice_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Whole minutes typed for "Custom…", 1 to `MAX_CUSTOM`.
pub fn parse_custom(text: &str) -> Result<u32, &'static str> {
    let t = text.trim();
    if t.is_empty() {
        return Err("Type how many minutes.");
    }
    match t.parse::<u32>() {
        Ok(m) if (1..=MAX_CUSTOM).contains(&m) => Ok(m),
        Ok(_) => Err("Between 1 and 600 minutes."),
        Err(_) if t.parse::<u64>().is_ok() => Err("Between 1 and 600 minutes."),
        Err(_) => Err("Whole minutes only, like 25."),
    }
}

#[derive(Debug, Default, Clone)]
pub struct SleepTimer {
    ends: Option<Instant>,
}

impl SleepTimer {
    pub fn start(&mut self, minutes: u32, now: Instant) {
        self.ends = Some(now + Duration::from_secs(u64::from(minutes) * 60));
    }

    pub fn cancel(&mut self) {
        self.ends = None;
    }

    pub fn active(&self) -> bool {
        self.ends.is_some()
    }

    /// True once, when the time is up (the timer is then off).
    pub fn take_expired(&mut self, now: Instant) -> bool {
        if self.ends.is_some_and(|e| now >= e) {
            self.ends = None;
            return true;
        }
        false
    }

    /// "25 min", "1 h 5 min", "2 h" (minutes rounded up); None when off.
    pub fn remaining_label(&self, now: Instant) -> Option<String> {
        let left = self.ends?.saturating_duration_since(now);
        let mins = left.as_secs().div_ceil(60);
        Some(match (mins / 60, mins % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        })
    }
}
