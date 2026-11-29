use nk_app::sleep_timer::{choice_label, parse_custom, SleepTimer, CHOICES, MAX_CUSTOM};
use std::time::{Duration, Instant};

const MIN: Duration = Duration::from_secs(60);

#[test]
fn the_choices() {
    assert_eq!(CHOICES, [5, 10, 15, 30, 45, 60, 120]);
    let labels: Vec<String> = CHOICES.iter().map(|&m| choice_label(m)).collect();
    assert_eq!(labels, ["5 min", "10 min", "15 min", "30 min", "45 min", "1 h", "2 h"]);
    assert_eq!(choice_label(90), "1 h 30 min");
}

#[test]
fn custom_minutes() {
    assert_eq!(parse_custom(" 25 "), Ok(25));
    assert_eq!(parse_custom("1"), Ok(1));
    assert_eq!(parse_custom("600"), Ok(600));
    assert_eq!(MAX_CUSTOM, 600);
    for bad in ["", "  ", "0", "-5", "601", "abc", "2.5", "99999999999999999999"] {
        assert!(parse_custom(bad).is_err(), "{bad:?} accepted");
    }
}

#[test]
fn counts_down_and_fires_once() {
    let t0 = Instant::now();
    let mut t = SleepTimer::default();
    assert!(!t.active());
    assert_eq!(t.remaining_label(t0), None);
    t.start(30, t0);
    assert!(t.active());
    assert_eq!(t.remaining_label(t0), Some("30 min".into()));
    assert_eq!(t.remaining_label(t0 + MIN * 5 + Duration::from_secs(1)), Some("25 min".into()), "rounds up");
    assert!(!t.take_expired(t0 + MIN * 29));
    assert!(t.take_expired(t0 + MIN * 30));
    assert!(!t.active(), "fires once");
    assert!(!t.take_expired(t0 + MIN * 31));
}

#[test]
fn hours_read_as_hours() {
    let t0 = Instant::now();
    let mut t = SleepTimer::default();
    t.start(120, t0);
    assert_eq!(t.remaining_label(t0), Some("2 h".into()));
    assert_eq!(t.remaining_label(t0 + MIN * 55), Some("1 h 5 min".into()));
    assert_eq!(t.remaining_label(t0 + MIN * 60), Some("1 h".into()));
}

#[test]
fn cancel_and_restart() {
    let t0 = Instant::now();
    let mut t = SleepTimer::default();
    t.start(15, t0);
    t.cancel();
    assert!(!t.active());
    assert!(!t.take_expired(t0 + MIN * 20));
    t.start(45, t0);
    t.start(15, t0);
    assert_eq!(t.remaining_label(t0), Some("15 min".into()), "a new choice replaces the old one");
}
