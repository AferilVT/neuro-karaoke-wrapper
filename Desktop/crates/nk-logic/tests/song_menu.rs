use nk_logic::song_menu::{move_item, playlist_name, MenuContext, MenuItems};

fn ctx() -> MenuContext {
    MenuContext { has_server_id: true, signed_in: true, own_playlist_row: None }
}

#[test]
fn a_catalog_song_gets_every_general_item_when_signed_in() {
    let m = MenuItems::for_context(&ctx());
    assert!(m.queue && m.favourite && m.add_to_playlist && m.info && m.link);
    assert!(!m.move_up && !m.move_down && !m.remove);
}

#[test]
fn signed_out_hides_favourite_and_playlists() {
    let m = MenuItems::for_context(&MenuContext { signed_in: false, ..ctx() });
    assert!(m.queue && m.info && m.link);
    assert!(!m.favourite && !m.add_to_playlist);
}

#[test]
fn a_song_without_a_server_id_can_only_be_queued() {
    let m = MenuItems::for_context(&MenuContext { has_server_id: false, ..ctx() });
    assert_eq!(m, MenuItems { queue: true, ..Default::default() });
}

#[test]
fn rows_of_your_own_playlist_can_move_and_be_removed() {
    let first = MenuItems::for_context(&MenuContext { own_playlist_row: Some((0, 3)), ..ctx() });
    assert!(!first.move_up && first.move_down && first.remove);
    let last = MenuItems::for_context(&MenuContext { own_playlist_row: Some((2, 3)), ..ctx() });
    assert!(last.move_up && !last.move_down);
    let only = MenuItems::for_context(&MenuContext { own_playlist_row: Some((0, 1)), ..ctx() });
    assert!(!only.move_up && !only.move_down && only.remove);
}

#[test]
fn moving_a_row_keeps_the_rest_in_order() {
    let l = ["a", "b", "c", "d"];
    assert_eq!(move_item(&l, 1, 0).unwrap(), ["b", "a", "c", "d"]);
    assert_eq!(move_item(&l, 1, 2).unwrap(), ["a", "c", "b", "d"]);
    assert_eq!(move_item(&l, 0, 3).unwrap(), ["b", "c", "d", "a"]);
    assert!(move_item(&l, 1, 1).is_none(), "no move");
    assert!(move_item(&l, 4, 0).is_none() && move_item(&l, 0, 4).is_none(), "out of range");
}

#[test]
fn playlist_names_are_trimmed_and_required() {
    assert_eq!(playlist_name("  Gym  ").unwrap(), "Gym");
    assert!(playlist_name("   ").is_err());
    assert_eq!(playlist_name(&"x".repeat(150)).unwrap().chars().count(), 100, "cut to 100");
}

use nk_logic::song_menu::{Serial, Ticket};

#[test]
fn playlist_edits_go_one_at_a_time_in_order() {
    let mut s = Serial::default();
    assert_eq!(s.submit("a"), Some("a"), "idle: runs now");
    assert_eq!(s.submit("b"), None, "waits for a");
    assert_eq!(s.submit("c"), None);
    assert_eq!(s.finish(true), Some("b"));
    assert_eq!(s.finish(true), Some("c"));
    assert_eq!(s.finish(true), None);
    assert_eq!(s.submit("d"), Some("d"), "idle again");
}

#[test]
fn a_failed_edit_drops_the_ones_queued_behind_it() {
    let mut s = Serial::default();
    s.submit(1);
    s.submit(2);
    s.submit(3);
    assert_eq!(s.finish(false), None);
    assert_eq!(s.submit(4), Some(4));
}

#[test]
fn a_reply_for_an_older_dialog_is_stale() {
    let mut t = Ticket::default();
    let first = t.next();
    assert!(t.is_current(first));
    let second = t.next();
    assert!(!t.is_current(first));
    assert!(t.is_current(second));
}

#[test]
fn menu_row_follows_its_song_after_the_list_changes() {
    use nk_logic::song_menu::current_row;
    let ids = [Some("a"), Some("b"), Some("c")];
    // Still where it was.
    assert_eq!(current_row(&ids, 1, "b"), Some(1));
    // The list re-rendered and "b" moved up a row.
    assert_eq!(current_row(&[Some("b"), Some("a"), Some("c")], 1, "b"), Some(0));
    // A duplicate keeps the copy the menu was opened on.
    assert_eq!(current_row(&[Some("b"), Some("a"), Some("b")], 2, "b"), Some(2));
    // Gone from the playlist: nothing to act on.
    assert_eq!(current_row(&[Some("a"), Some("c")], 1, "b"), None);
}
