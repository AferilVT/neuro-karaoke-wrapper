//! What the Electron app had besides playback: always on top, the sleep timer and Discord Rich
//! Presence. Settings and the tray menu both drive them.
use crate::app::{with_app, App};
use nk_app::media::presence;
use nk_core::discord;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the sleep timer's labels refresh and its end is checked.
const SLEEP_TICK: Duration = Duration::from_secs(15);

impl App {
    /// Startup: apply the saved window and Discord settings.
    pub fn extras_init(&mut self) {
        if let Some(w) = self.ui() {
            w.set_on_top(self.settings.always_on_top);
        }
        if self.settings.discord_presence {
            self.discord = Some(discord::start());
        }
        self.sleep_render();
    }

    // ---- always on top ------------------------------------------------------------------------

    pub fn set_always_on_top(&mut self, on: bool) {
        self.settings.always_on_top = on;
        self.save_settings();
        if let Some(w) = self.ui() {
            w.set_on_top(on);
        }
        if let Some(t) = self.tray.as_ref() {
            t.set_on_top(on);
        }
    }

    // ---- sleep timer --------------------------------------------------------------------------

    pub fn sleep_menu_open(&mut self, x: f32, y: f32) {
        self.sleep_menu = true;
        if let Some(w) = self.ui() {
            w.set_sleep_x(x);
            w.set_sleep_y(y);
            w.set_sleep_message("".into());
            w.set_sleep_custom("".into());
            w.set_sleep_open(true);
        }
    }

    /// True when it was open.
    pub fn sleep_menu_close(&mut self) -> bool {
        let was = std::mem::take(&mut self.sleep_menu);
        if let Some(w) = self.ui() {
            w.set_sleep_open(false);
        }
        was
    }

    /// "Custom…": starts the timer, or says what is wrong with `text`.
    pub fn sleep_custom(&mut self, text: &str) {
        match nk_app::sleep_timer::parse_custom(text) {
            Ok(m) => self.set_sleep(m as i32),
            Err(msg) => {
                if let Some(w) = self.ui() {
                    w.set_sleep_message(msg.into());
                }
            }
        }
    }

    /// Minutes from the tray, Settings or the sleep menu; 0 cancels.
    pub fn set_sleep(&mut self, minutes: i32) {
        self.sleep_menu_close();
        if minutes <= 0 {
            self.sleep.cancel();
            self.sleep_minutes = 0;
            self.sleep_tick = None;
        } else {
            self.sleep.start(minutes as u32, Instant::now());
            self.sleep_minutes = minutes;
            let timer = slint::Timer::default();
            timer.start(slint::TimerMode::Repeated, SLEEP_TICK, || with_app(|a| a.sleep_check()));
            self.sleep_tick = Some(timer);
        }
        self.sleep_render();
    }

    fn sleep_check(&mut self) {
        if self.sleep.take_expired(Instant::now()) {
            self.sleep_minutes = 0;
            self.sleep_tick = None;
            if self.playing {
                self.play_pause();
            }
        }
        self.sleep_render();
    }

    fn sleep_render(&self) {
        let left = self.sleep.remaining_label(Instant::now());
        if let Some(w) = self.ui() {
            w.set_set_sleep_minutes(self.sleep_minutes);
            w.set_sleep_left(left.clone().unwrap_or_default().into());
            let detail = match &left {
                Some(l) => format!("Pauses playback in {l}."),
                None => "Pauses playback after a while.".to_owned(),
            };
            w.set_set_sleep_detail(detail.into());
        }
        if let Some(t) = self.tray.as_ref() {
            let title = match &left {
                Some(l) => format!("Sleep timer ({l} left)"),
                None => "Sleep timer".to_owned(),
            };
            t.set_sleep_title(title.into());
            t.set_sleep_active(left.is_some());
        }
    }

    // ---- Discord ------------------------------------------------------------------------------

    pub fn set_discord_presence(&mut self, on: bool) {
        self.settings.discord_presence = on;
        self.save_settings();
        // Dropping the handle clears the activity.
        self.discord = on.then(discord::start);
        self.discord_refresh();
        if let Some(w) = self.ui() {
            w.set_set_discord(on);
        }
    }

    /// Sends what the player shows now (the worker gathers and paces updates).
    pub(crate) fn discord_refresh(&self) {
        let Some(d) = self.discord.as_ref() else { return };
        let p = match (&self.np, self.has_track) {
            (Some(np), true) => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                Some(presence(np, self.playing, self.position_ms.max(0) as u64, now))
            }
            _ => None,
        };
        d.set(p);
    }
}
