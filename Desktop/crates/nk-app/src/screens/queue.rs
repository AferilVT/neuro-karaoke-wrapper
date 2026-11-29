//! Queue drawer (over every screen) and the song rows' Play next / Add to queue.
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::Screen;
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use slint::ModelRc;
use std::rc::Rc;

/// The drawer's rows while it's open; dropped (with their covers) when it closes.
#[derive(Default)]
pub struct QueuePanel {
    open: bool,
    /// Queue item index for each "Up next" row.
    rows: Vec<usize>,
    model: Option<Rc<SongsModel>>,
    gen: u64,
}

impl App {
    pub fn queue_toggle(&mut self) {
        let open = !self.queue_panel.open;
        if open && self.chat.open {
            self.chat_close();
        }
        self.queue_panel.open = open;
        if open {
            self.queue_refresh();
        } else {
            if let Some(m) = &self.queue_panel.model {
                m.clear_covers();
            }
            self.queue_panel.model = None;
            self.queue_panel.rows.clear();
            self.queue_panel.gen += 1;
            if let Some(w) = self.ui() {
                w.set_queue_upcoming(ModelRc::default());
            }
        }
        if let Some(w) = self.ui() {
            w.set_queue_open(open);
        }
    }

    /// Rebuilds the "Up next" rows if the drawer is open (song changed, queue edited, shuffle).
    pub(crate) fn queue_refresh(&mut self) {
        if !self.queue_panel.open {
            return;
        }
        let q = &self.state.queue;
        let rows = self.state.queue_rows();
        let items = q.items();
        let songs = rows.iter().map(|&i| song_row(&items[i])).collect();
        let urls = rows.iter().map(|&i| items[i].cover_url.clone()).collect();
        self.queue_panel.rows = rows;
        self.queue_panel.gen += 1;
        let gen = self.queue_panel.gen;
        let model = Rc::new(SongsModel::new(
            songs,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_queue_cover(gen, i, rgba))),
        ));
        self.queue_panel.model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_queue_upcoming(ModelRc::from(model));
        }
    }

    fn on_queue_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.queue_panel.gen {
            if let Some(m) = &self.queue_panel.model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn queue_play(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.queue_play(row));
            return;
        }
        let Some(&i) = self.queue_panel.rows.get(row) else { return };
        if let Some(url) = self.state.play_queued(i) {
            self.start_from_row(url);
        }
    }

    /// `from`/`to` are drawer rows; on the radio row 0 is the paused queue song, which stays put.
    pub fn queue_move(&mut self, from: usize, to: usize) {
        let skip = self.queue_panel.rows.len() - self.state.queue.upcoming().len();
        let (Some(from), Some(to)) = (from.checked_sub(skip), to.checked_sub(skip)) else { return };
        if self.state.queue.move_upcoming(from, to) {
            self.queue_refresh();
        }
    }

    pub fn queue_remove(&mut self, row: usize) {
        let Some(&i) = self.queue_panel.rows.get(row) else { return };
        if self.state.queue.remove(i) {
            self.queue_refresh();
        }
    }

    pub fn queue_clear(&mut self) {
        self.state.queue.clear_upcoming();
        self.queue_refresh();
    }

    /// A song row's Play next (`next`) or Add to queue. Starts it if nothing is loaded.
    pub fn list_enqueue(&mut self, list: i32, row: usize, next: bool) {
        let song = if self.screen == Screen::SongInfo { self.song_info_song_at(list, row) } else { self.visible_song(list, row) };
        let Some(song) = song else { return };
        self.enqueue_song(song, next);
    }

    /// Play next (`next`) or Add to queue for one song. Starts it if nothing is loaded.
    pub(crate) fn enqueue_song(&mut self, song: Song, next: bool) {
        let title = song.title.clone();
        if let Some(url) = self.state.enqueue(song, next, self.has_track) {
            self.start(url);
        } else {
            let what = if next { "Playing next" } else { "Added to queue" };
            self.show_notice(&format!("{what}: {title}"));
        }
        self.queue_refresh();
    }

    /// The song at `row` of song list `list` on screen (only Home has more than one).
    pub(crate) fn visible_song(&self, list: i32, row: usize) -> Option<Song> {
        match self.screen {
            Screen::Home => self.home_song_at(list, row),
            Screen::Setlists => self.setlist_song_at(row),
            Screen::Search => self.search_song_at(row),
            Screen::Artists => self.artist_song_at(row),
            Screen::Explore => self.explore_song_at(row),
            Screen::Library => self.library_song_at(row),
            Screen::Soundbites => self.soundbite_song_at(row),
            Screen::SongInfo => self.song_info_song_at(list, row),
            Screen::Radio | Screen::Listen | Screen::Quotes | Screen::Videos | Screen::Stats | Screen::Quiz | Screen::NowPlaying
            | Screen::Settings | Screen::Profile => None,
        }
    }
}
