//! UI-free app state: catalog loading, the play queue and routing engine events.
//! Kept pure so it can be tested without Slint or an audio device.
use nk_audio::engine::PlayerEvent;
use nk_audio::queue::{Queue, RepeatMode};
use nk_core::catalog::Catalog;
use nk_core::api::explore::{Sort, PAGE_SIZE};
use nk_core::models::{Playlist, Song};
use nk_core::NkError;

#[derive(Debug, Clone, Default)]
pub enum LoadState<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

/// Where a catalog result came from: the disk cache at startup, or the network refresh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSource {
    Cache,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Event was for a stale load, or needs no UI change.
    None,
    /// Load this URL next (`None` = queue finished, stop).
    Advance(Option<String>),
    /// Refresh the player UI from the event.
    Update,
    /// Radio stream dropped: load it again after this delay.
    Reconnect(std::time::Duration),
}

/// Waits between radio reconnect attempts; after the last one the radio stops.
pub const RECONNECT_DELAYS: [u64; 5] = [1, 2, 4, 8, 15];

/// A crossfade starts this much before `duration - fade`: played audio lags decoding by the
/// device buffer (~0.5 s) plus the next track's open, and the old track must still have a full
/// fade's worth of audio left when the new one arrives.
pub const CROSSFADE_LEAD_MS: u64 = 1_000;
/// Playback (ms since connecting) after which a radio connection counts as stable again.
pub const RADIO_STABLE_MS: u64 = 5_000;

/// Pausing live radio stops the stream, so play resumes at the live point instead of minutes
/// behind on a buffered connection.
pub const fn radio_pause_stops() -> bool {
    true
}

pub fn listeners_label(n: u32) -> String {
    if n == 1 { "1 listener".to_owned() } else { format!("{n} listeners") }
}

/// Ticketed now-playing polls: only the newest request's result is applied.
#[derive(Debug, Default)]
pub struct RadioPoll {
    ticket: u64,
    in_flight: bool,
    pub last: Option<nk_core::api::radio::RadioState>,
    pub error: Option<String>,
}

impl RadioPoll {
    /// A poll the user asked for (screen shown, Retry): supersedes one in flight.
    pub fn begin(&mut self) -> u64 {
        self.ticket += 1;
        self.in_flight = true;
        self.ticket
    }

    /// A timer tick: skipped while a request is still out, so a link slower than the poll
    /// interval still gets its results applied.
    pub fn begin_if_idle(&mut self) -> Option<u64> {
        (!self.in_flight).then(|| self.begin())
    }

    /// Whether the result was applied. A failure keeps the last good state.
    pub fn on_result(&mut self, ticket: u64, result: Result<nk_core::api::radio::RadioState, NkError>) -> bool {
        if ticket != self.ticket {
            return false;
        }
        self.in_flight = false;
        match result {
            Ok(state) => {
                self.last = Some(state);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("Radio unavailable: {e}")),
        }
        true
    }
}

pub struct AppState {
    pub catalog: LoadState<Catalog>,
    pub queue: Queue<Song>,
    /// Load id of the track the engine is (or should be) playing.
    pub current_id: u64,
    /// Tracks that failed in a row; once every queued track has failed we stop instead of
    /// cycling forever under repeat-all (e.g. network lost after the catalog loaded).
    consecutive_errors: usize,
    /// Live radio is the source (the queue is kept for later but not advanced).
    radio: bool,
    /// Listen Along room is the source (the queue is kept for later but not advanced).
    room: bool,
    /// Reconnect attempts since the stream last played.
    radio_attempts: usize,
    radio_gave_up: bool,
    /// Load id a crossfade was already started from (once per track).
    crossfaded_from: u64,
}

impl Default for AppState {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self { catalog: LoadState::Loading, queue: Queue::new(seed), current_id: 0, consecutive_errors: 0, radio: false, room: false, radio_attempts: 0, radio_gave_up: false, crossfaded_from: 0 }
    }
}

