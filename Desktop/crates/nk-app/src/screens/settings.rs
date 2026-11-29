//! Settings: theme, the Sound panel, close to tray, the saved song lists, install status and
//! the version. Everything here is also stored in `Settings` (settings.json).
use crate::app::App;
use nk_core::{cache, paths};
use std::path::PathBuf;

/// Files Clear removes: only the downloaded lists (the folder may also hold settings).
fn cache_files() -> Vec<PathBuf> {
    [paths::catalog_cache_file(), paths::credits_cache_file()].into_iter().flatten().collect()
}

impl App {
    pub(crate) fn settings_enter(&mut self) {
        self.settings_render();
    }

    pub(crate) fn settings_leave(&mut self) {}

    /// Pushes every value the screen shows (also after the tray or Sound panel changed one).
    pub(crate) fn settings_render(&self) {
        let Some(w) = self.ui() else { return };
        let s = &self.settings;
        w.set_set_theme_index(s.theme.index());
        w.set_set_close_to_tray(s.close_to_tray);
        w.set_set_discord(s.discord_presence);
        w.set_set_tray_available(self.tray.is_some());
        let fade = match s.crossfade_secs {
            0 => "Crossfade off".to_owned(),
            n => format!("Crossfade {n} s"),
        };
        let eq = if s.eq_enabled { "equalizer on" } else { "equalizer off" };
        w.set_set_sound_summary(format!("{fade} · {eq}").into());
        w.set_set_cache_label(cache::size_label(cache::total_size(&cache_files())).into());
        w.set_set_version(env!("CARGO_PKG_VERSION").into());
        self.install_render();
        self.update_render();
    }

    pub fn settings_set_theme(&mut self, index: i32) {
        self.settings.theme = nk_core::theme::ThemeMode::from_index(index);
        self.apply_theme();
        self.save_settings();
        self.settings_render();
    }

    pub fn settings_clear_cache(&mut self) {
        match cache::remove_all(&cache_files()) {
            Ok(()) => self.show_notice("Saved song lists cleared"),
            Err(e) => self.show_notice(&format!("Couldn't clear: {e}")),
        }
        self.settings_render();
    }

    pub fn settings_open_site(&mut self) {
        let _ = nk_app::platform::open_url("https://neurokaraoke.com");
    }
}
