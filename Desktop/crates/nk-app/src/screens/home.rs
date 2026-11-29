//! Home (the start screen, like the website's): the live radio card, the newest setlist, this
//! week's trending songs and catalog stats. Trending and stats are fetched once per run (Retry
//! fetches again); the radio card shares the Radio screen's poll.
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::Screen;
use crate::{DistPart, GenreRow};
use nk_app::state::{latest_setlist, plays_label, LoadState};
use nk_core::api::home::{self, HomeData};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use nk_core::theme::{EVIL, NEURO, TWINS};
use slint::{ModelRc, VecModel};
use std::rc::Rc;

const RECENT_SHOWN: usize = 5;

#[derive(Default)]
pub struct HomeState {
    /// Trending + stats, once fetched.
    data: Option<HomeData>,
    loading: bool,
    trending: Vec<Song>,
    /// Catalog index of the setlist shown as "Recent setlist".
    recent: Option<usize>,
    recent_model: Option<Rc<SongsModel>>,
    trending_model: Option<Rc<SongsModel>>,
    gen: u64,
}

pub(crate) fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl App {
    /// Startup: Home is the first screen, so run its entry (navigate never ran).
    pub fn home_start(&mut self) {
        self.home_enter();
        self.radio_update_polling();
    }

    pub(crate) fn home_enter(&mut self) {
        self.radio_render();
        self.home_render_recent();
        if self.home.data.is_some() {
            self.home_render_data();
        } else if !self.home.loading {
            self.home_fetch();
        }
    }

    pub(crate) fn home_leave(&mut self) {
        self.radio_leave();
        self.home.gen += 1;
        for m in [self.home.recent_model.take(), self.home.trending_model.take()].into_iter().flatten() {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_home_recent_songs(ModelRc::default());
            w.set_home_trending(ModelRc::default());
        }
    }

    /// New catalog (first load or refresh): the newest setlist may have changed.
    pub(crate) fn home_catalog_changed(&mut self) {
        if self.screen == Screen::Home {
            self.home_render_recent();
        }
    }

    fn home_fetch(&mut self) {
        self.home.loading = true;
        if let Some(w) = self.ui() {
            w.set_home_trending_state(0);
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let data = home::fetch(&client);
            post(move |app| app.on_home_data(data));
        });
    }

    fn on_home_data(&mut self, data: HomeData) {
        self.home.loading = false;
        self.home.trending = data.trending.as_ref().map(|t| t.iter().map(|x| x.song.clone()).collect()).unwrap_or_default();
        self.home.data = Some(data);
        if self.screen == Screen::Home {
            self.home_render_data();
        }
    }

    pub fn home_retry(&mut self) {
        self.home.data = None;
        if !self.home.loading {
            self.home_fetch();
        }
    }

    fn home_render_recent(&mut self) {
        let LoadState::Ready(c) = &self.state.catalog else { return };
        let Some(i) = latest_setlist(&c.setlists) else { return };
        let p = &c.setlists[i];
        let songs = &p.songs[..p.songs.len().min(RECENT_SHOWN)];
        let rows = songs.iter().map(song_row).collect();
        let urls = songs.iter().map(|s| s.cover_url.clone()).collect();
        let (title, sub) = (p.title.clone(), crate::app::subtitle(p));
        self.home.recent = Some(i);
        self.home.gen += 1;
        let gen = self.home.gen;
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_home_cover(gen, false, i, rgba))),
        ));
        if let Some(old) = self.home.recent_model.replace(model.clone()) {
            old.clear_covers();
        }
        // Covers of the trending list carry the old generation now: rebuild it too.
        if self.home.data.is_some() {
            self.home_render_trending();
        }
        if let Some(w) = self.ui() {
            w.set_home_recent_title(title.into());
            w.set_home_recent_subtitle(sub.into());
            w.set_home_recent_songs(ModelRc::from(model));
        }
    }

    fn home_render_data(&mut self) {
        self.home_render_trending();
        let Some(data) = &self.home.data else { return };
        let Some(w) = self.ui() else { return };
        match data.distribution {
            Some(d) => {
                let f = d.fractions();
                let parts = [
                    ("Neuro", d.neuro, rgb(NEURO.primary)),
                    ("Evil", d.evil, rgb(EVIL.primary)),
                    ("Duet", d.duet, rgb(TWINS.primary)),
                    ("Other", d.other, rgb(NEURO.text_muted)),
                ];
                let rows: Vec<DistPart> = parts
                    .iter()
                    .zip(f)
                    .map(|(&(label, count, color), fraction)| DistPart {
                        label: label.into(),
                        count: count.min(i32::MAX as u32) as i32,
                        fraction,
                        color,
                    })
                    .collect();
                w.set_home_dist_total(d.total.min(i32::MAX as u32) as i32);
                w.set_home_dist(ModelRc::new(VecModel::from(rows)));
            }
            None => w.set_home_dist_total(0),
        }
        let top = data.genres.first().map_or(1, |g| g.1.max(1));
        let genres: Vec<GenreRow> = data
            .genres
            .iter()
            .map(|(name, n)| GenreRow {
                name: name.as_str().into(),
                count: (*n).min(i32::MAX as u32) as i32,
                fraction: *n as f32 / top as f32,
            })
            .collect();
        w.set_home_genres(ModelRc::new(VecModel::from(genres)));
    }

    fn home_render_trending(&mut self) {
        let Some(data) = &self.home.data else { return };
        let Some(w) = self.ui() else { return };
        let list = match &data.trending {
            Err(e) => {
                w.set_home_trending_message(format!("Couldn't load trending songs ({e}).").into());
                w.set_home_trending_state(2);
                return;
            }
            Ok(list) if list.is_empty() => {
                w.set_home_trending_message("Nothing has been played this week yet.".into());
                w.set_home_trending_state(2);
                return;
            }
            Ok(list) => list,
        };
        let rows = list
            .iter()
            .map(|t| {
                let mut row = song_row(&t.song);
                // The endpoint ranks by this week but counts all-time plays.
                let plays = format!("{} total", plays_label(t.plays));
                row.artist = if row.artist.is_empty() { plays.into() } else { format!("{} · {plays}", row.artist).into() };
                row
            })
            .collect();
        let urls = list.iter().map(|t| t.song.cover_url.clone()).collect();
        let gen = self.home.gen;
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_home_cover(gen, true, i, rgba))),
        ));
        if let Some(old) = self.home.trending_model.replace(model.clone()) {
            old.clear_covers();
        }
        w.set_home_trending(ModelRc::from(model));
        w.set_home_trending_state(1);
    }

    fn on_home_cover(&mut self, gen: u64, trending: bool, index: usize, rgba: Rgba) {
        if gen != self.home.gen {
            return;
        }
        let m = if trending { &self.home.trending_model } else { &self.home.recent_model };
        if let Some(m) = m {
            m.set_cover(index, to_slint(&rgba));
        }
    }

    pub fn home_open_recent(&mut self) {
        let Some(i) = self.home.recent else { return };
        self.navigate(Screen::Setlists);
        self.open(i);
    }

    pub fn home_play_recent(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.home_play_recent(row));
            return;
        }
        let Some(i) = self.home.recent else { return };
        if let Some(url) = self.state.play_setlist(i, row) {
            self.queued_setlist = Some(i);
            self.start_from_row(url);
        }
    }

    pub fn home_play_trending(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.home_play_trending(row));
            return;
        }
        if let Some(url) = self.state.play_list(self.home.trending.clone(), row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }

    /// Play next / Add to queue: list 0 is the recent setlist, 1 the trending songs.
    pub(crate) fn home_song_at(&self, list: i32, row: usize) -> Option<Song> {
        match list {
            0 => {
                let LoadState::Ready(c) = &self.state.catalog else { return None };
                c.setlists.get(self.home.recent?)?.songs.get(row).cloned()
            }
            1 => self.home.trending.get(row).cloned(),
            _ => None,
        }
    }
}
