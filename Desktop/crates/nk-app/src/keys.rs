//! Keyboard shortcuts: the window-wide FocusScope hands over keys nothing focused took, and
//! `nk_app::shortcuts` says what they mean.
use crate::app::App;
use crate::screens::Screen;
use nk_app::shortcuts::{shortcut, Mods, Shortcut};

/// Volume restored by unmuting when the muted-from level is unknown.
const UNMUTE_DEFAULT: f32 = 0.5;

impl App {
    /// True when the key was a shortcut.
    pub fn on_key(&mut self, text: &str, mods: Mods) -> bool {
        let Some(s) = shortcut(text, mods) else { return false };
        // A menu or dialog is up: only Esc (close it) does anything.
        if self.menu.is_some() || self.pl_dialog.is_some() || self.confirm.is_some() || self.sleep_menu {
            if s == Shortcut::Escape {
                self.escape();
            }
            return s == Shortcut::Escape;
        }
        match s {
            Shortcut::PlayPause => self.play_pause(),
            Shortcut::Seek(secs) => {
                let dur = self.ui().map_or(0, |w| w.get_duration_ms());
                let to = (self.position_ms + secs * 1000).max(0);
                self.seek(if dur > 0 { to.min(dur) } else { to });
            }
            Shortcut::Previous => self.previous(),
            Shortcut::Next => self.next(),
            Shortcut::Volume(pct) => {
                let v = self.settings.volume;
                self.set_volume((v + pct as f32 / 100.0).clamp(0.0, 1.0));
            }
            Shortcut::Mute => self.toggle_mute(),
            Shortcut::Shuffle => self.toggle_shuffle(),
            Shortcut::Repeat => self.cycle_repeat(),
            Shortcut::Queue => self.queue_toggle(),
            Shortcut::Search => {
                if self.screen == Screen::Search {
                    if let Some(w) = self.ui() {
                        w.set_search_focus_tick(w.get_search_focus_tick().wrapping_add(1));
                    }
                } else {
                    self.navigate(Screen::Search);
                }
            }
            Shortcut::Settings => self.navigate(Screen::Settings),
            Shortcut::Fullscreen => {
                self.navigate(Screen::NowPlaying);
                self.now_playing_toggle_fullscreen();
            }
            Shortcut::Escape => self.escape(),
        }
        true
    }

    /// Mute keeps the saved volume, so a restart isn't silent.
    fn toggle_mute(&mut self) {
        let level = match self.muted_volume.take() {
            Some(v) => v,
            None if self.settings.volume > 0.0 => {
                self.muted_volume = Some(self.settings.volume);
                0.0
            }
            None => UNMUTE_DEFAULT,
        };
        self.engine.set_volume_nonlinear(level);
        self.viz.tap.set_volume(level);
        self.quiz_set_volume(level);
        if let Some(w) = self.ui() {
            w.set_volume(level);
        }
        if self.muted_volume.is_none() {
            self.settings.volume = level;
            self.save_settings();
        }
    }

    /// Closes the topmost thing (sound panel, queue, fullscreen) and gives the window the keys
    /// back, so Space works again after typing in a text box.
    fn escape(&mut self) {
        if self.song_menu_close() || self.sleep_menu_close() || self.confirm_close() || self.playlist_dialog_close() || self.listen_create_close() || self.listen_add_close() || self.listen_settings_close() {
            if let Some(w) = self.ui() {
                w.invoke_focus_keys();
            }
            return;
        }
        let Some(w) = self.ui() else { return };
        if w.get_user_menu_open() {
            w.set_user_menu_open(false);
        } else if w.get_sound_open() {
            w.set_sound_open(false);
        } else if w.get_queue_open() {
            self.queue_toggle();
        } else if w.get_chat_open() {
            self.chat_close();
        } else if w.get_np_fullscreen() {
            self.now_playing_toggle_fullscreen();
        } else if self.screen == Screen::Listen && self.listen.viewing_room {
            self.listen_back_to_list();
        }
        w.invoke_focus_keys();
    }

    /// After a screen change the window takes the keys again (Search puts them in its box).
    pub(crate) fn focus_keys(&self) {
        if self.screen != Screen::Search {
            if let Some(w) = self.ui() {
                w.invoke_focus_keys();
            }
        }
    }
}
