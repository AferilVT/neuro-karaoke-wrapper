//! UI-thread controller: owns `AppState`, the engine handle and the Slint models, and turns
//! window callbacks / engine events / background results into property updates.
use crate::images::{to_slint, ImageLoader};
use crate::models::{CardsModel, SongsModel};
use crate::screens::Screen;
use crate::{AppWindow, SongRow, Theme};
use nk_app::state::{Action, AppState, CatalogSource, LoadState};
use nk_audio::engine::{EngineHandle, PlayerEvent};
use nk_audio::queue::RepeatMode;
use nk_core::api::http::Client;
use nk_core::models::Singer;
use nk_core::settings::{self, Settings};
use nk_core::theme::{self, Palette};
use nk_core::credits::{self, CreditsCache};
use nk_core::{cache, catalog, paths};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::{Playlist, Song};
use slint::{ComponentHandle, Image};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Run `f` against the app on the UI thread (no-op before setup / after shutdown).
pub fn with_app(f: impl FnOnce(&mut App)) {
    let app = APP.with(|a| a.borrow().clone());
    if let Some(app) = app {
        f(&mut app.borrow_mut());
    }
}

/// Post `f` to the UI thread from any thread.
pub fn post(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_app(f));
}

pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(Rc::new(RefCell::new(app))));
}

const ERROR_SHOWN_FOR: Duration = Duration::from_secs(4);
const RESTART_THRESHOLD_MS: i32 = 3_000;
const SEEK_GUARD_FOR: Duration = Duration::from_secs(1);
const SEEK_TOLERANCE_MS: i64 = 1_500;

pub struct App {
    pub(crate) window: slint::Weak<AppWindow>,
    pub(crate) state: AppState,
    pub(crate) engine: EngineHandle,
    pub(crate) client: Client,
    pub(crate) loader: ImageLoader,
    pub(crate) scale: f32,
    pub(crate) columns: usize,
    pub(crate) cards: Option<Rc<CardsModel>>,
    pub(crate) cards_gen: u64,
    pub(crate) songs: Option<Rc<SongsModel>>,
    pub(crate) songs_gen: u64,
    pub(crate) open_setlist: Option<usize>,
    pub(crate) queued_setlist: Option<usize>,
    pub(crate) now_gen: u64,
    pub(crate) error_gen: u64,
    pub(crate) playing: bool,
    pub(crate) has_track: bool,
    /// The audio the engine last loaded (a song, the radio stream or a room's song).
    pub(crate) loaded_url: Option<String>,
    pub(crate) position_ms: i32,
    /// Volume before muting (keyboard M); None when not muted.
    pub(crate) muted_volume: Option<f32>,
    /// A catalog fetch is in flight (a second Retry must not race it).
    pub(crate) catalog_loading: bool,
    /// After a seek, Position events queued before it would snap the slider back; drop those
    /// that are far from the target until this deadline.
    pub(crate) seek_guard: Option<(i32, std::time::Instant)>,
    /// Reports each play to the server once it reaches 30 s (see `report_play`).
    pub(crate) play_counter: nk_core::api::plays::PlayCounter,
    pub(crate) settings: Settings,
    /// Performer of the current song, for Auto theme.
    pub(crate) singer: Singer,
    pub(crate) palette: &'static Palette,
    pub(crate) screen: Screen,
    pub(crate) search: crate::screens::search::SearchState,
    pub(crate) artists: crate::screens::artists::ArtistsState,
    pub(crate) explore: crate::screens::explore::ExploreScreenState,
    pub(crate) library: crate::screens::library::LibraryScreenState,
    pub(crate) now_playing: crate::screens::now_playing::NowPlayingState,
    pub(crate) viz: crate::visualizer::Viz,
    pub(crate) quiz: crate::screens::quiz::QuizState,
    pub(crate) queue_panel: crate::screens::queue::QueuePanel,
    pub(crate) chat: crate::screens::chat::ChatState,
    pub(crate) home: crate::screens::home::HomeState,
    pub(crate) radio: crate::screens::radio::RadioScreenState,
    pub(crate) listen: crate::screens::listen::ListenState,
    pub(crate) soundbites: crate::screens::soundbites::SoundbitesState,
    pub(crate) quotes: crate::screens::quotes::QuotesState,
    pub(crate) videos: crate::screens::videos::VideosState,
    pub(crate) stats: crate::screens::stats::StatsState,
    pub(crate) song_info: crate::screens::song_info::SongInfoState,
    pub(crate) profile: crate::screens::profile::ProfileState,
    /// The song a "⋯" menu is open on.
    pub(crate) menu: Option<crate::screens::song_menu::MenuTarget>,
    pub(crate) pl_dialog: Option<crate::screens::song_menu::PlaylistDialog>,
    /// Which dialog a save reply belongs to.
    pub(crate) pl_ticket: nk_app::song_menu::Ticket,
    /// Playlist moves and removes, sent one at a time.
    pub(crate) pl_edits: nk_app::song_menu::Serial<crate::screens::song_menu::PlaylistEdit>,
    pub(crate) confirm: Option<crate::screens::song_menu::Confirm>,
    /// The Sound panel's gain sliders (one model, updated in place so a drag survives).
    pub(crate) eq_model: Option<std::rc::Rc<slint::VecModel<f32>>>,
    /// The notification-area icon (None when the platform has no tray).
    pub(crate) tray: Option<crate::Tray>,
    /// OS media controls (None until attached, or where unsupported).
    pub(crate) media: Option<nk_app::platform::media_controls::MediaControls>,
    /// The player's song as the OS and Discord see it (None: nothing loaded).
    pub(crate) np: Option<nk_app::media::NowPlaying>,
    pub(crate) discord: Option<nk_core::discord::Discord>,
    pub(crate) sleep: nk_app::sleep_timer::SleepTimer,
    /// The sleep length chosen (Settings highlights it), 0 when off.
    pub(crate) sleep_minutes: i32,
    /// The sleep timer menu is open.
    pub(crate) sleep_menu: bool,
    pub(crate) sleep_tick: Option<slint::Timer>,
    /// Generation stamped on cover requests; see `bump_images`.
    pub(crate) image_gen: Rc<std::cell::Cell<u64>>,
    pub(crate) update: crate::screens::update::UpdateState,
    /// Setlists scroll positions saved while another screen is shown.
    pub(crate) grid_scroll: f32,
    pub(crate) songs_scroll: f32,
}