impl AppState {
    /// Returns whether the UI must rebuild. A failed network refresh after the cache already
    /// loaded keeps the cached catalog (offline start) and changes nothing.
    pub fn on_catalog(&mut self, result: Result<Catalog, NkError>, source: CatalogSource) -> bool {
        match result {
            Ok(c) => {
                let unchanged = source == CatalogSource::Network
                    && matches!(&self.catalog, LoadState::Ready(old) if old.same_content(&c));
                self.catalog = LoadState::Ready(c);
                if unchanged {
                    return false;
                }
            }
            Err(_) if source == CatalogSource::Network && matches!(self.catalog, LoadState::Ready(_)) => return false,
            Err(e) => self.catalog = LoadState::Failed(e.to_string()),
        }
        true
    }

    pub fn retry(&mut self) {
        self.catalog = LoadState::Loading;
    }

    /// Queue the whole setlist starting at `song`; returns the URL to load.
    pub fn play_setlist(&mut self, setlist: usize, song: usize) -> Option<String> {
        let LoadState::Ready(c) = &self.catalog else { return None };
        let songs = c.setlists.get(setlist)?.songs.clone();
        self.play_list(songs, song)
    }

    /// Queue `songs` (a setlist, search results, an artist's songs…) starting at `start`.
    pub fn play_list(&mut self, songs: Vec<Song>, start: usize) -> Option<String> {
        if start >= songs.len() {
            return None;
        }
        self.queue.set_items(songs, start);
        self.consecutive_errors = 0;
        self.radio = false;
        self.room = false;
        self.queue.current().map(|s| s.audio_url.clone())
    }

    /// Adds `song` right after the current one (`next`) or at the end. Returns a URL to start
    /// when nothing is loaded and nothing is left to play (empty or finished queue); a queue that
    /// was only stopped mid-way keeps its order. Never starts anything over the radio or a room.
    pub fn enqueue(&mut self, song: Song, next: bool, has_track: bool) -> Option<String> {
        let idle = !has_track && !self.is_external() && self.queue.upcoming().is_empty();
        let index = if next { self.queue.insert_next(song) } else { self.queue.push(song) };
        if idle { self.play_queued(index) } else { None }
    }

    /// Item indices the Queue view lists as "Up next". On the radio or in a room the queue's
    /// current song isn't playing, so it comes first (that's where the queue resumes).
    pub fn queue_rows(&self) -> Vec<usize> {
        let up = self.queue.upcoming();
        match self.queue.current_index() {
            Some(c) if self.is_external() => std::iter::once(c).chain(up).collect(),
            _ => up,
        }
    }

    /// Play the queue's item `index` (a click in the Queue view); leaves the radio or room.
    pub fn play_queued(&mut self, index: usize) -> Option<String> {
        let url = self.queue.jump_to(index)?.audio_url.clone();
        self.consecutive_errors = 0;
        self.radio = false;
        self.room = false;
        Some(url)
    }

    /// User pressed next/previous.
    pub fn skip(&mut self, forward: bool) -> Option<String> {
        if self.is_external() {
            return None;
        }
        self.consecutive_errors = 0;
        let song = if forward { self.queue.next() } else { self.queue.previous() };
        song.map(|s| s.audio_url.clone())
    }

    /// Switch to live radio; returns the stream URL to load.
    pub fn start_radio(&mut self) -> String {
        self.radio = true;
        self.room = false;
        self.radio_attempts = 0;
        self.radio_gave_up = false;
        nk_core::api::radio::stream_url().to_owned()
    }

    /// Time to fade into the next song? Returns its URL (advancing the queue) at most once per
    /// load. Never on the radio or in a room, with no next song, an unknown duration, or a song
    /// shorter than two fades.
    pub fn crossfade_due(&mut self, position_ms: u64, duration_ms: u64, fade_ms: u64) -> Option<String> {
        if fade_ms == 0
            || self.is_external()
            || self.crossfaded_from == self.current_id
            || duration_ms < 2 * fade_ms
            || position_ms + fade_ms + CROSSFADE_LEAD_MS < duration_ms
        {
            return None;
        }
        let url = self.queue.next()?.audio_url.clone();
        self.crossfaded_from = self.current_id;
        self.consecutive_errors = 0;
        Some(url)
    }

    /// Forget the current load: events still on their way from the engine for it are ignored
    /// (pause/stop on the radio while a connect is in flight). Load ids start at 1.
    pub fn detach(&mut self) {
        self.current_id = 0;
    }

    pub fn stop_radio(&mut self) {
        self.radio = false;
        self.radio_attempts = 0;
    }

