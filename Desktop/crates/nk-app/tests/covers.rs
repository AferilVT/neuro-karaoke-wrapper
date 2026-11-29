use nk_app::covers::CoverSlots;

const MB: usize = 1024 * 1024;

#[test]
fn request_only_once() {
    let mut c = CoverSlots::new(3, 10 * MB, 1);
    assert!(c.should_request(0, 0));
    assert!(!c.should_request(0, 0));
    assert!(c.should_request(1, 0));
    assert!(!c.should_request(9, 0)); // out of range
}

#[test]
fn evicts_least_recently_displayed() {
    let mut c = CoverSlots::new(4, 3 * MB, 1);
    for i in 0..3 {
        c.should_request(i, 0);
        assert!(c.on_loaded(i, MB).is_empty());
    }
    c.should_request(3, 0);
    assert_eq!(c.on_loaded(3, MB), vec![0]);
    assert!(c.should_request(0, 0), "evicted covers are requestable again");
}

#[test]
fn never_below_min_held() {
    let mut c = CoverSlots::new(3, MB, 3);
    for i in 0..3 {
        c.should_request(i, 0);
        assert!(c.on_loaded(i, 5 * MB).is_empty());
    }
}

#[test]
fn touch_protects_visible() {
    let mut c = CoverSlots::new(4, 3 * MB, 1);
    for i in 0..3 {
        c.should_request(i, 0);
        c.on_loaded(i, MB);
    }
    c.touch(0..1);
    c.should_request(3, 0);
    assert_eq!(c.on_loaded(3, MB), vec![1]);
}

#[test]
fn clear_makes_all_requestable() {
    let mut c = CoverSlots::new(3, 10 * MB, 1);
    c.should_request(0, 0);
    c.on_loaded(0, MB);
    c.should_request(1, 0); // requested, still loading
    let mut held = c.clear();
    held.sort();
    assert_eq!(held, vec![0]);
    assert!(c.should_request(0, 0));
    assert!(c.should_request(1, 0));
}

#[test]
fn request_from_retired_generation_is_requestable_again() {
    // Review finding: a cover whose job was dropped by a view change stayed blank forever.
    let mut c = CoverSlots::new(3, 10 * MB, 1);
    assert!(c.should_request(0, 1));
    c.on_loaded(0, MB);
    assert!(c.should_request(1, 1)); // queued, then its job is retired by a view change
    assert!(!c.should_request(1, 1), "same generation: still in flight");
    assert!(c.should_request(1, 2), "older generation was retired: ask again");
    assert!(!c.should_request(0, 2), "a held cover is never re-requested");
}

#[test]
fn grow_adds_requestable_slots() {
    let mut c = CoverSlots::new(1, 10 * MB, 1);
    assert!(c.should_request(0, 0));
    assert!(!c.should_request(1, 0));
    c.grow(2);
    assert!(!c.should_request(0, 0), "existing state kept");
    assert!(c.should_request(1, 0));
    assert!(c.should_request(2, 0));
}
