//! Play counts: `PUT /api/songs/playCount/{id}` once a song has played 30 seconds, signed in
//! (bearer token) or as a guest (`X-Guest-Id`), as the Android app does. The server's play
//! counts and listening rewards come from these reports.
use crate::api::bandle::Who;
use crate::api::http::Client;
use crate::urls::encode_component;
use crate::{endpoints, NkError};

/// A play counts once its position reaches this.
pub const COUNT_AFTER_MS: u64 = 30_000;

pub fn play_count_url(song_id: &str) -> String {
    format!("{}/api/songs/playCount/{}", endpoints::api(), encode_component(song_id))
}

pub fn report_play(client: &Client, song_id: &str, who: &Who) -> Result<(), NkError> {
    client.put_empty_with(&play_count_url(song_id), &who.headers())
}

/// Decides when the current play is reported: once per play (the player's play id), so
/// seeking doesn't count it twice and playing the same song again does count.
#[derive(Debug, Default)]
pub struct PlayCounter {
    counted: Option<u64>,
}

impl PlayCounter {
    /// True the first time play `play_id` is at `position_ms` ≥ 30 s.
    pub fn due(&mut self, play_id: u64, position_ms: u64) -> bool {
        if position_ms < COUNT_AFTER_MS || self.counted == Some(play_id) {
            return false;
        }
        self.counted = Some(play_id);
        true
    }
}
