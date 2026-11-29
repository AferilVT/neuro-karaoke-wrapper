#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Singer {
    #[default]
    Neuro,
    Evil,
    Duet,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Song {
    /// The server's own id. The ONLY id ever sent to the API (lyrics, favourites, playlists).
    /// `None` for radio and legacy songs.
    pub server_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub cover_artists: String,
    pub cover_url: Option<String>,
    pub audio_url: String,
    pub duration_ms: u64,
    pub singer: Singer,
    pub art_credit: Option<String>,
}

impl Song {
    /// A clip from the Soundbites page (its audio lives under `/soundbites/`): no lyrics.
    pub fn is_soundbite(&self) -> bool {
        self.audio_url.contains("/soundbites/")
    }

    /// Playback key: the audio URL. Never send this to the API.
    pub fn key(&self) -> &str {
        &self.audio_url
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub description: String,
    pub cover_url: Option<String>,
    /// Cover collage tiles (`mosaicMedia`); setlists usually have no `media` but do have these.
    pub mosaic_urls: Vec<String>,
    pub songs: Vec<Song>,
    pub song_count: u32,
    pub play_count: u32,
    pub set_list_date: Option<String>,
    /// Listed on the site for everyone (own playlists can be private).
    pub is_public: bool,
}

impl Playlist {
    /// The playlist's own cover, else the first mosaic tile.
    pub fn display_cover(&self) -> Option<&str> {
        self.cover_url.as_deref().or(self.mosaic_urls.first().map(String::as_str))
    }
}
