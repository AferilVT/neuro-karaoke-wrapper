//! What the Library and Explore playlist pages share: playing the visible songs in order, from
//! the last one back, or shuffled.
use crate::app::App;
use nk_app::playlist_view::order;
use nk_core::models::Song;

impl App {
    /// Plays `songs` from row `start`.
    pub(crate) fn play_songs_from(&mut self, songs: Vec<Song>, start: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.play_songs_from(songs, start));
            return;
        }
        if let Some(url) = self.state.play_list(songs, start) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }

    /// Play / Play from first / Play from last: in that order, shuffle off.
    pub(crate) fn play_songs_ordered(&mut self, songs: Vec<Song>, from_last: bool) {
        let Some(rows) = order(songs.len(), from_last) else { return };
        let list: Vec<Song> = rows.into_iter().map(|i| songs[i].clone()).collect();
        self.set_shuffle(false);
        self.play_songs_from(list, 0);
    }

    /// Shuffle play: shuffle on, starting at a random song.
    pub(crate) fn shuffle_play_songs(&mut self, songs: Vec<Song>) {
        if songs.is_empty() {
            return;
        }
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let start = nanos as usize % songs.len();
        self.set_shuffle(true);
        self.play_songs_from(songs, start);
    }
}
