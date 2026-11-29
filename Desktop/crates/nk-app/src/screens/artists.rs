//! Artists screen: artists from the catalog's credits, biographies from `/api/artists`
//! (fetched once on the first visit; failing is fine, artists just show without bios).
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::{ArtistsModel, SongsModel};
use crate::screens::Screen;
use crate::ArtistRow;
use nk_app::state::LoadState;
use nk_core::api::artists::{self as api, ArtistInfo};
use nk_core::artists::{group, Artist};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use slint::{Image, ModelRc};
use std::rc::Rc;

#[derive(Default)]
pub struct ArtistsState {
    songs: Vec<Song>,
    list: Vec<Artist>,
    built: bool,
    /// `Some` once the bios request finished (empty on failure).
    bios: Option<Vec<ArtistInfo>>,
    bios_loading: bool,
    selected: Option<usize>,
    list_model: Option<Rc<ArtistsModel>>,
    songs_model: Option<Rc<SongsModel>>,
    list_gen: u64,
    sel_gen: u64,
}

fn count_label(n: usize) -> String {
    format!("{n} {}", if n == 1 { "cover" } else { "covers" })
}

impl App {
    pub(crate) fn artists_enter(&mut self) {
        if !self.artists.bios_loading && self.artists.bios.is_none() {
            self.artists.bios_loading = true;
            let client = self.client.clone();
            std::thread::spawn(move || {
                let bios = api::fetch(&client).unwrap_or_default();
                post(move |app| app.on_bios(bios));
            });
        }
        if self.artists.built {
            self.show_artists();
        } else {
            self.build_artists();
        }
    }

    pub(crate) fn artists_leave(&mut self) {
        if let Some(m) = &self.artists.list_model {
            m.clear_covers();
        }
        if let Some(m) = &self.artists.songs_model {
            m.clear_covers();
        }
        self.artists.list_model = None;
        self.artists.songs_model = None;
        self.artists.list_gen += 1;
        self.artists.sel_gen += 1;
        if let Some(w) = self.ui() {
            w.set_artists(ModelRc::default());
            w.set_artist_songs(ModelRc::default());
            w.set_artist_image(Image::default());
        }
    }

    pub(crate) fn artists_catalog_changed(&mut self) {
        self.artists.built = false;
        if self.screen == Screen::Artists {
            self.build_artists();
        }
    }

    fn on_bios(&mut self, bios: Vec<ArtistInfo>) {
        self.artists.bios_loading = false;
        self.artists.bios = Some(bios);
        self.artists_catalog_changed();
    }

    /// Re-groups from the catalog (+ bios if loaded), keeping the selection by name.
    fn build_artists(&mut self) {
        let LoadState::Ready(c) = &self.state.catalog else { return };
        let keep = self.artists.selected.and_then(|i| self.artists.list.get(i)).map(|a| a.name.clone());
        let all = c.all_songs();
        let bios = self.artists.bios.as_deref().unwrap_or(&[]);
        self.artists.list = group(&all, bios);
        self.artists.songs = all.into_iter().cloned().collect();
        self.artists.built = true;
        let found = keep.and_then(|n| self.artists.list.iter().position(|a| a.name == n));
        self.artists.selected = (!self.artists.list.is_empty()).then_some(found.unwrap_or(0));
        self.show_artists();
    }

    /// Hands the list and the selected artist to the window.
    fn show_artists(&mut self) {
        self.bump_images();
        let list = &self.artists.list;
        let with_bio = list.iter().filter(|a| !a.summary.is_empty()).count();
        let summary = format!("{} artists · {with_bio} with biographies", list.len());
        let rows = list
            .iter()
            .map(|a| ArtistRow {
                name: a.name.as_str().into(),
                count: count_label(a.songs.len()).into(),
                image: Image::default(),
            })
            .collect();
        let urls = list.iter().map(|a| a.image_url.clone()).collect();
        self.artists.list_gen += 1;
        let gen = self.artists.list_gen;
        let model = Rc::new(ArtistsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_artist_image(gen, i, rgba))),
        ));
        self.artists.list_model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_artists_summary(summary.into());
            w.set_artists(ModelRc::from(model));
            w.set_artists_ready(true);
        }
        if let Some(i) = self.artists.selected {
            self.select_artist(i);
        }
    }

    fn on_artist_image(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.artists.list_gen {
            if let Some(m) = &self.artists.list_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn select_artist(&mut self, index: usize) {
        let Some(a) = self.artists.list.get(index) else { return };
        self.artists.sel_gen += 1;
        let gen = self.artists.sel_gen;
        let songs = &self.artists.songs;
        let rows = a.songs.iter().map(|&i| song_row(&songs[i])).collect();
        let urls = a.songs.iter().map(|&i| songs[i].cover_url.clone()).collect();
        let (name, count, bio, image_url) =
            (a.name.clone(), count_label(a.songs.len()), a.summary.clone(), a.image_url.clone());
        self.artists.selected = Some(index);
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_artist_song_cover(gen, i, rgba))),
        ));
        self.artists.songs_model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_artist_selected(index as i32);
            w.set_artist_name(name.into());
            w.set_artist_count(count.into());
            w.set_artist_bio(bio.into());
            w.set_artist_image(Image::default());
            w.set_artist_songs(ModelRc::from(model));
        }
        if let Some(url) = image_url {
            let width = ThumbSize::Hero.decode_width(self.scale);
            self.loader.request(url, width, self.image_gen.get(), move |rgba| {
                post(move |app| app.on_artist_hero(gen, rgba))
            });
        }
    }

    fn on_artist_hero(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.artists.sel_gen {
            if let Some(w) = self.ui() {
                w.set_artist_image(to_slint(&rgba));
            }
        }
    }

    fn on_artist_song_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.artists.sel_gen {
            if let Some(m) = &self.artists.songs_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn play_artist(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.play_artist(row));
            return;
        }
        let Some(a) = self.artists.selected.and_then(|i| self.artists.list.get(i)) else { return };
        let list: Vec<Song> = a.songs.iter().map(|&i| self.artists.songs[i].clone()).collect();
        if let Some(url) = self.state.play_list(list, row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }
}

impl App {
    /// Row `row` of the selected artist's songs (for Play next / Add to queue).
    pub(crate) fn artist_song_at(&self, row: usize) -> Option<Song> {
        let a = self.artists.list.get(self.artists.selected?)?;
        self.artists.songs.get(*a.songs.get(row)?).cloned()
    }
}
