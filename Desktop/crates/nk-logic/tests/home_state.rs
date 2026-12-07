use nk_logic::state::{latest_setlist, plays_label};
use nk_core::models::Playlist;

fn p(date: Option<&str>) -> Playlist {
    Playlist { set_list_date: date.map(str::to_owned), ..Default::default() }
}

#[test]
fn latest_setlist_is_the_newest_date() {
    let l = vec![p(Some("2026-10-29T00:00:00")), p(Some("2026-11-14T00:00:00")), p(Some("2026-11-01T00:00:00"))];
    assert_eq!(latest_setlist(&l), Some(1));
}

#[test]
fn latest_setlist_ignores_undated_and_falls_back_to_first() {
    assert_eq!(latest_setlist(&[p(None), p(Some("2026-01-01"))]), Some(1));
    assert_eq!(latest_setlist(&[p(None), p(None)]), Some(0));
    assert_eq!(latest_setlist(&[]), None);
}

#[test]
fn plays_label_groups_thousands() {
    assert_eq!(plays_label(1), "1 play");
    assert_eq!(plays_label(0), "0 plays");
    assert_eq!(plays_label(7491), "7,491 plays");
    assert_eq!(plays_label(1234567), "1,234,567 plays");
}

#[test]
fn thousands_groups_digits() {
    assert_eq!(nk_logic::state::thousands(23754), "23,754");
    assert_eq!(nk_logic::state::thousands(999), "999");
    assert_eq!(nk_logic::state::thousands(1_000_000), "1,000,000");
}
