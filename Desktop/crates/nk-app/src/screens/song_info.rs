//! Song info screen: one song's credits, setlist, bio, tags and similar songs. Opened from the song
//! menu; Back returns to the screen it was opened from.
use crate::app::{format_duration, post, song_row, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::Screen;
use nk_app::state::LoadState;
use nk_core::api::song_info::{self, SongDetail};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::Song;
use nk_core::NkError;
use slint::{Image, ModelRc};
use std::rc::Rc;

pub struct SongInfoState {
    /// The song the page is about (what Play and the header menu act on).
    pub(crate) song: Option<Song>,
    detail: Option<SongDetail>,
    back_to: Screen,
    gen: u64,
    similar_model: Option<Rc<SongsModel>>,
}

impl Default for SongInfoState {
    fn default() -> Self {
        Self { song: None, detail: None, back_to: Screen::Home, gen: 0, similar_model: None }
    }
}

fn plays(n: u64) -> String {
    match n {
        1 => "1 play".to_owned(),
        n => format!("{n} plays"),
    }
}

/// "Cover by Neuro · Original by Tokyo Manaka" (either part may be missing).
pub fn credit_line(cover: &str, original: &str) -> String {
    let parts: Vec<String> = [("Cover by", cover), ("Original by", original)]
        .iter()
        .filter(|(_, who)| !who.trim().is_empty())
        .map(|(label, who)| format!("{label} {}", who.trim()))
        .collect();
    parts.join(" · ")
}

impl App {
    /// Resolves a song to one with a `server_id` (falling back to a catalog credit match, e.g. for radio).
    pub(crate) fn resolve_song_for_info(&self, song: &Song) -> Option<Song> {
        if song.server_id.is_some() {
            return Some(song.clone());
        }
        let LoadState::Ready(c) = &self.state.catalog else { return None };
        c.song_by_credits(&song.title, &song.artist, &song.cover_artists)
            .filter(|s| s.server_id.is_some())
            .cloned()
    }

    /// Player bar title clicked: open the Song Info page for the currently playing song.
    pub fn open_current_song_info(&mut self) {
        let current = if self.state.is_room() {
            self.listen_current_song()
        } else if self.state.is_radio() {
            Some(self.radio_song())
        } else if self.has_track || self.state.queue.current().is_some() {
            self.state.queue.current().cloned()
        } else {
            None
        };
        if let Some(song) = current.and_then(|s| self.resolve_song_for_info(&s)) {
            self.song_info_open(song);
        }
    }

    pub(crate) fn song_info_open(&mut self, song: Song) {
        let Some(id) = song.server_id.clone() else { return };
        if self.screen != Screen::SongInfo {
            self.song_info.back_to = self.screen;
        }
        self.song_info.gen += 1;
        let gen = self.song_info.gen;
        self.song_info.song = Some(song.clone());
        self.song_info.detail = None;
        self.song_info.similar_model = None;
        if let Some(w) = self.ui() {
            w.set_si_state(0);
            w.set_si_title(song.title.as_str().into());
            w.set_si_cover(Image::default());
            w.set_si_similar(ModelRc::default());
        }
        if self.screen == Screen::SongInfo {
            self.bump_images();
        } else {
            self.navigate(Screen::SongInfo);
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = song_info::fetch_song_detail(&client, &id);
            post(move |app| app.on_song_info(gen, result));
        });
    }

    fn on_song_info(&mut self, gen: u64, result: Result<SongDetail, NkError>) {
        if gen != self.song_info.gen || self.screen != Screen::SongInfo {
            return;
        }
        let Some(w) = self.ui() else { return };
        let d = match result {
            Ok(d) => d,
            Err(e) => {
                w.set_si_message(format!("Couldn't load this song: {e}").into());
                w.set_si_state(2);
                return;
            }
        };
        let s = &d.song;
        w.set_si_title(s.title.as_str().into());
        w.set_si_credit(credit_line(&s.cover_artists, &s.artist).into());
        w.set_si_setlist(d.setlist.clone().unwrap_or_default().into());
        let mut meta = vec![format_duration(s.duration_ms)];
        if d.play_count > 0 {
            meta.push(plays(d.play_count));
        }
        w.set_si_meta(meta.join(" · ").into());
        w.set_si_bio(d.bio.as_str().into());
        w.set_si_genres(d.genres.join(" · ").into());
        w.set_si_moods(d.moods.join(" · ").into());
        w.set_si_themes(d.themes.join(" · ").into());
        let model = Rc::new(SongsModel::new(
            d.similar.iter().map(song_row).collect(),
            d.similar.iter().map(|s| s.cover_url.clone()).collect(),
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_song_info_similar_cover(gen, i, rgba))),
        ));
        w.set_si_similar(ModelRc::from(model.clone()));
        w.set_si_state(1);
        if let Some(url) = s.cover_url.clone() {
            let width = ThumbSize::Card.decode_width(self.scale);
            self.loader.request(url, width, self.image_gen.get(), move |rgba| {
                post(move |app| app.on_song_info_cover(gen, rgba))
            });
        }
        // The detail's song has the full credits; keep it for Play and the header menu.
        self.song_info.song = Some(d.song.clone());
        self.song_info.similar_model = Some(model);
        self.song_info.detail = Some(d);
    }

    fn on_song_info_cover(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.song_info.gen && self.screen == Screen::SongInfo {
            if let Some(w) = self.ui() {
                w.set_si_cover(to_slint(&rgba));
            }
        }
    }

    fn on_song_info_similar_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.song_info.gen {
            if let Some(m) = &self.song_info.similar_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub(crate) fn song_info_leave(&mut self) {
        if let Some(m) = &self.song_info.similar_model {
            m.clear_covers();
        }
        self.song_info.similar_model = None;
        self.song_info.detail = None;
        self.song_info.gen += 1; // drops a fetch still in flight
        if let Some(w) = self.ui() {
            w.set_si_similar(ModelRc::default());
            w.set_si_cover(Image::default());
        }
    }

    pub fn song_info_back(&mut self) {
        let to = self.song_info.back_to;
        self.navigate(if to == Screen::SongInfo { Screen::Home } else { to });
    }

    /// Plays the page's song on its own: the queue is replaced by just this song.
    pub fn song_info_play(&mut self) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.song_info_play());
            return;
        }
        let Some(song) = self.song_info.song.clone() else { return };
        if let Some(url) = self.state.play_list(vec![song], 0) {
            self.queued_setlist = None;
            self.start(url);
        }
    }

    pub fn song_info_play_similar(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.song_info_play_similar(row));
            return;
        }
        let Some(d) = &self.song_info.detail else { return };
        if let Some(url) = self.state.play_list(d.similar.clone(), row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }

    /// Row `row` of a list on the page (1: similar songs); list -2 is the page's own song.
    pub(crate) fn song_info_song_at(&self, list: i32, row: usize) -> Option<Song> {
        match list {
            -2 => self.song_info.song.clone(),
            _ => self.song_info.detail.as_ref()?.similar.get(row).cloned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::credit_line;

    #[test]
    fn credit_line_skips_missing_parts() {
        assert_eq!(credit_line("Neuro", "Muse"), "Cover by Neuro · Original by Muse");
        assert_eq!(credit_line("", "Muse"), "Original by Muse");
        assert_eq!(credit_line(" ", ""), "");
    }
}
