use nk_audio::queue::{Queue, RepeatMode};

fn q(n: u32, start: usize) -> Queue<u32> { let mut q = Queue::new(1234); q.set_items((0..n).collect(), start); q }

// Ported from DesktopNative PlaybackQueueTests.cs
#[test] fn empty_queue_has_no_current() { let mut q: Queue<u32> = Queue::new(1); assert_eq!(q.current(), None); assert_eq!(q.next(), None); }
#[test] fn set_items_selects_start_index() { assert_eq!(q(5, 2).current(), Some(&2)); }
#[test] fn next_advances_in_order() { let mut q = q(3, 0); assert_eq!(q.next(), Some(&1)); assert_eq!(q.next(), Some(&2)); }
#[test] fn next_at_end_with_repeat_off_is_none() { assert_eq!(q(2, 1).next(), None); }
#[test] fn next_wraps_when_repeat_all() { let mut q = q(2, 1); q.set_repeat(RepeatMode::All); assert_eq!(q.next(), Some(&0)); }
#[test] fn repeat_one_stays() { let mut q = q(3, 1); q.set_repeat(RepeatMode::One); assert_eq!(q.next(), Some(&1)); assert_eq!(q.current_index(), Some(1)); }
#[test] fn previous_steps_back_and_stops_at_start() { let mut q = q(3, 1); assert_eq!(q.previous(), Some(&0)); assert_eq!(q.previous(), None); }
#[test] fn previous_wraps_when_repeat_all() { let mut q = q(3, 0); q.set_repeat(RepeatMode::All); assert_eq!(q.previous(), Some(&2)); }
#[test] fn jump_to_moves() { let mut q = q(5, 0); assert_eq!(q.jump_to(3), Some(&3)); assert_eq!(q.current_index(), Some(3)); }
#[test] fn jump_to_out_of_range_does_not_move() { let mut q = q(3, 1); assert_eq!(q.jump_to(99), None); assert_eq!(q.current_index(), Some(1)); }
#[test] fn shuffle_keeps_current_song() { let mut q = q(10, 4); q.set_shuffle(true); assert_eq!(q.current(), Some(&4)); }
#[test] fn shuffle_before_set_items_visits_all_once() {
    let mut q = Queue::new(1234); q.set_shuffle(true); q.set_items((0..10u32).collect(), 0);
    let mut seen = vec![*q.current().unwrap()]; while let Some(&x) = q.next() { seen.push(x); }
    assert_eq!(seen.len(), 10); seen.sort(); seen.dedup(); assert_eq!(seen.len(), 10); }
#[test] fn shuffle_off_restores_original_order() { let mut q = q(5, 2); q.set_shuffle(true); q.set_shuffle(false);
    assert_eq!(q.current(), Some(&2)); assert_eq!(q.next(), Some(&3)); }

// Plan additions
#[test] fn shuffle_keeps_current_first_and_visits_all() { let mut q = Queue::new(7); q.set_items((0..20).collect(), 5);
    q.set_shuffle(true); assert_eq!(q.current(), Some(&5));
    let mut seen = vec![5]; while let Some(&x) = q.next() { seen.push(x); }
    seen.sort(); assert_eq!(seen, (0..20).collect::<Vec<_>>()); }
#[test] fn shuffle_actually_reorders() { let mut q = Queue::new(7); q.set_items((0..20u32).collect(), 0); q.set_shuffle(true);
    let mut order = vec![0]; while let Some(&x) = q.next() { order.push(x); }
    assert_ne!(order, (0..20).collect::<Vec<_>>()); }
#[test] fn start_index_is_clamped() { let mut q = Queue::new(1); q.set_items(vec![1,2], 99); assert_eq!(q.current(), Some(&2)); }
#[test] fn empty_queue_is_inert() { let mut q: Queue<u8> = Queue::new(1); q.set_items(vec![], 0);
    assert_eq!(q.next(), None); assert_eq!(q.current(), None); assert_eq!(q.previous(), None); }
#[test] fn items_and_flags_are_readable() { let mut q = q(3, 0); q.set_shuffle(true); assert!(q.shuffle()); assert_eq!(q.items().len(), 3); }
#[test] fn items_mut_edits_in_place_keeping_position() { let mut q = q(3, 1); q.items_mut()[1] = 9; assert_eq!(q.current(), Some(&9)); assert_eq!(q.current_index(), Some(1)); }

