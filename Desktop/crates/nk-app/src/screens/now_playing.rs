//! Now Playing: large cover, song details and synced lyrics. Lyrics are fetched only while the
//! screen is shown; results for a song the user has moved past are dropped (`LyricsState`).
use crate::app::{artist_line, post, App};
use crate::images::to_slint;
use crate::screens::Screen;
use nk_app::state::{lyric_display, LyricsState, LyricsStatus};
use nk_core::images::{blur_backdrop, Rgba, ThumbSize};
use nk_core::lyrics::{self, LyricsSource};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::rc::Rc;

#[derive(Default)]
pub struct NowPlayingState {
    lyrics: LyricsState,
    /// Audio URL of the song the held lyrics belong to.
    lyrics_for: Option<String>,
    cover_gen: u64,
}

impl App {
    /// Player bar fullscreen button clicked.
    pub fn open_now_playing(&mut self) {
        if self.screen == Screen::NowPlaying {
            self.now_playing_toggle_fullscreen();
            return;
        }
        if self.state.is_radio() {
            self.navigate(Screen::Radio);
            return;
        }
        if self.state.is_room() {
            self.listen.viewing_room = true;
            self.navigate(Screen::Listen);
            self.listen_render();
            return;
        }
        if self.has_track || self.state.queue.current().is_some() {
            self.navigate(Screen::NowPlaying);
        }
    }

    pub(crate) fn now_playing_enter(&mut self) {
        self.now_playing_show_song();
        self.viz_start();
    }

    pub(crate) fn now_playing_leave(&mut self) {
        self.viz_stop();
        self.set_np_fullscreen(false);
        self.now_playing.cover_gen += 1;
        if let Some(w) = self.ui() {
            w.set_np_cover(Image::default());
            w.set_np_backdrop(Image::default());
        }
    }

    /// A new song started; refresh the screen if it is showing.
    pub(crate) fn now_playing_song_changed(&mut self) {
        if self.screen == Screen::NowPlaying {
            self.now_playing_show_song();
        }
    }

    fn now_playing_show_song(&mut self) {
        let Some(song) = self.state.queue.current().cloned() else { return };
        let Some(w) = self.ui() else { return };
        w.set_np_title(song.title.as_str().into());
        w.set_np_artist(artist_line(&song).into());
        w.set_np_credit(song.art_credit.clone().unwrap_or_default().into());
        // Hero cover, dropped again when the screen is left.
        self.now_playing.cover_gen += 1;
        w.set_np_cover(Image::default());
        w.set_np_backdrop(Image::default());
        if let Some(url) = song.cover_url.clone() {
            let gen = self.now_playing.cover_gen;
            let width = ThumbSize::Hero.decode_width(self.scale);
            self.loader.request(url, width, self.image_gen.get(), move |rgba| {
                // On the image worker: blurring here keeps the UI thread free.
                let backdrop = blur_backdrop(&rgba);
                post(move |app| app.on_np_cover(gen, rgba, backdrop))
            });
        }
        if self.now_playing.lyrics_for.as_deref() != Some(song.audio_url.as_str()) {
            self.now_playing.lyrics_for = Some(song.audio_url.clone());
            let gen = self.now_playing.lyrics.request();
            let client = self.client.clone();
            std::thread::spawn(move || {
                let result = lyrics::fetch(&client, &song);
                post(move |app| app.on_lyrics(gen, result));
            });
        }
        self.now_playing_render_lyrics();
        self.now_playing_settle();
    }

    fn on_np_cover(&mut self, gen: u64, rgba: Rgba, backdrop: Rgba) {
        if gen == self.now_playing.cover_gen && self.screen == Screen::NowPlaying {
            if let Some(w) = self.ui() {
                w.set_np_cover(to_slint(&rgba));
                w.set_np_backdrop(to_slint(&backdrop));
            }
        }
    }

    fn on_lyrics(&mut self, gen: u64, result: Result<Option<lyrics::Lyrics>, nk_core::NkError>) {
        if !self.now_playing.lyrics.on_result(gen, result) {
            return;
        }
        if self.screen == Screen::NowPlaying {
            self.now_playing_render_lyrics();
            self.now_playing_settle();
        }
    }

    fn now_playing_render_lyrics(&self) {
        let Some(w) = self.ui() else { return };
        let st = &self.now_playing.lyrics;
        let (status, message) = match st.status {
            LyricsStatus::Idle | LyricsStatus::Loading => (0, ""),
            LyricsStatus::Ready => (1, ""),
            LyricsStatus::None => (2, "No lyrics for this song."),
            LyricsStatus::Failed => (2, "Couldn't load lyrics."),
        };
        let lines: Vec<SharedString> =
            st.lyrics.iter().flat_map(|l| l.lines.iter().map(|line| SharedString::from(lyric_display(&line.text)))).collect();
        let lrclib = st.lyrics.as_ref().is_some_and(|l| l.source == LyricsSource::Lrclib);
        w.set_np_lines(ModelRc::from(Rc::new(VecModel::from(lines))));
        w.set_np_synced(st.lyrics.as_ref().is_some_and(|l| l.synced));
        w.set_np_active(st.active.map_or(-1, |a| a as i32));
        w.set_np_status(status);
        w.set_np_message(message.into());
        w.set_np_source_credit(if lrclib { "Lyrics from LRCLIB" } else { "" }.into());
    }

    /// The lyric rows were just (re)created. A row created already active never runs its
    /// `changed is-active` handler, so nothing would scroll it into the centre: clear the
    /// highlight now and set it once the rows exist (after the next frame).
    fn now_playing_settle(&mut self) {
        self.now_playing.lyrics.on_position(self.position_ms.max(0) as u64);
        if let Some(w) = self.ui() {
            w.set_np_active(-1);
        }
        if self.now_playing.lyrics.active.is_some() {
            slint::Timer::single_shot(std::time::Duration::from_millis(16), || {
                post(|app| app.now_playing_apply_active())
            });
        }
    }

    fn now_playing_apply_active(&self) {
        if self.screen != Screen::NowPlaying {
            return;
        }
        if let Some(w) = self.ui() {
            w.set_np_active(self.now_playing.lyrics.active.map_or(-1, |a| a as i32));
        }
    }

    /// The Fullscreen / Exit button or Esc.
    pub fn now_playing_toggle_fullscreen(&mut self) {
        let on = self.ui().is_some_and(|w| !w.get_np_fullscreen());
        self.set_np_fullscreen(on);
    }

    /// Fills the screen with Now Playing (sidebar and player bar hidden), or restores the window.
    fn set_np_fullscreen(&self, on: bool) {
        let Some(w) = self.ui() else { return };
        if w.get_np_fullscreen() == on {
            return;
        }
        w.set_np_fullscreen(on);
        w.window().set_fullscreen(on);
    }

    /// A lyric line was clicked: jump there (synced lyrics only).
    pub fn now_playing_seek_line(&mut self, index: i32) {
        let Ok(index) = usize::try_from(index) else { return };
        if let Some(ms) = self.now_playing.lyrics.seek_target(index) {
            self.seek(ms.min(i32::MAX as u64) as i32);
        }
    }

    /// Playback position while the screen is shown: move the highlight when the line changes.
    pub(crate) fn now_playing_position(&mut self, ms: u64) {
        if self.screen != Screen::NowPlaying {
            return;
        }
        if let Some(active) = self.now_playing.lyrics.on_position(ms) {
            if let Some(w) = self.ui() {
                w.set_np_active(active.map_or(-1, |a| a as i32));
            }
        }
    }
}
