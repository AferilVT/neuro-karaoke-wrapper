use nk_logic::state::{bar_rows, thin_labels, RangeCache};
use nk_core::api::media::Range;
use std::time::{Duration, Instant};

#[test]
fn cache_serves_a_range_for_ten_minutes() {
    let t0 = Instant::now();
    let mut c: RangeCache<u32> = RangeCache::default();
    assert_eq!(c.get(Range::Week, t0), None);
    c.put(Range::Week, t0, 7);
    assert_eq!(c.get(Range::Week, t0 + Duration::from_secs(599)), Some(&7));
    assert_eq!(c.get(Range::Today, t0), None, "ranges are separate");
    assert_eq!(c.get(Range::Week, t0 + Duration::from_secs(601)), None, "stale after 10 minutes");
}

#[test]
fn bars_are_relative_to_the_biggest() {
    let items = vec![("Mili".to_owned(), 300), ("TAK".to_owned(), 150), ("x".to_owned(), 0), ("y".to_owned(), 1)];
    let b = bar_rows(&items, 3);
    assert_eq!(b.len(), 3);
    assert_eq!(b[0].label, "Mili");
    assert_eq!(b[0].fraction, 1.0);
    assert_eq!(b[1].fraction, 0.5);
    assert_eq!(b[1].value, 150);
    assert!(bar_rows(&[("z".to_owned(), 0)], 5)[0].fraction == 0.0, "all zero stays zero, no NaN");
}

#[test]
fn chart_labels_thin_out_to_fit() {
    let labels: Vec<String> = (0..24).map(|h| format!("{h:02}:00")).collect();
    let shown = thin_labels(&labels, 8);
    assert_eq!(shown.len(), 24);
    assert_eq!(shown.iter().filter(|l| !l.is_empty()).count(), 8);
    assert_eq!(shown[0], "00:00");
    assert_eq!(shown[3], "03:00");
    assert_eq!(thin_labels(&labels[..5], 8), labels[..5].to_vec(), "few labels all show");
}
