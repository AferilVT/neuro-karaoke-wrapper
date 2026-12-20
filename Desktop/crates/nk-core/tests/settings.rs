use nk_core::settings::{load, save, Settings};
use nk_core::theme::ThemeMode;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nk-settings-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("settings.json")
}

#[test] fn missing_file_gives_defaults() {
    let s = load(&tmp("missing"));
    assert_eq!((s.theme, s.volume), (ThemeMode::Auto, 0.8)); }
#[test] fn corrupt_file_gives_defaults() {
    let p = tmp("corrupt"); std::fs::write(&p, "{nope").unwrap();
    assert_eq!(load(&p), Settings::default()); }
#[test] fn roundtrip() {
    let p = tmp("rt");
    let s = Settings { theme: ThemeMode::Evil, volume: 0.25, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s); }
#[test] fn unknown_theme_string_is_auto() {
    let p = tmp("unknown"); std::fs::write(&p, r#"{"theme":"rainbow","volume":0.5}"#).unwrap();
    assert_eq!(load(&p), Settings { theme: ThemeMode::Auto, volume: 0.5, ..Default::default() }); }
#[test] fn volume_is_clamped() {
    let p = tmp("clamp"); std::fs::write(&p, r#"{"volume": 7}"#).unwrap();
    assert_eq!(load(&p).volume, 1.0); }

#[test] fn sound_settings_roundtrip() {
    let p = tmp("sound");
    let mut gains = [0.0f32; 10];
    for (i, g) in gains.iter_mut().enumerate() { *g = i as f32 * 2.4 - 12.0; }
    let s = Settings { crossfade_secs: 5, eq_enabled: true, eq_gains: gains, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s); }
#[test] fn bad_sound_settings_fall_back() {
    let p = tmp("badsound");
    std::fs::write(&p, r#"{"crossfadeSecs":99,"eqGains":[1,2],"eqEnabled":"yes"}"#).unwrap();
    let s = load(&p);
    assert_eq!((s.crossfade_secs, s.eq_enabled, s.eq_gains), (12, false, [0.0; 10]));
    std::fs::write(&p, r#"{"eqGains":[50,-50,null,0,0,0,0,0,0,0],"crossfadeSecs":-3}"#).unwrap();
    let s = load(&p);
    assert_eq!(s.eq_gains, [12.0, -12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(s.crossfade_secs, 0);
    assert_eq!(Settings::default().crossfade_secs, 0);
    assert!(!Settings::default().eq_enabled); }
#[test] fn close_to_tray_defaults_on() {
    let p = tmp("tray");
    assert!(load(&p).close_to_tray);
    std::fs::write(&p, r#"{"closeToTray":false}"#).unwrap();
    assert!(!load(&p).close_to_tray);
    let s = Settings { close_to_tray: false, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s); }

#[test] fn install_prompt_dismissal_roundtrips() {
    let p = tmp("dismiss");
    assert!(!load(&p).install_dismissed);
    save(&p, &Settings { install_dismissed: true, ..Default::default() }).unwrap();
    assert!(load(&p).install_dismissed);
}

#[test] fn theme_modes_by_chip_index() {
    assert_eq!(ThemeMode::from_index(0), ThemeMode::Auto);
    assert_eq!(ThemeMode::from_index(3), ThemeMode::Twins);
    assert_eq!(ThemeMode::from_index(9), ThemeMode::Auto);
    assert_eq!(ThemeMode::Evil.index(), 2);
}

#[test] fn window_on_top_and_discord_presence_roundtrip() {
    let p = tmp("ontop");
    let d = load(&p);
    assert!(!d.always_on_top, "off until asked for");
    assert!(d.discord_presence, "on by default");
    save(&p, &Settings { always_on_top: true, discord_presence: false, ..Default::default() }).unwrap();
    let s = load(&p);
    assert!(s.always_on_top);
    assert!(!s.discord_presence);
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.contains("\"alwaysOnTop\":true") && text.contains("\"discordPresence\":false"), "{text}");
}
#[test] fn effects_roundtrip_and_clamp() {
    let p = tmp("fx");
    let s = Settings { fx_bass: 40.0, fx_speed: 1.25, fx_pitch: -3, fx_reverb: 70.0, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s);
    std::fs::write(&p, r#"{"fxBass":500,"fxSpeed":0.1,"fxPitch":40,"fxReverb":-1}"#).unwrap();
    let s = load(&p);
    assert_eq!((s.fx_bass, s.fx_speed, s.fx_pitch, s.fx_reverb), (100.0, 0.5, 12, 0.0));
    std::fs::write(&p, r#"{"fxSpeed":"fast","fxPitch":2.6}"#).unwrap();
    let s = load(&p);
    assert_eq!((s.fx_speed, s.fx_pitch), (1.0, 3));
    assert_eq!((Settings::default().fx_speed, Settings::default().fx_bass), (1.0, 0.0)); }

#[test] fn bandle_guest_id_round_trips() {
    let p = tmp("bandle_guest.json");
    let s = Settings { bandle_guest_id: "0f8c2d9a-1111-4222-8333-444455556666".into(), ..Settings::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p).bandle_guest_id, s.bandle_guest_id);
    assert_eq!(Settings::default().bandle_guest_id, "");
}

#[test] fn chat_lang_round_trips() {
    let p = tmp("chat_lang.json");
    let s = Settings { chat_lang: "ja".into(), ..Settings::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p).chat_lang, "ja");
    assert_eq!(Settings::default().chat_lang, "en");
}
#[test] fn automatic_update_checks_default_on_and_roundtrip() {
    let p = tmp("autoupdate");
    assert!(load(&p).auto_update_check);
    std::fs::write(&p, r#"{"autoUpdateCheck":false}"#).unwrap();
    assert!(!load(&p).auto_update_check);
    let s = Settings { auto_update_check: false, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s); }
#[test] fn animations_default_on_and_roundtrip() {
    let p = tmp("animations");
    assert!(load(&p).animations);
    let s = Settings { animations: false, ..Default::default() };
    save(&p, &s).unwrap();
    assert_eq!(load(&p), s); }
