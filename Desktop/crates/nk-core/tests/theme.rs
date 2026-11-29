use nk_core::models::Singer;
use nk_core::theme::{resolve, ThemeMode, EVIL, NEURO, TWINS};

#[test] fn explicit_modes_ignore_singer() {
    for s in [Singer::Neuro, Singer::Evil, Singer::Duet] {
        assert!(std::ptr::eq(resolve(ThemeMode::Neuro, s), &NEURO));
        assert!(std::ptr::eq(resolve(ThemeMode::Evil, s), &EVIL));
        assert!(std::ptr::eq(resolve(ThemeMode::Twins, s), &TWINS));
    } }
#[test] fn auto_follows_singer() {
    assert!(std::ptr::eq(resolve(ThemeMode::Auto, Singer::Neuro), &NEURO));
    assert!(std::ptr::eq(resolve(ThemeMode::Auto, Singer::Evil), &EVIL));
    assert!(std::ptr::eq(resolve(ThemeMode::Auto, Singer::Duet), &TWINS)); }
#[test] fn cycle_order() {
    assert_eq!(ThemeMode::Auto.next(), ThemeMode::Neuro);
    assert_eq!(ThemeMode::Neuro.next(), ThemeMode::Evil);
    assert_eq!(ThemeMode::Evil.next(), ThemeMode::Twins);
    assert_eq!(ThemeMode::Twins.next(), ThemeMode::Auto);
    assert_eq!(ThemeMode::Twins.label(), "Twins");
    assert_eq!(ThemeMode::parse(ThemeMode::Evil.as_str()), Some(ThemeMode::Evil)); }
#[test] fn palettes_match_spec() {
    let n = &NEURO;
    assert_eq!([n.primary, n.primary_light, n.primary_dark, n.accent, n.accent_light, n.bg_primary, n.bg_secondary, n.bg_elevated, n.bg_hover, n.text_primary, n.text_secondary, n.text_muted],
        [0x00D9FF, 0x5CE1FF, 0x00B8D4, 0xFF6B9D, 0xFFB3D1, 0x0A0E1A, 0x141B2D, 0x1E2A42, 0x2A3A58, 0xFFFFFF, 0xA8B9D9, 0x6B7A98]);
    let e = &EVIL;
    assert_eq!([e.primary, e.primary_light, e.primary_dark, e.accent, e.accent_light, e.bg_primary, e.bg_secondary, e.bg_elevated, e.bg_hover, e.text_primary, e.text_secondary, e.text_muted],
        [0xFF0066, 0xFF3385, 0xCC0052, 0x9D00FF, 0xB84DFF, 0x0D0208, 0x1A0B14, 0x2A1220, 0x3D1A2E, 0xFFFFFF, 0xE0A3C7, 0x8A5A73]);
    let t = &TWINS;
    assert_eq!([t.primary, t.primary_light, t.primary_dark, t.accent, t.accent_light, t.bg_primary, t.bg_secondary, t.bg_elevated, t.bg_hover, t.text_primary, t.text_secondary, t.text_muted],
        [0x9D5CFF, 0xB98AFF, 0x7A3FD9, 0xFF6B9D, 0x5CE1FF, 0x0A0814, 0x150F23, 0x221A35, 0x2F2345, 0xFFFFFF, 0xC5B3E0, 0x7A6B98]); }