pub fn format_duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

impl App {
    pub fn new(
        window: &AppWindow,
        engine: EngineHandle,
        client: Client,
        loader: ImageLoader,
        settings: Settings,
    ) -> Self {
        Self {
            window: window.as_weak(),
            state: AppState::default(),
            engine,
            client,
            loader,
            scale: window.window().scale_factor(),
            columns: window.get_grid_columns().max(1) as usize,
            cards: None,
            cards_gen: 0,
            songs: None,
            songs_gen: 0,
            open_setlist: None,
            queued_setlist: None,
            now_gen: 0,
            error_gen: 0,
            update: Default::default(),
            playing: false,
            has_track: false,
            loaded_url: None,
            position_ms: 0,
            muted_volume: None,
            catalog_loading: false,
            seek_guard: None,
            play_counter: Default::default(),
            settings,
            singer: Singer::Neuro,
            // Slint starts on the Neuro defaults.
            palette: &theme::NEURO,
            screen: Screen::Home,
            search: Default::default(),
            artists: Default::default(),
            explore: Default::default(),
            library: Default::default(),
            now_playing: Default::default(),
            viz: Default::default(),
            quiz: Default::default(),
            queue_panel: Default::default(),
            chat: Default::default(),
            home: Default::default(),
            radio: Default::default(),
            listen: Default::default(),
            soundbites: Default::default(),
            quotes: Default::default(),
            videos: Default::default(),
            stats: Default::default(),
            song_info: Default::default(),
            profile: Default::default(),
            menu: None,
            pl_dialog: None,
            pl_ticket: Default::default(),
            pl_edits: Default::default(),
            confirm: None,
            eq_model: None,
            tray: None,
            media: None,
            np: None,
            discord: None,
            sleep: Default::default(),
            sleep_minutes: 0,
            sleep_menu: false,
            sleep_tick: None,
            image_gen: Rc::default(),
            grid_scroll: 0.0,
            songs_scroll: 0.0,
        }
    }

