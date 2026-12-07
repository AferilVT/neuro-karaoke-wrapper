use nk_logic::profile_state::{
    badge_requirement_text, filter_badges, format_mb, format_number, rarity_label, rarity_stars, ratio, xp_label,
};
use nk_core::api::profile::Badge;

#[test]
fn formats_numbers_storage_and_xp() {
    assert_eq!(format_number(0), "0");
    assert_eq!(format_number(15), "15");
    assert_eq!(format_number(15756), "15,756");
    assert_eq!(format_number(1_234_567), "1,234,567");

    assert_eq!(format_mb(1_000_000_000), "953.7 MB");
    assert_eq!(format_mb(24_641_536), "23.5 MB");
    assert_eq!(format_mb(0), "0.0 MB");

    assert_eq!(xp_label(27003, 228), "27003 / 27231 XP");
    assert_eq!(xp_label(500, 0), "500 XP");

    assert_eq!(ratio(0, 0), 0.0);
    assert!((ratio(25, 100) - 0.25).abs() < 0.001);
    assert_eq!(ratio(200, 100), 1.0);
}

#[test]
fn filters_badges_by_rarity_and_formats_labels() {
    let badges = vec![
        Badge { id: "1".into(), name: "A".into(), rarity: 0, requirement: "Reach Level 5".into(), ..Default::default() },
        Badge { id: "2".into(), name: "B".into(), rarity: 1, description: "Desc B".into(), ..Default::default() },
        Badge { id: "3".into(), name: "C".into(), rarity: 3, ..Default::default() },
    ];
    assert_eq!(filter_badges(&badges, 0), vec![0, 1, 2]);
    assert_eq!(filter_badges(&badges, 1), vec![0]);
    assert_eq!(filter_badges(&badges, 2), vec![1]);
    assert_eq!(filter_badges(&badges, 3), Vec::<usize>::new());
    assert_eq!(filter_badges(&badges, 4), vec![2]);

    assert_eq!(rarity_label(0), "Common");
    assert_eq!(rarity_label(3), "Legendary");
    assert_eq!(rarity_stars(0), "★");
    assert_eq!(rarity_stars(3), "★★★★");
    assert_eq!(badge_requirement_text(&badges[0]), "Reach Level 5");
    assert_eq!(badge_requirement_text(&badges[1]), "Desc B");
}