    pub fn is_radio(&self) -> bool {
        self.radio
    }

    pub fn enter_room(&mut self) {
        self.radio = false;
        self.radio_attempts = 0;
        self.room = true;
    }

    pub fn leave_room(&mut self) {
        self.room = false;
    }

    pub fn is_room(&self) -> bool {
        self.room
    }

    /// True while an external source (live radio or a listen-along room) owns the player bar.
    pub fn is_external(&self) -> bool {
        self.radio || self.room
    }

    /// The last reconnect attempt failed (cleared by `start_radio`).
    pub fn radio_gave_up(&self) -> bool {
        self.radio_gave_up
    }

    pub fn on_event(&mut self, event: &PlayerEvent) -> Action {
        if event.id() != self.current_id {
            return Action::None;
        }
        if self.room {
            return match event {
                PlayerEvent::Ended { .. } => Action::None,
                _ => Action::Update,
            };
        }
        if self.radio {
            return match event {
                PlayerEvent::Ended { .. } | PlayerEvent::Error { .. } => match RECONNECT_DELAYS.get(self.radio_attempts) {
                    Some(&secs) => {
                        self.radio_attempts += 1;
                        Action::Reconnect(std::time::Duration::from_secs(secs))
                    }
                    None => {
                        self.radio_gave_up = true;
                        Action::Advance(None)
                    }
                },
                // `Playing` arrives as soon as the stream is probed; only audio that kept flowing
                // proves the connection, otherwise a server that drops right after accepting
                // would be retried forever.
                PlayerEvent::Position { ms, .. } if *ms >= RADIO_STABLE_MS => {
                    self.radio_attempts = 0;
                    Action::Update
                }
                _ => Action::Update,
            };
        }
        match event {
            PlayerEvent::Ended { .. } => Action::Advance(self.queue.next().map(|s| s.audio_url.clone())),
            PlayerEvent::Error { .. } => {
                self.consecutive_errors += 1;
                if self.consecutive_errors >= self.queue.items().len() {
                    return Action::Advance(None);
                }
                // A broken track must not loop forever under repeat-one.
                let repeat = self.queue.repeat();
                if repeat == RepeatMode::One {
                    self.queue.set_repeat(RepeatMode::Off);
                }
                let next = self.queue.next().map(|s| s.audio_url.clone());
                self.queue.set_repeat(repeat);
                Action::Advance(next)
            }
            PlayerEvent::Playing { .. } | PlayerEvent::Position { .. } => {
                self.consecutive_errors = 0;
                Action::Update
            }
            _ => Action::Update,
        }
    }
}

/// Explore (community playlists): paging and the open playlist, with generations so a slow
/// response for an old search, sort or playlist never lands on the current one.
#[derive(Debug, Default)]
pub struct ExploreState {
    pub query: String,
    pub sort: Sort,
    pub playlists: Vec<Playlist>,
    pub generation: u64,
    pub can_load_more: bool,
    /// (playlist index, detail generation)
    pub open: Option<(usize, u64)>,
    detail_gen: u64,
}

impl ExploreState {
    /// New search or sort: clears the list; returns the generation to stamp page requests with.
    pub fn reset(&mut self, query: &str, sort: Sort) -> u64 {
        self.generation += 1;
        self.query = query.trim().to_owned();
        self.sort = sort;
        self.playlists.clear();
        self.can_load_more = false;
        self.open = None;
        self.generation
    }

    /// A page arrived; false if it belongs to an older search/sort (or failed).
    pub fn on_page(&mut self, generation: u64, page: Result<Vec<Playlist>, NkError>) -> bool {
        if generation != self.generation {
            return false;
        }
        match page {
            Ok(items) => {
                self.can_load_more = items.len() >= PAGE_SIZE;
                self.playlists.extend(items);
                true
            }
            Err(_) => {
                self.can_load_more = false;
                false
            }
        }
    }