    /// Another launch handed us a message (see `nk_core::instance`): come forward, and handle a
    /// sign-in link if there is one.
    pub(crate) fn on_instance_message(&mut self, message: nk_core::instance::Message) {
        if message == nk_core::instance::Message::Quit {
            return self.quit();
        }
        if let Some(w) = self.ui() {
            let _ = w.show();
            w.window().set_minimized(false);
        }
        if let nk_core::instance::Message::Link(url) = message {
            self.library_discord_callback(&url);
        }
    }

    pub(crate) fn ui(&self) -> Option<AppWindow> {
        self.window.upgrade()
    }

    // ---- catalog ---------------------------------------------------------------------------

    pub fn load_catalog(&mut self) {
        if self.catalog_loading {
            return;
        }
        self.catalog_loading = true;
        self.state.retry();
        if let Some(w) = self.ui() {
            w.set_setlists_state(0);
        }
        let client = self.client.clone();
        let have_catalog = matches!(self.state.catalog, LoadState::Ready(_));
        std::thread::spawn(move || {
            // Credits (artists, cover artists, singer) come per setlist from idk, cached on disk;
            // applied before posting so cached credits are there on first render.
            let credits_file = paths::credits_cache_file();
            let mut credits =
                credits_file.as_deref().and_then(cache::read).map(|b| CreditsCache::from_bytes(&b)).unwrap_or_default();
            let todo = |c: &catalog::Catalog, cr: &CreditsCache| -> Vec<(String, usize)> {
                let missing = cr.missing(c);
                c.setlists.iter().filter(|p| missing.contains(&p.id)).map(|p| (p.id.clone(), p.songs.len())).collect()
            };
            let mut pending = Vec::new();
            // 1. Disk cache: instant start (skipped on Retry, which only shows when nothing loaded).
            let cache_file = paths::catalog_cache_file();
            let cached = if have_catalog { None } else { cache_file.as_deref().and_then(cache::read) };
            if let Some(bytes) = &cached {
                if let Ok(mut c) = catalog::from_bytes(bytes) {
                    c.apply_credits(&credits);
                    pending = todo(&c, &credits);
                    post(move |app| app.on_catalog(Ok(c), CatalogSource::Cache));
                }
            }
            // 2. Network refresh; only rebuild (and rewrite the cache) when the bytes changed.
            match catalog::fetch_bytes(&client) {
                Ok(bytes) if cached.as_deref() == Some(&bytes[..]) => post(|app| app.catalog_loading = false),
                Ok(bytes) => {
                    let result = catalog::from_bytes(&bytes).map(|mut c| {
                        c.apply_credits(&credits);
                        c
                    });
                    if let Ok(c) = &result {
                        pending = todo(c, &credits);
                        if let Some(f) = &cache_file {
                            let _ = cache::write_atomic(f, &bytes);
                        }
                    }
                    post(move |app| app.on_catalog(result, CatalogSource::Network));
                }
                Err(e) => post(move |app| app.on_catalog(Err(e), CatalogSource::Network)),
            }
            // 3. Fetch credits for new or changed setlists; failures are retried next launch.
            if pending.is_empty() {
                return;
            }
            let fetched = fetch_credits(&client, pending);
            if fetched.is_empty() {
                return;
            }
            for (id, n, c) in fetched {
                credits.insert(&id, n, c);
            }
            if let Some(f) = &credits_file {
                let _ = cache::write_atomic(f, &credits.to_bytes());
            }
            post(move |app| app.on_credits(&credits));
        });
    }

    /// Late credits: fill the catalog, the play queue, the open list and the now-playing line.
    fn on_credits(&mut self, credits: &CreditsCache) {
        let LoadState::Ready(c) = &mut self.state.catalog else { return };
        c.apply_credits(credits);
        if let Some(id) = self.queued_setlist.and_then(|i| c.setlists.get(i)).map(|p| p.id.clone()) {
            credits.apply_songs(&id, self.state.queue.items_mut());
        }
        if let (Some(m), Some(p)) = (&self.songs, self.open_setlist.and_then(|i| c.setlists.get(i))) {
            m.set_artists(p.songs.iter().map(artist_line).collect());
        }
        self.search_catalog_changed();
        self.artists_catalog_changed();
        // Radio or a listen-along room owns the player bar while it is the source.
        if !self.has_track || self.state.is_external() {
            return;
        }
        if let Some(s) = self.state.queue.current().cloned() {
            self.singer = s.singer;
            self.apply_theme();
            if let Some(w) = self.ui() {
                w.set_now_artist(artist_line(&s).into());
            }
        }
    }

