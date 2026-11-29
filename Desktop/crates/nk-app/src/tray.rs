//! The notification-area icon: show/hide, transport, close-to-tray and Quit.

use crate::app::{post, with_app, App};
use crate::Tray;
use nk_app::media::{hides_on_close, play_label, tray_tooltip, window_title};
use slint::ComponentHandle;

/// Creates the tray and wires its menu. Called once, after the App is installed.
pub fn install() {
    if !nk_app::platform::tray_host_available() {
        // No tray: closing the window quits (`hides_on_close` sees no tray).
        eprintln!("tray icon unavailable: this desktop shows no tray icons");
        return;
    }
    let tray = match Tray::new() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("tray icon unavailable: {e}");
            return;
        }
    };
    tray.on_toggle_window(|| post(|a| a.toggle_window()));
    tray.on_play_pause(|| post(|a| a.play_pause()));
    tray.on_next(|| post(|a| a.next()));
    tray.on_previous(|| post(|a| a.previous()));
    // Posted, so the checkable item has already flipped `close-to-tray` when this reads it.
    tray.on_close_to_tray_toggled(|| {
        post(|a| {
            if let Some(on) = a.tray.as_ref().map(|t| t.get_close_to_tray()) {
                a.set_close_to_tray(on);
            }
        })
    });
    tray.on_on_top_toggled(|| {
        post(|a| {
            if let Some(on) = a.tray.as_ref().map(|t| t.get_on_top()) {
                a.set_always_on_top(on);
            }
        })
    });
    tray.on_sleep(|m| post(move |a| a.set_sleep(m)));
    tray.on_quit(|| post(|a| a.quit()));
    with_app(|a| {
        tray.set_close_to_tray(a.settings.close_to_tray);
        tray.set_on_top(a.settings.always_on_top);
        a.tray = Some(tray);
        a.refresh_tray();
    });
}

impl App {
    /// The window title, tooltip and menu labels follow the player bar.
    pub(crate) fn refresh_tray(&self) {
        let Some(w) = self.ui() else { return };
        let title = w.get_now_title();
        let artist = w.get_now_artist();
        w.set_window_title(window_title(self.has_track.then_some((title.as_str(), artist.as_str()))).into());
        let Some(t) = self.tray.as_ref() else { return };
        t.set_hover_text(tray_tooltip(self.has_track.then_some(title.as_str())).into());
        t.set_play_label(play_label(self.playing).into());
        t.set_can_skip(!self.state.is_external());
    }

    /// From the tray menu or Settings: both show the same value.
    pub(crate) fn set_close_to_tray(&mut self, on: bool) {
        self.settings.close_to_tray = on;
        self.save_settings();
        if let Some(t) = &self.tray {
            t.set_close_to_tray(on);
        }
        self.settings_render();
    }

    /// A shown, un-minimised window hides; anything else comes to the front.
    pub(crate) fn toggle_window(&self) {
        let Some(w) = self.ui() else { return };
        let win = w.window();
        if win.is_visible() && !win.is_minimized() {
            let _ = w.hide();
        } else {
            let _ = w.show();
            win.set_minimized(false);
        }
    }

    /// The window's close button: to the tray, or quit.
    pub(crate) fn close_requested(&mut self) {
        if !hides_on_close(self.settings.close_to_tray, self.tray.is_some()) {
            self.quit();
        }
    }

    pub(crate) fn quit(&mut self) {
        self.engine.stop();
        self.tray = None;
        // Clears the Discord activity.
        self.discord = None;
        let _ = slint::quit_event_loop();
    }
}