    pub fn open(&mut self, index: usize) -> u64 {
        self.detail_gen += 1;
        self.open = Some((index, self.detail_gen));
        self.detail_gen
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// `None` when the detail is for a playlist no longer open.
    pub fn on_detail(&mut self, generation: u64, result: Result<Vec<Song>, NkError>) -> Option<Result<Vec<Song>, String>> {
        match self.open {
            Some((_, g)) if g == generation => Some(result.map_err(|e| e.to_string())),
            _ => None,
        }
    }
}

/// Who is signed in. A token is held only while `SignedIn`; `Debug` never prints it.
#[derive(Clone, PartialEq)]
pub enum Session {
    SignedOut { message: Option<String> },
    SigningIn,
    /// "Continue with Discord" opened the browser; waiting for `neurokaraoke://auth`.
    WaitingForBrowser,
    SignedIn { token: String, claims: nk_core::auth::Claims },
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Session::SignedOut { message } => f.debug_struct("SignedOut").field("message", message).finish(),
            Session::SigningIn => f.write_str("SigningIn"),
            Session::WaitingForBrowser => f.write_str("WaitingForBrowser"),
            Session::SignedIn { claims, .. } => {
                f.debug_struct("SignedIn").field("user", &claims.username).field("token", &"<redacted>").finish()
            }
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Session::SignedOut { message: None }
    }
}

const SESSION_EXPIRED: &str = "Your session expired. Sign in again.";
const SIGN_IN_FAILED: &str = "Sign-in failed. Try a new code.";

/// Messages shared by every sign-in method.
fn common_error(e: &NkError) -> &'static str {
    match e {
        NkError::Http(429) => "Too many attempts. Wait a minute and try again.",
        _ => "Couldn't reach NeuroKaraoke. Check your connection and try again.",
    }
}

/// The signed-in user's library: session, favourites and playlists. Pure; the app does the I/O.
#[derive(Debug, Default)]
pub struct LibraryState {
    pub session: Session,
    pub favorites: Vec<Song>,
    /// `server_id`s of `favorites`.
    pub favorite_ids: std::collections::HashSet<String>,
    pub favorites_loaded: bool,
    pub playlists: Vec<Playlist>,
    pub detail_gen: u64,
    /// Monotonic counter behind `session_id` and `favorites_ticket`; survives `clear`, so no number
    /// is ever reused and a response from an earlier session can never match a later one.
    seq: u64,
    session_id: u64,
    favorites_ticket: u64,
    /// The Discord attempt in progress and when it started (seconds).
    discord: Option<(nk_core::api::discord::Pkce, u64)>,
    /// The sign-in request in flight; its result is applied only while it is still current.
    attempt: u64,
}

const LINK_EXPIRED: &str = "That sign-in link has expired. Try again.";
/// How long a Discord attempt waits for the browser to come back.
const DISCORD_WINDOW_SECS: u64 = 600;

impl LibraryState {
    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn new_session(&mut self) {
        self.session_id = self.next();
        self.favorites_ticket = self.next();
    }

    /// The current session's generation; responses carry it and are checked with `is_session`.
    pub fn session_gen(&self) -> u64 {
        self.session_id
    }

    pub fn is_session(&self, gen: u64) -> bool {
        gen == self.session_id
    }

    /// A favourites fetch is starting; only the latest one (and only if no toggle happened since)
    /// may replace the list.
    pub fn begin_favorites(&mut self) -> u64 {
        self.favorites_ticket = self.next();
        self.favorites_ticket
    }

    /// `on_favorites` for the fetch that `ticket` started; `false` (and nothing changes, a 401
    /// included) when the ticket is stale.
    pub fn on_favorites_from(&mut self, ticket: u64, result: Result<Vec<Song>, NkError>) -> bool {
        if ticket != self.favorites_ticket {
            return false;
        }
        self.on_favorites(result);
        true
    }

    pub fn restored(&mut self, token: String, claims: nk_core::auth::Claims) {
        self.session = Session::SignedIn { token, claims };
        self.new_session();
    }

    /// The normalised code to redeem, or the message to show (the session is then unchanged).
    pub fn begin_sign_in(&mut self, input: &str) -> Result<String, String> {
        use nk_core::auth::CodeError;
        let code = nk_core::auth::normalize_code(input).map_err(|e| match e {
            CodeError::Length => "Enter the 6-character code.".to_owned(),
            CodeError::Characters => "That isn't a valid code. Codes use letters and the digits 2–9.".to_owned(),
        })?;
        self.session = Session::SigningIn;
        self.attempt = self.next();
        Ok(code)
    }

