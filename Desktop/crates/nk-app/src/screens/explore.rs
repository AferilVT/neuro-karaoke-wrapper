//! Explore screen: community playlists, paged from the API; songs from idk's public detail.
use nk_app::playlist_view::filter;
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::{CardsModel, SongsModel};
use crate::screens::Screen;
use crate::SetlistCard;
use nk_app::state::ExploreState;
use nk_core::api::explore::{self, Sort};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::{Playlist, Song};
use nk_core::NkError;
use slint::{Image, ModelRc};
use std::rc::Rc;

#[derive(Default)]
pub struct ExploreScreenState {
    st: ExploreState,
    started: bool,
    page_loading: bool,
    cards: Option<Rc<CardsModel>>,
    cards_gen: u64,
    songs: Vec<Song>,
    songs_model: Option<Rc<SongsModel>>,
    songs_gen: u64,
    /// "Search in playlist…" and the rows of `songs` it leaves, in order.
    query: String,
    view: Vec<usize>,
}

fn card(p: &Playlist) -> SetlistCard {
    let songs = if p.song_count == 1 { "1 song".to_owned() } else { format!("{} songs", p.song_count) };
    let plays = if p.play_count == 1 { "1 play".to_owned() } else { format!("{} plays", p.play_count) };
    SetlistCard { title: p.title.as_str().into(), subtitle: format!("{songs} · {plays}").into(), cover: Image::default() }
}

fn sort_index(s: Sort) -> i32 {
    match s {
        Sort::Updated => 0,
        Sort::Plays => 1,
        Sort::Name => 2,
    }
}

impl App {
    pub(crate) fn explore_enter(&mut self) {
        if !self.explore.started {
            self.explore.started = true;
            self.explore_reset("", Sort::Updated);
            return;
        }
        let Some(w) = self.ui() else { return };
        w.set_explore_card_rows(self.explore.cards.clone().map(ModelRc::from).unwrap_or_default());
        w.set_explore_songs(self.explore.songs_model.clone().map(ModelRc::from).unwrap_or_default());
    }

    pub(crate) fn explore_leave(&mut self) {
        if let Some(m) = &self.explore.cards {
            m.clear_covers();
        }
        if let Some(m) = &self.explore.songs_model {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_explore_card_rows(ModelRc::default());
            w.set_explore_songs(ModelRc::default());
        }
    }

    pub fn explore_search(&mut self, query: &str) {
        let sort = self.explore.st.sort;
        self.explore_reset(query, sort);
    }

    pub fn explore_set_sort(&mut self, index: i32) {
        let sort = match index {
            1 => Sort::Plays,
            2 => Sort::Name,
            _ => Sort::Updated,
        };
        let query = self.explore.st.query.clone();
        self.explore_reset(&query, sort);
    }

    fn explore_reset(&mut self, query: &str, sort: Sort) {
        let gen = self.explore.st.reset(query, sort);
        self.bump_images();
        self.explore.cards_gen += 1;
        let cards_gen = self.explore.cards_gen;
        let model = Rc::new(CardsModel::new(
            Vec::new(),
            Vec::new(),
            self.columns,
            self.requester(ThumbSize::Card, move |i, rgba| post(move |app| app.on_explore_cover(cards_gen, i, rgba))),
        ));
        self.explore.cards = Some(model.clone());
        self.explore_close();
        if let Some(w) = self.ui() {
            w.set_explore_sort(sort_index(sort));
            w.set_explore_load_state(0);
            w.set_explore_can_load_more(false);
            w.set_explore_card_rows(ModelRc::from(model));
        }
        self.explore_fetch(gen, 0);
    }

    pub fn explore_load_more(&mut self) {
        if self.explore.page_loading || !self.explore.st.can_load_more {
            return;
        }
        let (gen, start) = (self.explore.st.generation, self.explore.st.playlists.len());
        self.explore_fetch(gen, start);
    }

    fn explore_fetch(&mut self, gen: u64, start: usize) {
        self.explore.page_loading = true;
        if let Some(w) = self.ui() {
            w.set_explore_loading_more(start > 0);
        }
        let (client, query, sort) = (self.client.clone(), self.explore.st.query.clone(), self.explore.st.sort);
        std::thread::spawn(move || {
            let page = explore::fetch_page(&client, start, &query, sort);
            post(move |app| app.on_explore_page(gen, page));
        });
    }

    fn on_explore_page(&mut self, gen: u64, page: Result<Vec<Playlist>, NkError>) {
        if gen != self.explore.st.generation {
            return; // an older search/sort; its successor's request is (or was) in flight
        }
        self.explore.page_loading = false;
        let error = page.as_ref().err().map(|e| e.to_string());
        let before = self.explore.st.playlists.len();
        let accepted = self.explore.st.on_page(gen, page);
        let Some(w) = self.ui() else { return };
        w.set_explore_loading_more(false);
        w.set_explore_can_load_more(self.explore.st.can_load_more);
        if accepted {
            let new = &self.explore.st.playlists[before..];
            if let Some(m) = &self.explore.cards {
                m.append(new.iter().map(card).collect(), new.iter().map(|p| p.display_cover().map(str::to_owned)).collect());
            }
        }
        match (self.explore.st.playlists.is_empty(), error) {
            (true, Some(e)) => {
                w.set_explore_error(format!("Couldn't load playlists: {e}").into());
                w.set_explore_load_state(2);
            }
            (true, None) => {
                w.set_explore_error("No playlists found.".into());
                w.set_explore_load_state(2);
            }
            _ => w.set_explore_load_state(1),
        }
    }