    fn on_catalog(&mut self, result: Result<catalog::Catalog, nk_core::NkError>, source: CatalogSource) {
        if source == CatalogSource::Network {
            self.catalog_loading = false;
        }
        // Indices can shift when the catalog refreshes (a new setlist on top); remember ids.
        let id_of = |state: &AppState, i: Option<usize>| match (&state.catalog, i) {
            (LoadState::Ready(c), Some(i)) => c.setlists.get(i).map(|p| p.id.clone()),
            _ => None,
        };
        let open_id = id_of(&self.state, self.open_setlist);
        let queued_id = id_of(&self.state, self.queued_setlist);
        if !self.state.on_catalog(result, source) {
            return;
        }
        let index_of = |state: &AppState, id: Option<String>| match (&state.catalog, id) {
            (LoadState::Ready(c), Some(id)) => c.setlists.iter().position(|p| p.id == id),
            _ => None,
        };
        self.queued_setlist = index_of(&self.state, queued_id);
        let reopen = index_of(&self.state, open_id.clone());
        self.render_catalog();
        self.home_catalog_changed();
        self.search_catalog_changed();
        self.artists_catalog_changed();
        // Top songs rendered before the catalog arrived were all unplayable.
        if self.screen == crate::screens::Screen::Stats {
            self.stats_render();
        }
        match (open_id, reopen) {
            (Some(_), Some(i)) => self.open(i),
            (Some(_), None) => self.close(),
            _ => {}
        }
    }

    /// Builds a model requester that fetches at `size` and hands results to `deliver` (worker thread).
    pub(crate) fn requester(
        &self,
        size: ThumbSize,
        deliver: impl Fn(usize, Rgba) + Send + Sync + Clone + 'static,
    ) -> crate::models::Requester {
        let loader = self.loader.clone();
        let width = size.decode_width(self.scale);
        let generation = self.image_gen.clone();
        let shared = generation.clone();
        crate::models::Requester {
            generation,
            fetch: Box::new(move |index, url| {
                let deliver = deliver.clone();
                loader.request(url, width, shared.get(), move |rgba| deliver(index, rgba));
            }),
        }
    }

    /// The view changed (screen, list opened or closed): queued covers for what was on screen
    /// before are dropped. Every list model re-requests them when displayed again, because
    /// `CoverSlots` treats requests from an older generation as dropped.
    pub(crate) fn bump_images(&mut self) {
        let gen = self.image_gen.get() + 1;
        self.image_gen.set(gen);
        self.loader.retire_below(gen);
    }

    /// Load and play `url` (the queue's current song).
    pub(crate) fn start(&mut self, url: String) {
        self.loaded_url = Some(url.clone());
        let id = self.engine.load(url);
        self.begin_track(id);
    }

    /// A song row was clicked (the queue already moved to that list). The song that's already
    /// playing carries on, resumed if paused, instead of restarting from 0:00.
    pub(crate) fn start_from_row(&mut self, url: String) {
        // A Listen Along room is left by starting a track, so that path always loads.
        if !self.listen.is_active() && nk_app::state::keeps_playing(self.has_track, self.loaded_url.as_deref(), &url) {
            self.engine.play();
            self.set_playing(true);
            self.refresh_playing_marker();
            self.queue_refresh();
            return;
        }
        self.start(url);
    }

    /// Fade from the playing song into `url` (the queue already moved to it). The engine keeps
    /// its play state, so a pause the user just made is not overridden.
    fn start_crossfade(&mut self, url: String) {
        self.loaded_url = Some(url.clone());
        let id = self.engine.crossfade(url, self.crossfade_ms());
        self.begin_track_with(id, false);
    }