    pub fn on_redeem(&mut self, result: Result<String, NkError>, now_secs: u64) {
        match result {
            Ok(token) => self.finish_sign_in(token, now_secs, SIGN_IN_FAILED),
            Err(NkError::Http(404)) => self.failed("That code is invalid or expired. Create a new one and try again."),
            Err(e) => self.failed(common_error(&e)),
        }
    }

    /// The trimmed username to send, or the message to show (the session is then unchanged).
    /// The password is checked but never kept.
    pub fn begin_password(&mut self, username: &str, password: &str) -> Result<String, String> {
        let username = username.trim();
        if username.is_empty() {
            return Err("Enter your username.".into());
        }
        if username.contains('@') {
            return Err("Use your username, not your email.".into());
        }
        if username.chars().count() < 3 {
            return Err("Usernames are at least 3 characters.".into());
        }
        if password.chars().count() < 6 {
            return Err("Passwords are at least 6 characters.".into());
        }
        self.session = Session::SigningIn;
        self.attempt = self.next();
        Ok(username.to_owned())
    }

    pub fn on_login(&mut self, result: Result<String, NkError>, now_secs: u64) {
        match result {
            Ok(token) => self.finish_sign_in(token, now_secs, "Sign-in failed. Try again."),
            Err(NkError::Http(400 | 401)) => self.failed("Invalid username or password."),
            Err(e) => self.failed(common_error(&e)),
        }
    }

    /// The sign-in request just started (after `begin_sign_in`, `begin_password` or a successful
    /// `on_callback`); its worker hands this back with the result.
    pub fn attempt(&self) -> u64 {
        self.attempt
    }

    /// Whether a result for `ticket` may still be applied: it is the latest request and nothing
    /// else has ended the wait since.
    pub fn accept_attempt(&self, ticket: u64) -> bool {
        ticket == self.attempt && self.session == Session::SigningIn
    }

    /// Starts a Discord attempt (replacing any earlier one) and returns the page to open.
    pub fn begin_discord(&mut self, now_secs: u64) -> String {
        let pkce = nk_core::api::discord::Pkce::new();
        let url = nk_core::api::discord::authorize_url(&pkce);
        self.discord = Some((pkce, now_secs));
        self.session = Session::WaitingForBrowser;
        url
    }

    /// The authorize page of the attempt in progress, to open it again.
    pub fn discord_url(&self) -> Option<String> {
        self.discord.as_ref().map(|(p, _)| nk_core::api::discord::authorize_url(p))
    }

    pub fn cancel_discord(&mut self) {
        self.discord = None;
        if self.token().is_none() {
            self.session = Session::SignedOut { message: None };
        }
    }

    /// The browser came back with `url`. Returns `(code, verifier)` to exchange, or `None` after
    /// saying why not. Ignored while signed in.
    pub fn on_callback(&mut self, url: &str, now_secs: u64) -> Option<(String, String)> {
        use nk_core::api::discord::{parse_callback, Callback};
        // Signed in, or a request already owns the card: a stray link changes nothing.
        if self.token().is_some() || self.session == Session::SigningIn {
            return None;
        }
        let pending = self.discord.take();
        let fresh = |state: &str| {
            pending.as_ref().filter(|(p, started)| p.state == state && now_secs <= started + DISCORD_WINDOW_SECS)
        };
        match parse_callback(url) {
            Callback::Code { code, state } => match fresh(&state) {
                Some((p, _)) => {
                    self.session = Session::SigningIn;
                    self.attempt = self.next();
                    Some((code, p.verifier.clone()))
                }
                None => {
                    self.failed(LINK_EXPIRED);
                    None
                }
            },
            Callback::Denied if pending.is_some() => {
                self.failed("Discord sign-in was cancelled.");
                None
            }
            Callback::Denied | Callback::Invalid => {
                self.failed(LINK_EXPIRED);
                None
            }
        }
    }

    /// The result of `nk_core::api::discord::sign_in`.
    pub fn on_discord(&mut self, result: Result<String, NkError>, now_secs: u64) {
        match result {
            Ok(token) => self.finish_sign_in(token, now_secs, "Couldn't sign in with Discord. Try again."),
            Err(NkError::Http(429)) => self.failed(common_error(&NkError::Http(429))),
            Err(NkError::Http(_)) => self.failed("Discord sign-in failed. Try again."),
            Err(NkError::Parse(_)) => self.failed("Couldn't sign in with Discord. Try again."),
            Err(e) => self.failed(common_error(&e)),
        }
    }