    fn on_explore_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.explore.cards_gen {
            if let Some(m) = &self.explore.cards {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn explore_open(&mut self, index: usize) {
        let Some(p) = self.explore.st.playlists.get(index) else { return };
        let (id, title, sub) = (p.id.clone(), p.title.clone(), p.description.clone());
        self.bump_images();
        let gen = self.explore.st.open(index);
        self.explore.songs.clear();
        self.explore.songs_model = None;
        self.explore.query.clear();
        self.explore.view.clear();
        if let Some(w) = self.ui() {
            w.set_explore_pl_query("".into());
            w.set_explore_open_title(title.into());
            w.set_explore_open_subtitle(sub.into());
            w.set_explore_songs_state(0);
            w.set_explore_songs(ModelRc::default());
            w.set_explore_showing_songs(true);
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let songs = explore::fetch_detail(&client, &id);
            post(move |app| app.on_explore_detail(gen, songs));
        });
    }

    fn on_explore_detail(&mut self, gen: u64, result: Result<Vec<Song>, NkError>) {
        let Some(result) = self.explore.st.on_detail(gen, result) else { return };
        let Some(w) = self.ui() else { return };
        match result {
            Ok(songs) if songs.is_empty() => {
                w.set_explore_songs_message("This playlist has no playable songs.".into());
                w.set_explore_songs_state(2);
            }
            Ok(songs) => {
                self.explore.songs = songs;
                self.explore_render_songs();
            }
            Err(e) => {
                w.set_explore_songs_message(format!("Couldn't load this playlist: {e}").into());
                w.set_explore_songs_state(2);
            }
        }
    }

    /// The open playlist's songs that match the search box.
    fn explore_render_songs(&mut self) {
        let Some(w) = self.ui() else { return };
        self.explore.view = filter(&self.explore.songs, &self.explore.query);
        if self.explore.view.is_empty() {
            self.explore.songs_model = None;
            w.set_explore_songs(ModelRc::default());
            w.set_explore_songs_message(format!("No songs match “{}”.", self.explore.query.trim()).into());
            w.set_explore_songs_state(2);
            return;
        }
        let visible = self.explore_visible();
        self.explore.songs_gen += 1;
        let sgen = self.explore.songs_gen;
        let model = Rc::new(SongsModel::new(
            visible.iter().map(song_row).collect(),
            visible.iter().map(|s| s.cover_url.clone()).collect(),
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_explore_song_cover(sgen, i, rgba))),
        ));
        self.explore.songs_model = Some(model.clone());
        w.set_explore_songs(ModelRc::from(model));
        w.set_explore_songs_state(1);
    }

    fn explore_visible(&self) -> Vec<Song> {
        self.explore.view.iter().filter_map(|&i| self.explore.songs.get(i).cloned()).collect()
    }

    pub fn explore_search_playlist(&mut self, query: &str) {
        self.explore.query = query.to_owned();
        if self.explore.songs.is_empty() {
            return; // still loading, or the playlist has no songs
        }
        self.bump_images();
        self.explore_render_songs();
    }

    pub fn explore_play_order(&mut self, from_last: bool) {
        self.play_songs_ordered(self.explore_visible(), from_last);
    }

    pub fn explore_shuffle_play(&mut self) {
        self.shuffle_play_songs(self.explore_visible());
    }

    fn on_explore_song_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.explore.songs_gen {
            if let Some(m) = &self.explore.songs_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn explore_close(&mut self) {
        if self.screen == Screen::Explore {
            self.bump_images();
        }
        self.explore.st.close();
        self.explore.songs.clear();
        self.explore.songs_model = None;
        self.explore.songs_gen += 1;
        if let Some(w) = self.ui() {
            w.set_explore_showing_songs(false);
            w.set_explore_songs(ModelRc::default());
        }
    }

    /// Click: plays the listed (searched) songs from there.
    pub fn explore_play(&mut self, row: usize) {
        self.play_songs_from(self.explore_visible(), row);
    }

    pub(crate) fn explore_set_columns(&self, columns: usize) {
        if let Some(m) = &self.explore.cards {
            m.set_columns(columns);
        }
    }
}

impl App {
    /// Row `row` of the open playlist (for Play next / Add to queue).
    pub(crate) fn explore_song_at(&self, row: usize) -> Option<nk_core::models::Song> {
        self.explore.view.get(row).and_then(|&i| self.explore.songs.get(i).cloned())
    }
}
