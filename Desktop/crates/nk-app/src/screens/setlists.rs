//! Setlists screen: the card grid and one setlist's songs.
use crate::app::{post, song_row, subtitle, App};
use crate::images::to_slint;
use crate::models::{CardsModel, SongsModel};
use crate::screens::Screen;
use crate::SetlistCard;
use nk_app::state::LoadState;
use nk_core::images::{Rgba, ThumbSize};
use slint::{Image, ModelRc};
use std::rc::Rc;

impl App {
    pub(crate) fn render_catalog(&mut self) {
        let Some(w) = self.ui() else { return };
        match &self.state.catalog {
            LoadState::Loading => w.set_setlists_state(0),
            LoadState::Failed(msg) => {
                w.set_setlists_error(msg.into());
                w.set_setlists_state(2);
            }
            LoadState::Ready(c) => {
                let cards: Vec<SetlistCard> = c
                    .setlists
                    .iter()
                    .map(|p| SetlistCard { title: p.title.as_str().into(), subtitle: subtitle(p).into(), cover: Image::default() })
                    .collect();
                let urls = c.setlists.iter().map(|p| p.display_cover().map(str::to_owned)).collect();
                self.cards_gen += 1;
                let gen = self.cards_gen;
                let model = Rc::new(CardsModel::new(
                    cards,
                    urls,
                    self.columns,
                    self.requester(ThumbSize::Card, move |index, rgba| {
                        post(move |app| app.on_card_cover(gen, index, rgba))
                    }),
                ));
                self.cards = Some(model);
                self.grid_scroll = 0.0;
                self.attach_setlists();
                w.set_setlists_state(1);
                crate::perf::mark("setlists_ready");
            }
        }
    }


    fn on_card_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.cards_gen {
            if let Some(m) = &self.cards {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn set_columns(&mut self, columns: i32) {
        self.columns = columns.max(1) as usize;
        self.explore_set_columns(self.columns);
        self.library_set_columns(self.columns);
        if let Some(m) = &self.cards {
            m.set_columns(self.columns);
        }
    }

    // ---- setlist detail --------------------------------------------------------------------

    pub fn open(&mut self, index: usize) {
        self.bump_images();
        let LoadState::Ready(c) = &self.state.catalog else { return };
        let Some(p) = c.setlists.get(index) else { return };
        let rows = p.songs.iter().map(song_row).collect();
        let urls = p.songs.iter().map(|s| s.cover_url.clone()).collect();
        let (title, sub) = (p.title.clone(), subtitle(p));
        self.songs_gen += 1;
        let gen = self.songs_gen;
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_song_cover(gen, i, rgba))),
        ));
        self.songs = Some(model);
        self.songs_scroll = 0.0;
        self.open_setlist = Some(index);
        self.refresh_playing_marker();
        if let Some(w) = self.ui() {
            w.set_open_title(title.into());
            w.set_open_subtitle(sub.into());
            w.set_showing_songs(true);
        }
        self.attach_setlists();
    }

    pub fn close(&mut self) {
        self.bump_images();
        self.open_setlist = None;
        self.songs = None;
        self.songs_gen += 1;
        if let Some(w) = self.ui() {
            w.set_showing_songs(false);
            w.set_songs(ModelRc::default());
        }
    }

    fn on_song_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.songs_gen {
            if let Some(m) = &self.songs {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub(crate) fn refresh_playing_marker(&self) {
        self.soundbites_mark_playing();
        let Some(m) = &self.songs else { return };
        // By audio URL, so it stays right after the queue is edited.
        let current = (!self.state.is_external()).then(|| self.state.queue.current()).flatten();
        let playing = self.setlist_songs().and_then(|songs| nk_app::state::playing_row(songs, current));
        m.set_playing(playing);
    }

    pub fn play_song(&mut self, index: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.play_song(index));
            return;
        }
        let Some(setlist) = self.open_setlist else { return };
        if let Some(url) = self.state.play_setlist(setlist, index) {
            self.queued_setlist = Some(setlist);
            self.start_from_row(url);
        }
    }

    /// Hands the models (and saved scroll positions) to the window, if this screen is shown.
    fn attach_setlists(&self) {
        if self.screen != Screen::Setlists {
            return;
        }
        let Some(w) = self.ui() else { return };
        w.set_card_rows(self.cards.clone().map(ModelRc::from).unwrap_or_default());
        w.set_songs(self.songs.clone().map(ModelRc::from).unwrap_or_default());
        w.set_grid_scroll(self.grid_scroll);
        w.set_songs_scroll(self.songs_scroll);
    }

    pub(crate) fn setlists_leave(&mut self) {
        if let Some(w) = self.ui() {
            self.grid_scroll = w.get_grid_scroll();
            self.songs_scroll = w.get_songs_scroll();
            w.set_card_rows(ModelRc::default());
            w.set_songs(ModelRc::default());
        }
        if let Some(m) = &self.cards {
            m.clear_covers();
        }
        if let Some(m) = &self.songs {
            m.clear_covers();
        }
    }

    pub(crate) fn setlists_enter(&mut self) {
        self.attach_setlists();
    }
}

impl App {
    fn setlist_songs(&self) -> Option<&[nk_core::models::Song]> {
        let LoadState::Ready(c) = &self.state.catalog else { return None };
        Some(&c.setlists.get(self.open_setlist?)?.songs)
    }

    /// Row `row` of the open setlist (for Play next / Add to queue).
    pub(crate) fn setlist_song_at(&self, row: usize) -> Option<nk_core::models::Song> {
        self.setlist_songs()?.get(row).cloned()
    }
}
