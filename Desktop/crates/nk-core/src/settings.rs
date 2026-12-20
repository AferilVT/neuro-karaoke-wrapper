//! User settings, persisted as a small JSON file. Missing or broken files fall back to defaults.
use crate::theme::ThemeMode;
use crate::{cache, NkError};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: ThemeMode,
    pub volume: f32,
    /// Crossfade between songs, 0 (off) to `MAX_CROSSFADE_SECS`.
    pub crossfade_secs: u8,
    pub eq_enabled: bool,
    /// Equalizer gain per band in dB, clamped to ±`MAX_EQ_DB`.
    pub eq_gains: [f32; 10],
    /// Closing the window keeps the app in the tray (as the Electron app does by default).
    pub close_to_tray: bool,
    /// "Not now" on the install offer (the app then only offers it in Settings).
    pub install_dismissed: bool,
    /// Window stays above other windows.
    pub always_on_top: bool,
    /// Show the current song in Discord (Rich Presence).
    pub discord_presence: bool,
    /// Audio effects (Sound panel): bass and reverb 0..100 %, speed 0.5..1.5 ×, pitch ±12 semitones.
    pub fx_bass: f32,
    pub fx_speed: f32,
    pub fx_pitch: i32,
    pub fx_reverb: f32,
    /// The Bandle daily challenge's guest id (a UUID made on first use; empty until then).
    pub bandle_guest_id: String,
    /// The radio chat room last opened: "en", "ja" or "zh".
    pub chat_lang: String,
    /// Look for a newer release shortly after start and once a day.
    pub auto_update_check: bool,
    /// Fades and slides when pages, menus and panels open.
    pub animations: bool,
}

pub const MAX_CROSSFADE_SECS: u8 = 12;
pub const MAX_EQ_DB: f32 = 12.0;

impl Default for Settings {
    fn default() -> Self {
        Self { theme: ThemeMode::Auto, volume: 0.8, crossfade_secs: 0, eq_enabled: false, eq_gains: [0.0; 10], close_to_tray: true, install_dismissed: false, always_on_top: false, discord_presence: true, fx_bass: 0.0, fx_speed: 1.0, fx_pitch: 0, fx_reverb: 0.0, bandle_guest_id: String::new(), chat_lang: "en".to_owned(), auto_update_check: true, animations: true }
    }
}

pub fn load(path: &Path) -> Settings {
    let defaults = Settings::default();
    let Some(v) = cache::read(path).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
        return defaults;
    };
    Settings {
        theme: v.get("theme").and_then(Value::as_str).and_then(ThemeMode::parse).unwrap_or(defaults.theme),
        volume: v.get("volume").and_then(Value::as_f64).map_or(defaults.volume, |x| (x as f32).clamp(0.0, 1.0)),
        crossfade_secs: v
            .get("crossfadeSecs")
            .and_then(Value::as_f64)
            .map_or(defaults.crossfade_secs, |x| x.round().clamp(0.0, MAX_CROSSFADE_SECS as f64) as u8),
        eq_enabled: v.get("eqEnabled").and_then(Value::as_bool).unwrap_or(defaults.eq_enabled),
        eq_gains: v.get("eqGains").and_then(gains).unwrap_or(defaults.eq_gains),
        close_to_tray: v.get("closeToTray").and_then(Value::as_bool).unwrap_or(defaults.close_to_tray),
        install_dismissed: v.get("installDismissed").and_then(Value::as_bool).unwrap_or(defaults.install_dismissed),
        always_on_top: v.get("alwaysOnTop").and_then(Value::as_bool).unwrap_or(defaults.always_on_top),
        discord_presence: v.get("discordPresence").and_then(Value::as_bool).unwrap_or(defaults.discord_presence),
        fx_bass: num(&v, "fxBass").map_or(defaults.fx_bass, |x| x.clamp(0.0, 100.0) as f32),
        fx_speed: num(&v, "fxSpeed").map_or(defaults.fx_speed, |x| x.clamp(0.5, 1.5) as f32),
        fx_pitch: num(&v, "fxPitch").map_or(defaults.fx_pitch, |x| x.round().clamp(-12.0, 12.0) as i32),
        fx_reverb: num(&v, "fxReverb").map_or(defaults.fx_reverb, |x| x.clamp(0.0, 100.0) as f32),
        bandle_guest_id: v.get("bandleGuestId").and_then(Value::as_str).unwrap_or_default().trim().to_owned(),
        chat_lang: v.get("chatLang").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty()).map_or(defaults.chat_lang, str::to_owned),
        auto_update_check: v.get("autoUpdateCheck").and_then(Value::as_bool).unwrap_or(defaults.auto_update_check),
        animations: v.get("animations").and_then(Value::as_bool).unwrap_or(defaults.animations),
    }
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// Exactly ten numbers (null counts as 0), each clamped; anything else is rejected.
fn gains(v: &Value) -> Option<[f32; 10]> {
    let a = v.as_array().filter(|a| a.len() == 10)?;
    let mut out = [0.0f32; 10];
    for (o, x) in out.iter_mut().zip(a) {
        *o = match x {
            Value::Null => 0.0,
            other => (other.as_f64()? as f32).clamp(-MAX_EQ_DB, MAX_EQ_DB),
        };
    }
    Some(out)
}

pub fn save(path: &Path, s: &Settings) -> Result<(), NkError> {
    let body = json!({
        "theme": s.theme.as_str(),
        "volume": s.volume,
        "crossfadeSecs": s.crossfade_secs,
        "eqEnabled": s.eq_enabled,
        "eqGains": s.eq_gains,
        "closeToTray": s.close_to_tray,
        "installDismissed": s.install_dismissed,
        "alwaysOnTop": s.always_on_top,
        "discordPresence": s.discord_presence,
        "fxBass": s.fx_bass,
        "fxSpeed": s.fx_speed,
        "fxPitch": s.fx_pitch,
        "fxReverb": s.fx_reverb,
        "bandleGuestId": s.bandle_guest_id,
        "chatLang": s.chat_lang,
        "autoUpdateCheck": s.auto_update_check,
        "animations": s.animations,
    });
    cache::write_atomic(path, body.to_string().as_bytes())
}