    /// The engine is (re)loading: `id` is now the track the UI follows.
    fn begin_track(&mut self, id: u64) {
        self.begin_track_with(id, true);
    }

    pub(crate) fn begin_track_with(&mut self, id: u64, play: bool) {
        self.state.current_id = id;
        if play {
            self.engine.play();
        }
        self.has_track = true;
        self.position_ms = 0;
        self.seek_guard = None;
        // Reflect the intent now, so pause while it's still loading pauses instead of re-playing.
        if play {
            self.set_playing(true);
        }
        if !self.state.is_room() && self.listen.is_active() {
            self.listen_disconnect();
        }
        if self.state.is_radio() {
            self.radio_show_bar();
        } else if self.state.is_room() {
            self.listen_show_bar();
            self.radio_update_polling();
        } else {
            let song = self.state.queue.current().cloned();
            if let Some(s) = &song {
                self.singer = s.singer;
                self.apply_theme();
            }
            self.show_now_playing(song.as_ref());
            // Left the radio for a queue song: the poll may no longer be needed.
            self.radio_update_polling();
        }
        self.refresh_playing_marker();
        self.refresh_heart();
        self.now_playing_song_changed();
        self.queue_refresh();
    }

    pub(crate) fn show_now_playing(&mut self, song: Option<&Song>) {
        let Some(w) = self.ui() else { return };
        self.now_gen += 1;
        w.set_now_cover(Image::default());
        w.set_position_ms(0);
        match song {
            Some(s) => {
                w.set_now_title(s.title.as_str().into());
                w.set_now_artist(artist_line(s).into());
                w.set_duration_ms(s.duration_ms.min(i32::MAX as u64) as i32);
                if let Some(url) = s.cover_url.clone() {
                    let gen = self.now_gen;
                    self.loader.request(url, ThumbSize::PlayerBar.decode_width(self.scale), crate::images::PINNED, move |rgba| {
                        post(move |app| app.on_now_cover(gen, rgba))
                    });
                }
            }
            None => {
                w.set_now_title("".into());
                w.set_now_artist("".into());
                w.set_duration_ms(0);
            }
        }
        let info_ok = song.and_then(|s| self.resolve_song_for_info(s)).is_some();
        w.set_song_info_enabled(info_ok);
        self.media_metadata(song);
        self.refresh_tray();
    }

    fn on_now_cover(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.now_gen {
            if let Some(w) = self.ui() {
                w.set_now_cover(to_slint(&rgba));
            }
        }
    }

    pub fn on_player_event(&mut self, event: PlayerEvent) {
        let play_id = event.id();
        let action = self.state.on_event(&event);
        if self.state.is_room() && event.id() == self.state.current_id {
            if let PlayerEvent::Ended { .. } = event {
                self.listen_on_ended();
                return;
            }
        }
        let Some(w) = self.ui() else { return };
        match action {
            Action::None => {}
            Action::Reconnect(delay) => self.radio_reconnect(delay),
            Action::Advance(None) if self.state.is_radio() => self.radio_gave_up(),
            Action::Advance(next) => {
                if let PlayerEvent::Error { message, .. } = &event {
                    self.show_error(message);
                }
                match next {
                    Some(url) => self.start(url),
                    None => {
                        // The queue finished: cleared first so the OS controls show Stopped.
                        self.has_track = false;
                        self.set_playing(false);
                        self.refresh_playing_marker();
                        self.refresh_heart();
                        self.queue_refresh();
                    }
                }
            }
            Action::Update => match event {
                PlayerEvent::Playing { .. } => {
                    if self.state.is_room() {
                        self.listen_on_engine_ready(None);
                    }
                    self.set_playing(true);
                }
                PlayerEvent::Paused { .. } => self.set_playing(false),
                PlayerEvent::Error { message, .. } if self.state.is_room() => {
                    self.listen_on_error(&message);
                }
                PlayerEvent::Position { ms, duration_ms, .. } => {
                    if let Some((target, until)) = self.seek_guard {
                        let near = (ms as i64 - target as i64).abs() < SEEK_TOLERANCE_MS;
                        if near || std::time::Instant::now() >= until {
                            self.seek_guard = None;
                        } else {
                            return;
                        }
                    }
                    if self.state.is_room() && self.listen_on_engine_ready(Some(ms)) {
                        return;
                    }
                    self.position_ms = ms.min(i32::MAX as u64) as i32;
                    w.set_position_ms(self.position_ms);
                    self.report_play(play_id, ms);
                    self.now_playing_position(ms);
                    if let Some(d) = duration_ms {
                        w.set_duration_ms(d.min(i32::MAX as u64) as i32);
                    }
                    let song_ms = self.state.queue.current().map_or(0, |s| s.duration_ms);
                    let duration = duration_ms.filter(|d| *d > 0).unwrap_or(song_ms);
                    if let Some(url) = self.state.crossfade_due(ms, duration, self.crossfade_ms()) {
                        self.start_crossfade(url);
                    }
                }
                _ => {}
            },
        }
    }

