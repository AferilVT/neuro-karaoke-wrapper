use nk_logic::image_queue::JobQueue;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn newest_first() {
    let q = JobQueue::new();
    q.push("a", 1);
    q.push("b", 1);
    q.push("c", 2);
    assert_eq!(q.pop_blocking(), "c");
    assert_eq!(q.pop_blocking(), "b");
    assert_eq!(q.pop_blocking(), "a");
}

#[test]
fn retired_jobs_never_pop() {
    let q = JobQueue::new();
    q.push("old", 1);
    q.push("older", 0);
    q.push("new", 2);
    q.retire_below(2);
    assert_eq!(q.pop_blocking(), "new");
    assert_eq!(q.len(), 0);
    q.push("late-stale", 1); // pushed after retire by a stale model
    q.push("fresh", 2);
    assert_eq!(q.pop_blocking(), "fresh");
    assert_eq!(q.len(), 0);
}

#[test]
fn pop_blocks_until_push() {
    let q = Arc::new(JobQueue::new());
    let (tx, rx) = std::sync::mpsc::channel();
    let q2 = q.clone();
    std::thread::spawn(move || tx.send(q2.pop_blocking()).unwrap());
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "pop must wait");
    q.push(7, 0);
    assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), 7);
}

// The chat's emote downloader stops like this: drop everything queued, then push a stop job.
#[test]
fn retiring_everything_then_pushing_a_stop_hands_out_only_the_stop() {
    let q: JobQueue<Option<u32>> = JobQueue::new();
    for i in 0..5 {
        q.push(Some(i), 0);
    }
    q.retire_below(u64::MAX);
    q.push(None, u64::MAX);
    q.push(Some(9), 0); // queued after teardown: dropped
    assert_eq!(q.pop_blocking(), None);
    assert!(q.is_empty());
}