    /// A token arrived: start a session with it, or sign out with `failed` if it is unreadable or expired.
    fn finish_sign_in(&mut self, token: String, now_secs: u64, failed: &str) {
        match nk_core::auth::decode(&token) {
            Some(claims) if !claims.is_expired(now_secs) => {
                self.session = Session::SignedIn { token, claims };
                self.new_session();
            }
            _ => self.failed(failed),
        }
    }

    fn failed(&mut self, message: &str) {
        self.session = Session::SignedOut { message: Some(message.to_owned()) };
    }

    pub fn on_favorites(&mut self, result: Result<Vec<Song>, NkError>) {
        match result {
            Ok(songs) => {
                self.favorite_ids = songs.iter().filter_map(|s| s.server_id.clone()).collect();
                self.favorites = songs;
                self.favorites_loaded = true;
            }
            Err(NkError::Http(401)) => self.sign_out_expired(),
            Err(_) => {}
        }
    }

    pub fn sign_out(&mut self) {
        self.clear(None);
    }

    pub fn sign_out_expired(&mut self) {
        self.clear(Some(SESSION_EXPIRED.to_owned()));
    }

    fn clear(&mut self, message: Option<String>) {
        *self = Self {
            session: Session::SignedOut { message },
            detail_gen: self.detail_gen + 1,
            seq: self.seq,
            ..Default::default()
        };
        self.new_session();
    }

    pub fn is_favorite(&self, song: &Song) -> bool {
        song.server_id.as_ref().is_some_and(|id| self.favorite_ids.contains(id))
    }

    /// Flips the song's favourite state optimistically and returns `(server_id, now_on)` to send.
    /// `None` when signed out or the song has no server id (nothing is sent).
    pub fn toggle_favorite(&mut self, song: &Song) -> Option<(String, bool)> {
        self.token()?;
        let id = song.server_id.clone()?;
        let on = !self.favorite_ids.contains(&id);
        self.apply_favorite(song, &id, on);
        // A list fetched before this toggle would undo it.
        self.favorites_ticket = self.next();
        Some((id, on))
    }

    /// The server's answer to a toggle. A failure puts things back (a re-added song goes to the
    /// end; the next refresh restores server order); a 401 ends the session.
    pub fn on_favorite_result(&mut self, song: &Song, on: bool, result: Result<(), NkError>) {
        match result {
            Ok(()) => {}
            Err(NkError::Http(401)) => self.sign_out_expired(),
            Err(_) => {
                if let Some(id) = song.server_id.clone() {
                    self.apply_favorite(song, &id, !on);
                }
            }
        }
    }

    fn apply_favorite(&mut self, song: &Song, id: &str, on: bool) {
        if on {
            if self.favorite_ids.insert(id.to_owned()) {
                self.favorites.push(song.clone());
            }
        } else {
            self.favorite_ids.remove(id);
            self.favorites.retain(|s| s.server_id.as_deref() != Some(id));
        }
    }

    pub fn token(&self) -> Option<&str> {
        match &self.session {
            Session::SignedIn { token, .. } => Some(token),
            _ => None,
        }
    }

    pub fn open_detail(&mut self) -> u64 {
        self.detail_gen += 1;
        self.detail_gen
    }

    pub fn accept_detail(&self, gen: u64) -> bool {
        gen == self.detail_gen
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LyricsStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    None,
    Failed,
}

/// Lyrics for the current song on Now Playing. Results for an earlier request are dropped.
#[derive(Debug, Default)]
pub struct LyricsState {
    generation: u64,
    pub status: LyricsStatus,
    pub lyrics: Option<nk_core::lyrics::Lyrics>,
    pub active: Option<usize>,
}

impl LyricsState {
    pub fn request(&mut self) -> u64 {
        self.generation += 1;
        self.status = LyricsStatus::Loading;
        self.lyrics = None;
        self.active = None;
        self.generation
    }

    /// False when `generation` is stale (nothing changes).
    pub fn on_result(&mut self, generation: u64, result: Result<Option<nk_core::lyrics::Lyrics>, NkError>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.active = None;
        (self.status, self.lyrics) = match result {
            Ok(Some(l)) => (LyricsStatus::Ready, Some(l)),
            Ok(None) => (LyricsStatus::None, None),
            Err(_) => (LyricsStatus::Failed, None),
        };
        true
    }