    /// Tells the server about a queue song once it has played 30 s (the server's play counts
    /// and listening rewards come from this). Not for radio, rooms, soundbites or songs the
    /// server doesn't know.
    fn report_play(&mut self, play_id: u64, ms: u64) {
        if play_id != self.state.current_id || !self.has_track || self.state.is_external() {
            return;
        }
        let Some(song) = self.state.queue.current() else { return };
        let Some(song_id) = song.server_id.clone().filter(|_| !song.is_soundbite()) else { return };
        if !self.play_counter.due(play_id, ms) {
            return;
        }
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            if let Err(e) = nk_core::api::plays::report_play(&client, &song_id, &who) {
                eprintln!("play count not reported: {e}");
            }
        });
    }

    pub(crate) fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        if let Some(w) = self.ui() {
            w.set_playing(playing);
            let radio = self.state.is_radio();
            let room = self.state.is_room();
            w.set_live(self.state.is_external());
            w.set_radio_live(radio && playing);
            if room {
                w.set_live_label("Listening along".into());
            }
        }
        self.media_playback();
        self.refresh_tray();
        self.viz_sync();
    }

    fn show_error(&mut self, message: &str) {
        self.show_notice(&format!("Skipped: {message}"));
    }

    /// A short message in the player bar's artist line, cleared after a few seconds.
    pub(crate) fn show_notice(&mut self, message: &str) {
        self.error_gen += 1;
        let gen = self.error_gen;
        if let Some(w) = self.ui() {
            w.set_player_error(message.into());
        }
        slint::Timer::single_shot(ERROR_SHOWN_FOR, move || {
            with_app(|app| {
                if app.error_gen == gen {
                    if let Some(w) = app.ui() {
                        w.set_player_error("".into());
                    }
                }
            })
        });
    }

    pub fn play_pause(&mut self) {
        if self.state.is_room() {
            self.listen_toggle_pause();
            return;
        }
        if self.state.is_radio() && nk_app::state::radio_pause_stops() {
            if self.has_track {
                self.radio_pause();
            } else {
                self.radio_listen();
            }
            return;
        }
        if self.playing {
            self.engine.pause();
        } else if self.has_track {
            self.engine.play();
        } else if let Some(url) = self.state.queue.current().map(|s| s.audio_url.clone()) {
            self.start(url);
        }
    }

    pub fn next(&mut self) {
        if self.state.is_room() {
            self.listen_room_next();
            return;
        }
        if let Some(url) = self.state.skip(true) {
            self.start(url);
        }
    }

    pub fn previous(&mut self) {
        if self.state.is_room() {
            self.listen_room_previous();
            return;
        }
        if self.state.is_external() {
            return;
        }
        if self.has_track && self.position_ms > RESTART_THRESHOLD_MS {
            self.seek(0);
        } else if let Some(url) = self.state.skip(false) {
            self.start(url);
        }
    }

    pub fn seek(&mut self, ms: i32) {
        if self.state.is_room() {
            if self.listen_is_leader() {
                self.listen_leader_seek(ms);
            }
            return;
        }
        if self.has_track && !self.state.is_external() {
            self.engine.seek(ms.max(0) as u64);
            self.position_ms = ms;
            self.seek_guard = Some((ms, std::time::Instant::now() + SEEK_GUARD_FOR));
            if let Some(w) = self.ui() {
                w.set_position_ms(ms);
            }
            self.discord_refresh();
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.muted_volume = None;
        self.engine.set_volume_nonlinear(volume);
        self.viz.tap.set_volume(volume);
        self.quiz_set_volume(volume);
        if let Some(w) = self.ui() {
            w.set_volume(volume);
        }
        // The volume bar reports on release only, so this is one write per adjustment.
        self.settings.volume = volume;
        self.save_settings();
    }

    // ---- theme & settings --------------------------------------------------------------------

    /// Resolves the palette for the current mode/singer and pushes it to Slint if it changed.
    pub fn apply_theme(&mut self) {
        let Some(w) = self.ui() else { return };
        let p = theme::resolve(self.settings.theme, self.singer);
        if std::ptr::eq(p, self.palette) {
            return;
        }
        self.palette = p;
        let palette_id = if std::ptr::eq(p, &theme::EVIL) {
            1
        } else if std::ptr::eq(p, &theme::TWINS) {
            2
        } else {
            0
        };
        let c = |rgb: u32| slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        let t = w.global::<Theme>();
        t.set_palette_id(palette_id);
        t.set_primary(c(p.primary));
        t.set_primary_light(c(p.primary_light));
        t.set_primary_dark(c(p.primary_dark));
        t.set_accent(c(p.accent));
        t.set_accent_light(c(p.accent_light));
        t.set_bg_primary(c(p.bg_primary));
        t.set_bg_secondary(c(p.bg_secondary));
        t.set_bg_elevated(c(p.bg_elevated));
        t.set_bg_hover(c(p.bg_hover));
        t.set_text_primary(c(p.text_primary));
        t.set_text_secondary(c(p.text_secondary));
        t.set_text_muted(c(p.text_muted));
    }

    pub(crate) fn save_settings(&self) {
        if let Some(path) = paths::settings_file() {
            let _ = settings::save(&path, &self.settings);
        }
    }

    pub fn toggle_shuffle(&mut self) {
        if self.state.is_room() {
            self.listen_room_shuffle();
            return;
        }
        self.set_shuffle(!self.state.queue.shuffle());
    }

    pub(crate) fn set_shuffle(&mut self, on: bool) {
        self.state.queue.set_shuffle(on);
        if let Some(w) = self.ui() {
            w.set_shuffle(on);
        }
        self.queue_refresh();
    }

    pub fn cycle_repeat(&mut self) {
        if self.state.is_room() {
            self.listen_room_repeat();
            return;
        }
        let (next, ui) = match self.state.queue.repeat() {
            RepeatMode::Off => (RepeatMode::All, 2),
            RepeatMode::All => (RepeatMode::One, 1),
            RepeatMode::One => (RepeatMode::Off, 0),
        };
        self.state.queue.set_repeat(next);
        if let Some(w) = self.ui() {
            w.set_repeat(ui);
        }
    }
}

