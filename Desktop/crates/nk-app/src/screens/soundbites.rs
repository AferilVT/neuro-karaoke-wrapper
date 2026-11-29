//! Soundbites (the website's /soundbites): a paged server list filtered by tag and search.
//! A click plays the loaded soundbites from that row through the normal player.
use crate::app::{post, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::SongRow;
use nk_app::state::{plays_label, ListUi, PagedList};
use nk_core::api::media::{self, Page, Soundbite};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use nk_core::NkError;
use slint::{Image, ModelRc};
use std::rc::Rc;

/// Chip order on screen (0 is All).
const TAGS: [Option<&str>; 5] = [None, Some("Neuro"), Some("Evil"), Some("Vedal"), Some("Other")];

#[derive(Default)]
pub struct SoundbitesState {
    list: PagedList<Soundbite>,
    /// The loaded soundbites as songs (for playing and the queue).
    songs: Vec<Song>,
    tag: usize,
    query: String,
    started: bool,
    model: Option<Rc<SongsModel>>,
}

fn row(s: &Soundbite) -> SongRow {
    let mut meta = vec![media::soundbite_tag_label(s.tag).to_owned()];
    if !s.uploaded_by.is_empty() {
        meta.push(format!("by {}", s.uploaded_by));
    }
    meta.push(plays_label(s.play_count));
    let duration = media::duration_label(s.duration_s);
    SongRow {
        title: s.title.as_str().into(),
        artist: meta.join(" · ").into(),
        duration: if duration.is_empty() { "–".into() } else { duration.into() },
        cover: Image::default(),
        playing: false,
    }
}

impl App {
    pub(crate) fn soundbites_enter(&mut self) {
        if !self.soundbites.started {
            self.soundbites.started = true;
            self.soundbites_reset();
            return;
        }
        if let Some(w) = self.ui() {
            w.set_sb_rows(self.soundbites.model.clone().map(ModelRc::from).unwrap_or_default());
        }
        self.soundbites_mark_playing();
    }

    pub(crate) fn soundbites_leave(&mut self) {
        if let Some(m) = &self.soundbites.model {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_sb_rows(ModelRc::default());
        }
    }

    pub fn soundbites_search(&mut self, query: &str) {
        self.soundbites.query = query.trim().to_owned();
        self.soundbites_reset();
    }

    pub fn soundbites_set_tag(&mut self, index: i32) {
        self.soundbites.tag = (index.max(0) as usize).min(TAGS.len() - 1);
        self.soundbites_reset();
    }

    /// New filter or search (or Retry): back to page 1.
    pub fn soundbites_reset(&mut self) {
        let gen = self.soundbites.list.reset();
        self.bump_images();
        self.soundbites.songs.clear();
        let model = Rc::new(SongsModel::new(
            Vec::new(),
            Vec::new(),
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_soundbite_cover(gen, i, rgba))),
        ));
        self.soundbites.model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_sb_tag(self.soundbites.tag as i32);
            w.set_sb_load_state(ListUi::Loading as i32);
            w.set_sb_can_load_more(false);
            w.set_sb_summary("".into());
            w.set_sb_rows(ModelRc::from(model));
        }
        self.soundbites_fetch(gen, 1);
    }

    pub fn soundbites_load_more(&mut self) {
        if let Some((gen, page)) = self.soundbites.list.begin_more() {
            if let Some(w) = self.ui() {
                w.set_sb_loading_more(true);
            }
            self.soundbites_fetch(gen, page);
        }
    }

    fn soundbites_fetch(&self, gen: u64, page: usize) {
        let client = self.client.clone();
        let (tag, query) = (TAGS[self.soundbites.tag], self.soundbites.query.clone());
        std::thread::spawn(move || {
            let result = media::fetch_soundbites(&client, page, tag, &query);
            post(move |app| app.on_soundbites_page(gen, result));
        });
    }

    fn on_soundbites_page(&mut self, gen: u64, page: Result<Page<Soundbite>, NkError>) {
        let list = &mut self.soundbites.list;
        let Some(start) = list.on_page(gen, page) else {
            if gen == list.generation {
                self.soundbites_render_state();
            }
            return;
        };
        let new = &self.soundbites.list.items[start..];
        self.soundbites.songs.extend(new.iter().map(Soundbite::to_song));
        if let Some(m) = &self.soundbites.model {
            m.append(new.iter().map(row).collect(), new.iter().map(|s| s.image_url.clone()).collect());
        }
        self.soundbites_render_state();
        self.soundbites_mark_playing();
    }

    fn soundbites_render_state(&mut self) {
        let v = self.soundbites.list.view("soundbites");
        if let Some(w) = self.ui() {
            w.set_sb_load_state(v.ui as i32);
            w.set_sb_message(v.message.into());
            w.set_sb_loading_more(false);
            w.set_sb_can_load_more(v.can_load_more);
            w.set_sb_summary(v.summary.into());
        }
        if let Some(e) = v.more_failed {
            self.show_notice(&format!("Couldn't load more: {e}"));
        }
    }

    fn on_soundbite_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.soundbites.list.generation {
            if let Some(m) = &self.soundbites.model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn soundbites_play(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.soundbites_play(row));
            return;
        }
        if let Some(url) = self.state.play_list(self.soundbites.songs.clone(), row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }

    /// Highlights the playing soundbite (by audio URL, like the setlist marker).
    pub(crate) fn soundbites_mark_playing(&self) {
        let Some(m) = &self.soundbites.model else { return };
        let current = (!self.state.is_external()).then(|| self.state.queue.current()).flatten();
        m.set_playing(nk_app::state::playing_row(&self.soundbites.songs, current));
    }

    pub(crate) fn soundbite_song_at(&self, row: usize) -> Option<Song> {
        self.soundbites.songs.get(row).cloned()
    }
}