    /// `Some(new_active)` only when the highlighted line changes (synced lyrics only).
    pub fn on_position(&mut self, ms: u64) -> Option<Option<usize>> {
        let lyrics = self.lyrics.as_ref().filter(|l| l.synced)?;
        let active = nk_core::lyrics::active_line(&lyrics.lines, ms);
        (active != self.active).then(|| {
            self.active = active;
            active
        })
    }

    /// Where clicking line `index` jumps to (synced lyrics only).
    pub fn seek_target(&self, index: usize) -> Option<u64> {
        let lyrics = self.lyrics.as_ref().filter(|l| l.synced)?;
        lyrics.lines.get(index).map(|l| l.ms)
    }
}

/// A lyric line as shown: an instrumental gap reads as a note.
pub fn lyric_display(text: &str) -> &str {
    if text.trim().is_empty() { "♪" } else { text }
}

/// Row of `list` holding the playing song (matched by audio URL, so queue edits don't matter).
pub fn playing_row(list: &[Song], current: Option<&Song>) -> Option<usize> {
    let url = &current?.audio_url;
    list.iter().position(|s| &s.audio_url == url)
}

/// A clicked song row is the song already loaded (and not finished): keep it playing instead of
/// reloading it from the start.
pub fn keeps_playing(has_track: bool, loaded_url: Option<&str>, clicked_url: &str) -> bool {
    has_track && loaded_url == Some(clicked_url)
}

/// The setlist with the newest date (the Home screen's "Recent setlist"); the first if none has one.
pub fn latest_setlist(setlists: &[nk_core::models::Playlist]) -> Option<usize> {
    if setlists.is_empty() {
        return None;
    }
    let dated = setlists.iter().enumerate().filter_map(|(i, p)| Some((i, p.set_list_date.as_deref()?)));
    Some(dated.max_by(|a, b| a.1.cmp(b.1)).map_or(0, |(i, _)| i))
}

/// "7,491 plays".
pub fn plays_label(n: u64) -> String {
    format!("{} {}", thousands(n), if n == 1 { "play" } else { "plays" })
}

/// "23,754".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What a paged list screen shows (its Slint `load-state` number).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListUi {
    Loading = 0,
    Ready = 1,
    /// The first page failed (shown with Retry).
    Failed = 2,
    /// Nothing matches.
    Empty = 3,
}

/// Everything a paged list screen shows after a page arrives (see `PagedList::view`).
#[derive(Debug, Clone, PartialEq)]
pub struct PagedView {
    pub ui: ListUi,
    /// Load more is shown (also as the retry after a later page failed).
    pub can_load_more: bool,
    /// "23,754 soundbites", or empty before the total is known.
    pub summary: String,
    /// The text for `Failed` / `Empty`.
    pub message: String,
    /// A later page failed: shown as a notice, the loaded rows stay.
    pub more_failed: Option<String>,
}

/// A server list fetched page by page (soundbites, quotes, videos). A new search or filter
/// `reset`s it; pages from an older generation are dropped.
#[derive(Debug)]
pub struct PagedList<T> {
    pub generation: u64,
    pub items: Vec<T>,
    pub total: usize,
    /// Pages received so far (the next request asks for `pages + 1`).
    pages: usize,
    ended: bool,
    pub loading: bool,
    pub error: Option<String>,
}

impl<T> Default for PagedList<T> {
    fn default() -> Self {
        Self { generation: 0, items: Vec::new(), total: 0, pages: 0, ended: false, loading: false, error: None }
    }
}

impl<T> PagedList<T> {
    /// Clears the list for a new query; the caller fetches `request()`.
    pub fn reset(&mut self) -> u64 {
        self.generation += 1;
        self.items.clear();
        self.total = 0;
        self.pages = 0;
        self.ended = false;
        self.loading = true;
        self.error = None;
        self.generation
    }

    /// (generation, 1-based page) to fetch next.
    pub fn request(&self) -> (u64, usize) {
        (self.generation, self.pages + 1)
    }

