//! Search screen: filters every catalog song on each edit and plays the result list.
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::Screen;
use nk_app::state::LoadState;
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use nk_core::search::{summary, SearchIndex, MAX_RESULTS};
use slint::ModelRc;
use std::rc::Rc;

/// Index, songs and current results; built on first visit, dropped when the catalog changes.
#[derive(Default)]
pub struct SearchState {
    index: Option<(SearchIndex, Vec<Song>)>,
    query: String,
    results: Vec<usize>,
    model: Option<Rc<SongsModel>>,
    gen: u64,
}

impl App {
    /// Build the catalog index if needed; false while the catalog isn't loaded.
    pub(crate) fn search_index_ready(&mut self) -> bool {
        if self.search.index.is_none() {
            let LoadState::Ready(c) = &self.state.catalog else { return false };
            let all = c.all_songs();
            let index = SearchIndex::new(&all);
            self.search.index = Some((index, all.into_iter().cloned().collect()));
        }
        true
    }

    /// The first `max` catalog matches for `query` (needs `search_index_ready`).
    pub(crate) fn search_songs(&self, query: &str, max: usize) -> Vec<Song> {
        let Some((index, songs)) = &self.search.index else { return Vec::new() };
        index.query(query, max).into_iter().map(|i| songs[i].clone()).collect()
    }

    pub(crate) fn search_enter(&mut self) {
        if !self.search_index_ready() {
            return;
        }
        let q = self.search.query.clone();
        self.search_edited(&q);
    }

    pub(crate) fn search_leave(&mut self) {
        if let Some(m) = &self.search.model {
            m.clear_covers();
        }
        self.search.model = None;
        self.search.gen += 1;
        if let Some(w) = self.ui() {
            w.set_search_results(ModelRc::default());
        }
    }

    /// The catalog (or its credits) changed: rebuild the index lazily.
    pub(crate) fn search_catalog_changed(&mut self) {
        self.search.index = None;
        if self.screen == Screen::Search {
            self.search_enter();
        }
    }

    pub fn search_edited(&mut self, query: &str) {
        self.search.query = query.to_owned();
        let Some((index, songs)) = &self.search.index else { return };
        let all = index.query(query, usize::MAX);
        let capped = all.len() > MAX_RESULTS;
        let text = summary(index.len(), query, all.len(), capped);
        let results: Vec<usize> = all.into_iter().take(MAX_RESULTS).collect();
        let rows = results.iter().map(|&i| song_row(&songs[i])).collect();
        let urls = results.iter().map(|&i| songs[i].cover_url.clone()).collect();
        self.search.results = results;
        self.bump_images();
        self.search.gen += 1;
        let gen = self.search.gen;
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_search_cover(gen, i, rgba))),
        ));
        self.search.model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_search_summary(text.into());
            w.set_search_results(ModelRc::from(model));
        }
    }

    fn on_search_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.search.gen {
            if let Some(m) = &self.search.model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn play_search(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.play_search(row));
            return;
        }
        let Some((_, songs)) = &self.search.index else { return };
        let list: Vec<Song> = self.search.results.iter().map(|&i| songs[i].clone()).collect();
        if let Some(url) = self.state.play_list(list, row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }
}

impl App {
    /// Row `row` of the results (for Play next / Add to queue).
    pub(crate) fn search_song_at(&self, row: usize) -> Option<Song> {
        let (_, songs) = self.search.index.as_ref()?;
        songs.get(*self.search.results.get(row)?).cloned()
    }
}