// Queue editing (Queue view)
fn order_of(q: &mut Queue<u32>) -> Vec<u32> { let mut v = vec![*q.current().unwrap()]; while let Some(&x) = q.next() { v.push(x); } v }
#[test] fn upcoming_lists_items_after_current() { let q = q(5, 2); assert_eq!(q.upcoming(), vec![3, 4]); }
#[test] fn upcoming_follows_shuffle_order() { let mut q = q(8, 3); q.set_shuffle(true);
    let up: Vec<u32> = q.upcoming().iter().map(|&i| q.items()[i]).collect();
    let mut rest = order_of(&mut q); rest.remove(0); assert_eq!(up, rest); }
#[test] fn upcoming_of_empty_queue_is_empty() { let q: Queue<u32> = Queue::new(1); assert!(q.upcoming().is_empty()); }
#[test] fn insert_next_plays_after_current() { let mut q = q(3, 0); q.insert_next(9); assert_eq!(order_of(&mut q), vec![0, 9, 1, 2]); }
#[test] fn insert_next_keeps_current() { let mut q = q(3, 1); q.insert_next(9); assert_eq!(q.current(), Some(&1)); }
#[test] fn insert_next_survives_shuffle_off() { let mut q = q(3, 0); q.insert_next(9); q.set_shuffle(true); q.set_shuffle(false);
    q.jump_to(0); assert_eq!(order_of(&mut q), vec![0, 9, 1, 2]); }
#[test] fn insert_next_while_shuffled_is_next() { let mut q = q(10, 4); q.set_shuffle(true); q.insert_next(99); assert_eq!(q.next(), Some(&99)); }
#[test] fn insert_next_into_empty_queue_becomes_current() { let mut q: Queue<u32> = Queue::new(1); assert_eq!(q.insert_next(7), 0); assert_eq!(q.current(), Some(&7)); }
#[test] fn insert_next_returns_item_index() { let mut q = q(3, 0); let i = q.insert_next(9); assert_eq!(q.items()[i], 9); }
#[test] fn push_adds_to_the_end() { let mut q = q(3, 0); q.push(9); assert_eq!(order_of(&mut q), vec![0, 1, 2, 9]); }
#[test] fn push_while_shuffled_is_last() { let mut q = q(6, 2); q.set_shuffle(true); q.push(99); assert_eq!(*order_of(&mut q).last().unwrap(), 99); }
#[test] fn push_into_empty_queue_becomes_current() { let mut q: Queue<u32> = Queue::new(1); assert_eq!(q.push(7), 0); assert_eq!(q.current(), Some(&7)); }
#[test] fn remove_drops_an_upcoming_item() { let mut q = q(4, 1); assert!(q.remove(2)); assert_eq!(order_of(&mut q), vec![1, 3]); }
#[test] fn remove_before_current_keeps_current() { let mut q = q(4, 2); assert!(q.remove(0)); assert_eq!(q.current(), Some(&2)); assert_eq!(q.previous(), Some(&1)); }
#[test] fn remove_refuses_current_and_out_of_range() { let mut q = q(3, 1); assert!(!q.remove(1)); assert!(!q.remove(9)); assert_eq!(q.items().len(), 3); }
#[test] fn remove_while_shuffled_keeps_the_rest() { let mut q = q(8, 0); q.set_shuffle(true);
    let gone = q.upcoming()[2]; let gone_val = q.items()[gone]; assert!(q.remove(gone));
    let mut seen = order_of(&mut q); assert!(!seen.contains(&gone_val)); seen.sort(); assert_eq!(seen.len(), 7); }
#[test] fn move_upcoming_reorders() { let mut q = q(5, 0); assert!(q.move_upcoming(3, 0)); assert_eq!(order_of(&mut q), vec![0, 4, 1, 2, 3]); }
#[test] fn move_upcoming_down() { let mut q = q(5, 0); assert!(q.move_upcoming(0, 1)); assert_eq!(order_of(&mut q), vec![0, 2, 1, 3, 4]); }
#[test] fn move_upcoming_out_of_range_is_refused() { let mut q = q(3, 0); assert!(!q.move_upcoming(0, 5)); assert!(!q.move_upcoming(7, 0)); assert_eq!(order_of(&mut q), vec![0, 1, 2]); }
#[test] fn clear_upcoming_keeps_current_and_history() { let mut q = q(5, 2); q.clear_upcoming(); assert!(q.upcoming().is_empty());
    assert_eq!(q.current(), Some(&2)); assert_eq!(q.previous(), Some(&1)); }
#[test] fn clear_upcoming_while_shuffled() { let mut q = q(6, 3); q.set_shuffle(true); q.clear_upcoming(); assert_eq!(q.items(), &[3]); assert_eq!(q.current(), Some(&3)); }
