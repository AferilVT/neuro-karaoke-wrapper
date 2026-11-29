//! Radio: the live stream plus what is on air. Now-playing is polled every 10 s, but only while
//! this screen is shown or the radio is the source; results older than the newest request are
//! dropped (`RadioPoll`). Radio songs have no server id, so no lyrics and no heart.
use crate::app::{post, song_row, with_app, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::Screen;
use nk_app::state::{listeners_label, RadioPoll};
use nk_core::api::radio::{self, RadioSong, RadioState};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use slint::{Image, ModelRc};
use std::rc::Rc;
use std::time::Duration;

const POLL_EVERY: Duration = Duration::from_secs(10);
const PLACEHOLDER_TITLE: &str = "NeuroKaraoke Radio";

#[derive(Default)]
pub struct RadioScreenState {
    poll: RadioPoll,
    timer: slint::Timer,
    /// Hero cover shown on the screen, and the generation its request was stamped with.
    cover_url: Option<String>,
    cover_gen: u64,
    /// Song ids behind the two lists, so a poll that changes nothing keeps the models.
    lists_key: Vec<String>,
    lists_gen: u64,
    upcoming: Option<Rc<SongsModel>>,
    history: Option<Rc<SongsModel>>,
    /// What the player bar shows for the radio (title, cover); redrawn only when it changes.
    bar_key: Option<(String, Option<String>)>,
    /// Bumped by pause/stop so a pending reconnect timer does nothing.
    pub(crate) reconnect_gen: u64,
}

impl App {
    pub(crate) fn radio_enter(&mut self) {
        self.radio_render();
    }

    pub(crate) fn radio_leave(&mut self) {
        self.radio.cover_gen += 1;
        self.radio.cover_url = None;
        self.radio.lists_gen += 1;
        self.radio.lists_key.clear();
        for m in [self.radio.upcoming.take(), self.radio.history.take()].into_iter().flatten() {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_radio_cover(Image::default());
            w.set_radio_upcoming(ModelRc::default());
            w.set_radio_history(ModelRc::default());
        }
    }

    /// Runs the poll timer while it is needed, and polls at once when it starts. `navigate`
    /// calls this after switching screens, so `self.screen` is already the destination.
    pub(crate) fn radio_update_polling(&mut self) {
        let wanted = matches!(self.screen, Screen::Radio | Screen::Home) || self.state.is_radio();
        if wanted && !self.radio.timer.running() {
            self.radio.timer.start(slint::TimerMode::Repeated, POLL_EVERY, || with_app(|a| a.radio_poll_tick()));
            self.radio_poll();
        } else if !wanted {
            self.radio.timer.stop();
        }
    }

    /// A poll the user asked for (screen shown, Retry, Listen).
    pub fn radio_poll(&mut self) {
        let ticket = self.radio.poll.begin();
        self.radio_fetch(ticket);
    }

    /// The 10 s timer: skipped while the previous request is still out.
    fn radio_poll_tick(&mut self) {
        if let Some(ticket) = self.radio.poll.begin_if_idle() {
            self.radio_fetch(ticket);
        }
    }

    fn radio_fetch(&self, ticket: u64) {
        crate::perf::mark("radio_poll");
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = radio::fetch(&client);
            post(move |app| app.on_radio_state(ticket, result));
        });
    }

    fn on_radio_state(&mut self, ticket: u64, result: Result<RadioState, nk_core::NkError>) {
        if !self.radio.poll.on_result(ticket, result) {
            return;
        }
        if matches!(self.screen, Screen::Radio | Screen::Home) {
            self.radio_render();
        }
        if self.state.is_radio() {
            self.radio_show_bar();
        }
    }

    /// The song the radio is playing now, as the player bar shows it.
    pub(crate) fn radio_song(&self) -> Song {
        match self.radio.poll.last.as_ref().and_then(|s| s.current.as_ref()) {
            Some(c) => c.to_song(),
            None => Song { title: PLACEHOLDER_TITLE.into(), audio_url: radio::stream_url().into(), ..Default::default() },
        }
    }

    /// Player bar title/cover/theme for the radio, plus the listener label.
    pub(crate) fn radio_show_bar(&mut self) {
        let song = self.radio_song();
        if let Some(w) = self.ui() {
            let n = self.radio.poll.last.as_ref().map_or(0, |s| s.listener_count);
            w.set_live_label(if self.radio.poll.last.is_some() { listeners_label(n).into() } else { "".into() });
        }
        let key = (song.title.clone(), song.cover_url.clone());
        if self.radio.bar_key.as_ref() == Some(&key) {
            return;
        }
        self.radio.bar_key = Some(key);
        self.singer = song.singer;
        self.apply_theme();
        self.show_now_playing(Some(&song));
    }

    pub(crate) fn radio_render(&mut self) {
        let Some(w) = self.ui() else { return };
        let poll = &self.radio.poll;
        let next = poll.last.as_ref().and_then(|s| s.upcoming.first()).map(|s| s.title.clone()).unwrap_or_default();
        w.set_home_radio_next(next.into());
        let Some(st) = poll.last.clone() else {
            match &poll.error {
                Some(e) => {
                    w.set_radio_message(e.as_str().into());
                    w.set_radio_state(2);
                }
                None => w.set_radio_state(0),
            }
            return;
        };
        w.set_radio_message(poll.error.clone().unwrap_or_default().into());
        w.set_radio_playlist(st.playlist_name.as_str().into());
        w.set_radio_listeners(listeners_label(st.listener_count).into());
        w.set_radio_offline(st.offline && st.current.is_none());
        match &st.current {
            Some(c) => {
                w.set_radio_title(c.title.as_str().into());
                w.set_radio_artist(c.original_artists.join(", ").into());
                w.set_radio_cover_artist(c.cover_artist_display().into());
                w.set_radio_credit(c.art_credit.clone().unwrap_or_default().into());
            }
            None => {
                w.set_radio_title(if st.offline { "Radio offline" } else { "Nothing playing" }.into());
                w.set_radio_artist("".into());
                w.set_radio_cover_artist("".into());
                w.set_radio_credit("".into());
            }
        }
        w.set_radio_state(1);
        self.radio_hero_cover(st.current.as_ref().and_then(|c| c.cover_url.clone()));
        self.radio_lists(&st);
    }

    fn radio_hero_cover(&mut self, url: Option<String>) {
        if url == self.radio.cover_url {
            return;
        }
        self.radio.cover_url = url.clone();
        self.radio.cover_gen += 1;
        if let Some(w) = self.ui() {
            w.set_radio_cover(Image::default());
        }
        let Some(url) = url else { return };
        let gen = self.radio.cover_gen;
        let width = ThumbSize::Hero.decode_width(self.scale);
        self.loader.request(url, width, self.image_gen.get(), move |rgba| post(move |app| app.on_radio_cover(gen, rgba)));
    }

    fn on_radio_cover(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.radio.cover_gen && matches!(self.screen, Screen::Radio | Screen::Home) {
            if let Some(w) = self.ui() {
                w.set_radio_cover(to_slint(&rgba));
            }
        }
    }

    fn radio_lists(&mut self, st: &RadioState) {
        let key: Vec<String> = st.upcoming.iter().chain(&st.history).map(|s| format!("{}|{}", s.id, s.title)).collect();
        if key == self.radio.lists_key && self.radio.upcoming.is_some() {
            return;
        }
        self.radio.lists_key = key;
        self.radio.lists_gen += 1;
        let gen = self.radio.lists_gen;
        let upcoming = self.radio_model(&st.upcoming, gen, false);
        let history = self.radio_model(&st.history, gen, true);
        for m in [self.radio.upcoming.replace(upcoming.clone()), self.radio.history.replace(history.clone())]
            .into_iter()
            .flatten()
        {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_radio_upcoming(ModelRc::from(upcoming));
            w.set_radio_history(ModelRc::from(history));
        }
    }

    fn radio_model(&self, songs: &[RadioSong], gen: u64, history: bool) -> Rc<SongsModel> {
        let as_songs: Vec<Song> = songs.iter().map(RadioSong::to_song).collect();
        let rows = as_songs.iter().map(song_row).collect();
        let urls = as_songs.iter().map(|s| s.cover_url.clone()).collect();
        Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_radio_list_cover(gen, history, i, rgba))),
        ))
    }

    fn on_radio_list_cover(&mut self, gen: u64, history: bool, index: usize, rgba: Rgba) {
        if gen != self.radio.lists_gen {
            return;
        }
        let model = if history { &self.radio.history } else { &self.radio.upcoming };
        if let Some(m) = model {
            m.set_cover(index, to_slint(&rgba));
        }
    }

    /// "Listen live" (and play while the radio is the stopped source).
    pub fn radio_listen(&mut self) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.radio_listen());
            return;
        }
        if self.listen.is_active() {
            self.listen_disconnect();
        }
        let url = self.state.start_radio();
        self.radio.bar_key = None;
        self.start(url);
        self.radio_update_polling();
    }

    /// Pause on live radio: drop the connection so play resumes at the live point.
    pub(crate) fn radio_pause(&mut self) {
        self.radio.reconnect_gen += 1;
        // A connect may still be in flight; whatever it reports now must change nothing.
        self.state.detach();
        self.engine.stop();
        self.has_track = false;
        self.set_playing(false);
    }

    /// The screen's Stop: leave radio mode and give the player bar back to the queue.
    pub fn radio_stop(&mut self) {
        self.radio_pause();
        self.state.stop_radio();
        self.radio.bar_key = None;
        self.set_playing(false);
        let song = self.state.queue.current().cloned();
        if let Some(s) = &song {
            self.singer = s.singer;
            self.apply_theme();
        }
        self.show_now_playing(song.as_ref());
        self.refresh_heart();
        self.radio_update_polling();
    }

    /// The stream dropped: try again after `delay`, unless the user paused or left the radio.
    pub(crate) fn radio_reconnect(&mut self, delay: Duration) {
        self.radio.reconnect_gen += 1;
        let gen = self.radio.reconnect_gen;
        self.show_notice("Reconnecting…");
        slint::Timer::single_shot(delay, move || {
            with_app(|a| {
                if a.radio.reconnect_gen == gen && a.state.is_radio() && a.has_track {
                    a.start(radio::stream_url().to_owned());
                }
            })
        });
    }

    /// Every reconnect attempt failed.
    pub(crate) fn radio_gave_up(&mut self) {
        self.has_track = false;
        self.set_playing(false);
        self.show_notice("Radio connection lost.");
    }
}