    pub fn can_load_more(&self) -> bool {
        !self.ended && self.pages > 0 && self.pages * nk_core::api::media::PAGE_SIZE < self.total
    }

    /// Starts the next page, unless one is already out or there is none.
    pub fn begin_more(&mut self) -> Option<(u64, usize)> {
        if self.loading || !(self.can_load_more() || (self.error.is_some() && !self.ended)) {
            return None;
        }
        self.loading = true;
        Some(self.request())
    }

    pub fn ui_state(&self) -> ListUi {
        match (self.items.is_empty(), self.loading, &self.error) {
            (false, _, _) => ListUi::Ready,
            (true, true, _) => ListUi::Loading,
            (true, false, Some(_)) => ListUi::Failed,
            (true, false, None) => ListUi::Empty,
        }
    }

    /// `noun` is the plural shown in the summary and messages ("quotes").
    pub fn view(&self, noun: &str) -> PagedView {
        let ui = self.ui_state();
        let more_failed = if ui == ListUi::Ready { self.error.clone() } else { None };
        let message = match (ui, &self.error) {
            (ListUi::Failed, Some(e)) => format!("Couldn't load {noun}: {e}"),
            _ => format!("No {noun} found."),
        };
        PagedView {
            ui,
            can_load_more: self.can_load_more() || more_failed.is_some(),
            summary: if self.total > 0 { format!("{} {noun}", thousands(self.total as u64)) } else { String::new() },
            message,
            more_failed,
        }
    }

    /// Takes a page; returns where its items start in `items`, or None (stale or failed).
    pub fn on_page(&mut self, generation: u64, page: Result<nk_core::api::media::Page<T>, NkError>) -> Option<usize> {
        if generation != self.generation {
            return None;
        }
        self.loading = false;
        match page {
            Err(e) => {
                self.error = Some(e.to_string());
                None
            }
            Ok(p) => {
                self.error = None;
                self.pages += 1;
                self.total = p.total;
                self.ended = p.items.is_empty();
                let start = self.items.len();
                self.items.extend(p.items);
                Some(start)
            }
        }
    }
}

// ---- stats --------------------------------------------------------------------------------------

/// How long a fetched stats range is shown before it is fetched again.
pub const STATS_FRESH_FOR: std::time::Duration = std::time::Duration::from_secs(600);

/// One value per stats range, kept for `STATS_FRESH_FOR`.
#[derive(Debug)]
pub struct RangeCache<T> {
    slots: [Option<(std::time::Instant, T)>; 4],
}

impl<T> Default for RangeCache<T> {
    fn default() -> Self {
        Self { slots: [None, None, None, None] }
    }
}

fn range_slot(r: nk_core::api::media::Range) -> usize {
    use nk_core::api::media::Range;
    match r {
        Range::Today => 0,
        Range::Week => 1,
        Range::Month => 2,
        Range::All => 3,
    }
}

impl<T> RangeCache<T> {
    pub fn get(&self, range: nk_core::api::media::Range, now: std::time::Instant) -> Option<&T> {
        match &self.slots[range_slot(range)] {
            Some((at, v)) if now.saturating_duration_since(*at) < STATS_FRESH_FOR => Some(v),
            _ => None,
        }
    }

    pub fn put(&mut self, range: nk_core::api::media::Range, now: std::time::Instant, value: T) {
        self.slots[range_slot(range)] = Some((now, value));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub label: String,
    pub value: u64,
    /// Of the biggest value shown (0..=1).
    pub fraction: f32,
}

/// The first `limit` items as bars scaled to the biggest of them.
pub fn bar_rows(items: &[(String, u64)], limit: usize) -> Vec<Bar> {
    let shown = &items[..items.len().min(limit)];
    let top = shown.iter().map(|i| i.1).max().unwrap_or(0).max(1) as f32;
    shown.iter().map(|(label, v)| Bar { label: label.clone(), value: *v, fraction: *v as f32 / top }).collect()
}

/// Keeps every k-th label (blanking the rest) so at most `max_shown` are drawn under a chart.
pub fn thin_labels(labels: &[String], max_shown: usize) -> Vec<String> {
    let step = labels.len().div_ceil(max_shown.max(1)).max(1);
    labels.iter().enumerate().map(|(i, l)| if i % step == 0 { l.clone() } else { String::new() }).collect()
}