pub(crate) fn subtitle(p: &Playlist) -> String {
    let date = p.set_list_date.as_deref().map(|d| d.get(..10).unwrap_or(d));
    let count = match p.song_count { 1 => "1 song".to_owned(), n => format!("{n} songs") };
    match date {
        Some(d) => format!("{d} · {count}"),
        None => count,
    }
}

const CREDIT_WORKERS: usize = 4;

/// Fetches credits for `(setlist id, song count)` pairs on a few threads; drops failures.
fn fetch_credits(client: &Client, todo: Vec<(String, usize)>) -> Vec<(String, usize, credits::Credits)> {
    let work = std::sync::Mutex::new(todo);
    let done = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..CREDIT_WORKERS {
            s.spawn(|| loop {
                let Some((id, n)) = work.lock().unwrap().pop() else { break };
                if let Ok(c) = credits::fetch(client, &id) {
                    done.lock().unwrap().push((id, n, c));
                }
            });
        }
    });
    done.into_inner().unwrap()
}

pub(crate) use nk_app::media::artist_line;

pub(crate) fn song_row(s: &Song) -> SongRow {
    SongRow {
        title: s.title.as_str().into(),
        artist: artist_line(s).into(),
        duration: if s.duration_ms == 0 { "–".into() } else { format_duration(s.duration_ms).into() },
        cover: Image::default(),
        playing: false,
    }
}
