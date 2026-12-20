use crate::assets::Logos;
use crate::covers::CoverLoader;
use crate::media_os::{OsMedia, OsMediaCmd};
use crate::phase2_state::{ActiveInput, PendingLocalPlay, Phase2State};
use crate::song_features::{SongInfoState, SongMenuState};
use crate::theme::Colors;
use crate::tray::{self, SystemTray, TrayCmd, TraySnapshot};
use gpui::*;
use nk_audio::dsp::{Gains, PRESETS};
use nk_audio::effects::EffectParams;
use nk_audio::engine::{Engine, EngineHandle, PlayerEvent};
use nk_audio::queue::RepeatMode;
use nk_audio::sink::{AudioSink, CpalSink};
use nk_audio::spectrum::{mirror, Analyzer, BARS};
use nk_audio::tap::Tap;
use nk_core::api::artists::ArtistInfo;
use nk_core::api::explore::{self, Sort as ExploreSort};
use nk_core::api::home::{self, HomeData};
use nk_core::api::http::Client;
use nk_core::api::media::{self, Dashboard, Quote, Range as StatsRange, Soundbite, Video};
use nk_core::api::plays::{self, PlayCounter};
use nk_core::api::radio::{self, RadioState};
use nk_core::artists::{self, Artist};
use nk_core::cache;
use nk_core::catalog::{self, Catalog};
use nk_core::credits::{self, CreditsCache};
use nk_core::discord::{self, Discord, Presence};
use nk_core::lyrics::{self, Lyrics};
use nk_logic::state::LyricsState;
use nk_core::models::{Playlist, Singer, Song};
use nk_core::paths;
use nk_core::search::{SearchIndex, MAX_RESULTS};
use nk_core::settings::{self, Settings};
use nk_core::theme::ThemeMode;
use nk_core::NkError;
use nk_logic::state::{Action, AppState, PagedList};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Setlists,
    Search,
    Artists,
    Explore,
    Library,
    Radio,
    Soundbites,
    Quotes,
    Videos,
    Stats,
    NowPlaying,
    Settings,
    Quiz,
    ListenAlong,
    Profile,
    SongInfo,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SidebarTipAnchor {
    Top(f32),
    Bottom(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundTab {
    Equalizer,
    Effects,
}

pub enum BgMsg {
    CatalogLoaded { catalog: Catalog, elapsed_ms: u128 },
    CatalogError(String),
    CreditsLoaded(CreditsCache),
    ArtistBios(Vec<ArtistInfo>),
    HomeLoaded(HomeData),
    RadioLoaded(Result<RadioState, String>),
    ExplorePage { start: usize, sort: ExploreSort, query: String, items: Result<Vec<Playlist>, String> },
    ExploreDetail { id: String, songs: Result<Vec<Song>, String> },
    SoundbitesLoaded { generation: u64, res: Result<media::Page<Soundbite>, NkError> },
    QuotesLoaded { generation: u64, res: Result<media::Page<Quote>, NkError> },
    VideosLoaded { generation: u64, res: Result<media::Page<Video>, NkError> },
    StatsLoaded { range: StatsRange, data: Result<Dashboard, String> },
    LyricsLoaded { generation: u64, res: Result<Option<Lyrics>, NkError> },
}

pub struct NeuroApp {
    pub client: Client,
    pub engine: EngineHandle,
    pub audio_rx: Receiver<PlayerEvent>,
    pub bg_tx: Sender<BgMsg>,
    pub bg_rx: Receiver<BgMsg>,
    pub tap: Tap,
    pub analyzer: Option<(u32, Analyzer)>,
    pub viz_samples: Vec<f32>,
    pub viz_bars: [f32; BARS],
    pub viz_on: bool,

    pub covers: CoverLoader,
    pub logos: Logos,
    pub settings: Settings,
    pub p2: Phase2State,
    pub os_media: Option<OsMedia>,
    pub os_media_rx: Receiver<OsMediaCmd>,
    pub discord: Option<Discord>,
    pub hwnd: Option<isize>,
    /// For showing and hiding the window where there is no Win32 handle (Linux, macOS).
    pub window_handle: AnyWindowHandle,
    pub pending_window_act: Option<WindowAct>,
    pub tray: Option<SystemTray>,
    pub tray_rx: Receiver<TrayCmd>,
    pub quitting: bool,
    pub startup_instant: Instant,
    pub last_auto_update_check: Option<Instant>,

    // Catalog & browse
    pub catalog: Catalog,
    pub all_songs: Vec<Song>,
    pub search_index: SearchIndex,
    pub search_query: String,
    pub search_results: Vec<usize>,
    pub artists: Vec<Artist>,
    pub artist_bios: Vec<ArtistInfo>,
    pub catalog_loading: bool,
    pub catalog_error: Option<String>,
    pub startup_ms: Option<u128>,

    // Home & Radio
    pub home_data: Option<HomeData>,
    pub home_loading: bool,
    pub radio_state: Option<RadioState>,
    pub radio_loading: bool,
    pub radio_error: Option<String>,
    pub last_radio_poll: Instant,

    // Explore
    pub explore_sort: ExploreSort,
    pub explore_query: String,
    pub explore_items: Vec<Playlist>,
    pub explore_loading: bool,
    pub explore_more: bool,
    pub explore_error: Option<String>,
    pub open_explore: Option<usize>,
    pub explore_detail_songs: Vec<Song>,
    pub explore_detail_loading: bool,
    pub explore_detail_error: Option<String>,

    // Extras (Soundbites, Quotes, Videos, Stats)
    pub soundbites: PagedList<Soundbite>,
    pub soundbites_tag: Option<u8>,
    pub soundbites_query: String,
    pub quotes: PagedList<Quote>,
    pub quotes_character: Option<u8>,
    pub quotes_query: String,
    pub videos: PagedList<Video>,
    pub videos_query: String,
    pub stats_range: StatsRange,
    pub stats_data: Option<Dashboard>,
    pub stats_loading: bool,
    pub stats_error: Option<String>,

    // Navigation & overlays
    pub screen: Screen,
    pub sidebar_collapsed: bool,
    /// When the sidebar was last opened or collapsed, for its animation.
    pub sidebar_moved: Option<Instant>,
    pub sidebar_hover_tip: Option<(String, SidebarTipAnchor)>,
    pub open_setlist: Option<usize>,
    pub open_artist: Option<usize>,
    pub queue_open: bool,
    pub sound_open: bool,
    pub sound_tab: SoundTab,
    pub sleep_open: bool,
    pub np_fullscreen: bool,
    pub song_menu: Option<SongMenuState>,
    pub song_info: SongInfoState,
    pub toast: Option<(String, Instant)>,

    // Playback state
    /// Queue, radio/room source and the engine's current load (from nk-logic).
    pub state: AppState,
    /// The radio's or room's song while one of them plays (the queue is kept meanwhile).
    pub external_song: Option<Song>,
    /// Something is loaded in the engine (false once the queue has finished).
    pub has_track: bool,
    /// When to reconnect a dropped radio stream.
    pub radio_retry_at: Option<Instant>,
    pub playing: bool,
    pub buffering: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub seek_guard: Option<(u64, Instant)>,
    pub play_counter: PlayCounter,
    pub volume: f32,
    pub muted_prev_volume: Option<f32>,
    pub playback_error: Option<String>,

    // Sound DSP & Sleep timer
    pub eq_enabled: bool,
    pub eq_gains: Gains,
    pub crossfade_secs: u8,
    pub effects: EffectParams,
    pub sleep_end: Option<Instant>,
    pub sleep_minutes: u32,
    pub sleep_custom_input: String,
    pub sleep_custom_error: String,
    pub last_sleep_tray_label: Option<String>,

    // Lyrics
    pub lyrics_song_key: Option<String>,
    pub lyrics: LyricsState,
    pub dpi_scale: f32,
    /// How round the window's corners are right now (Linux only, see window_frame.rs).
    pub corners: crate::window_frame::Corners,

    // Theme & Focus
    pub theme_mode: ThemeMode,
    pub root_focus: FocusHandle,
    pub search_focus: FocusHandle,

    // Scroll handles
    pub setlists_scroll: UniformListScrollHandle,
    pub setlist_songs_scroll: UniformListScrollHandle,
    pub search_scroll: UniformListScrollHandle,
    pub artists_scroll: UniformListScrollHandle,
    pub artist_songs_scroll: UniformListScrollHandle,
    pub explore_scroll: UniformListScrollHandle,
    pub explore_songs_scroll: UniformListScrollHandle,
    pub queue_scroll: UniformListScrollHandle,
    pub lyrics_vscroll: ScrollHandle,
    pub quotes_vscroll: ScrollHandle,
    pub chat_vscroll: ScrollHandle,
    pub room_chat_vscroll: ScrollHandle,
    pub soundbites_scroll: UniformListScrollHandle,
    pub videos_scroll: UniformListScrollHandle,

    // Interactive slider bounds
    pub seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub np_seek_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub volume_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub crossfade_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub eq_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    pub bass_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub speed_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub pitch_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub reverb_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl NeuroApp {
    pub fn new(start_time: Instant, window: &Window, cx: &mut Context<Self>) -> Self {
        let client = Client::new();
        let covers = CoverLoader::new(client.clone());
        let logos = Logos::load();
        let saved = paths::settings_file().map(|p| settings::load(&p)).unwrap_or_default();
        let (os_media_tx, os_media_rx) = mpsc::channel();
        let os_media = OsMedia::attach(window, os_media_tx).ok();
        let discord = saved.discord_presence.then(discord::start);
        let hwnd = tray::hwnd_from_window(window);
        crate::motion::set_on(saved.animations);
        if saved.always_on_top {
            if let Some(h) = hwnd {
                tray::set_always_on_top(h, true);
            }
        }
        let (tray_tx, tray_rx) = mpsc::channel();
        let suppress_tray = std::env::var_os("NK_GPUI_SCREEN").is_some() || std::env::var_os("NK_GPUI_NO_TRAY").is_some();
        // Linux desktops without a tray host (plain GNOME) get no tray, so closing quits.
        let suppress_tray = suppress_tray || !nk_logic::platform::tray_host_available();
        let tray = if suppress_tray {
            None
        } else {
            let init_snap = TraySnapshot {
                tooltip: "NeuroKaraoke".to_owned(),
                playing: false,
                can_skip: true,
                close_to_tray: saved.close_to_tray,
                always_on_top: saved.always_on_top,
                sleep_left: None,
            };
            SystemTray::start(init_snap, tray_tx).ok()
        };

        let tap = Tap::default();
        let sink_tap = tap.clone();
        let (engine, audio_rx) = Engine::start(Box::new(move || {
            CpalSink::open_with_tap(Some(sink_tap)).map(|s| Box::new(s) as Box<dyn AudioSink>)
        }));

        let volume = saved.volume.clamp(0.0, 1.0);
        engine.set_volume(volume);
        tap.set_muted(volume <= 0.001);

        let eq_enabled = saved.eq_enabled;
        let eq_gains = saved.eq_gains;
        if eq_enabled {
            engine.set_eq(Some(eq_gains));
        }

        let effects = EffectParams {
            bass: saved.fx_bass,
            speed: saved.fx_speed,
            pitch: saved.fx_pitch,
            reverb: saved.fx_reverb,
        };
        if !effects.is_neutral() {
            engine.set_effects(effects);
        }

        let (bg_tx, bg_rx) = mpsc::channel();
        let eq_bounds = (0..10).map(|_| Rc::new(Cell::new(Bounds::default()))).collect();

        let mut app = Self {
            client,
            engine,
            audio_rx,
            bg_tx,
            bg_rx,
            tap,
            analyzer: None,
            viz_samples: Vec::new(),
            viz_bars: [0.0; BARS],
            viz_on: true,
            covers,
            logos,
            p2: Phase2State::new(),
            os_media,
            os_media_rx,
            discord,
            hwnd,
            tray,
            tray_rx,
            window_handle: window.window_handle(),
            pending_window_act: None,
            quitting: false,
            startup_instant: Instant::now(),
            last_auto_update_check: None,
            theme_mode: saved.theme,
            crossfade_secs: saved.crossfade_secs,
            settings: saved,
            catalog: Catalog::default(),
            all_songs: Vec::new(),
            search_index: SearchIndex::new(&[]),
            search_query: String::new(),
            search_results: Vec::new(),
            artists: Vec::new(),
            artist_bios: Vec::new(),
            catalog_loading: true,
            catalog_error: None,
            startup_ms: None,
            home_data: None,
            home_loading: true,
            radio_state: None,
            radio_loading: true,
            radio_error: None,
            last_radio_poll: Instant::now(),
            explore_sort: ExploreSort::Updated,
            explore_query: String::new(),
            explore_items: Vec::new(),
            explore_loading: false,
            explore_more: true,
            explore_error: None,
            open_explore: None,
            explore_detail_songs: Vec::new(),
            explore_detail_loading: false,
            explore_detail_error: None,
            soundbites: PagedList::default(),
            soundbites_tag: None,
            soundbites_query: String::new(),
            quotes: PagedList::default(),
            quotes_character: None,
            quotes_query: String::new(),
            videos: PagedList::default(),
            videos_query: String::new(),
            stats_range: StatsRange::Today,
            stats_data: None,
            stats_loading: false,
            stats_error: None,
            screen: Screen::Home,
            sidebar_collapsed: false,
            sidebar_moved: None,
            sidebar_hover_tip: None,
            open_setlist: None,
            open_artist: None,
            queue_open: false,
            sound_open: false,
            sound_tab: SoundTab::Equalizer,
            sleep_open: false,
            np_fullscreen: false,
            song_menu: None,
            song_info: SongInfoState::default(),
            toast: None,
            state: AppState::default(),
            external_song: None,
            has_track: false,
            radio_retry_at: None,
            playing: false,
            buffering: false,
            position_ms: 0,
            duration_ms: 0,
            seek_guard: None,
            play_counter: PlayCounter::default(),
            volume,
            muted_prev_volume: None,
            playback_error: None,
            eq_enabled,
            eq_gains,
            effects,
            sleep_end: None,
            sleep_minutes: 0,
            sleep_custom_input: String::new(),
            sleep_custom_error: String::new(),
            last_sleep_tray_label: None,
            lyrics_song_key: None,
            lyrics: LyricsState::default(),
            dpi_scale: window.scale_factor().clamp(1.0, 2.5),
            corners: Default::default(),
            root_focus: cx.focus_handle(),
            search_focus: cx.focus_handle(),
            setlists_scroll: UniformListScrollHandle::new(),
            setlist_songs_scroll: UniformListScrollHandle::new(),
            search_scroll: UniformListScrollHandle::new(),
            artists_scroll: UniformListScrollHandle::new(),
            artist_songs_scroll: UniformListScrollHandle::new(),
            explore_scroll: UniformListScrollHandle::new(),
            explore_songs_scroll: UniformListScrollHandle::new(),
            queue_scroll: UniformListScrollHandle::new(),
            lyrics_vscroll: ScrollHandle::new(),
            quotes_vscroll: ScrollHandle::new(),
            chat_vscroll: ScrollHandle::new(),
            room_chat_vscroll: ScrollHandle::new(),
            soundbites_scroll: UniformListScrollHandle::new(),
            videos_scroll: UniformListScrollHandle::new(),
            seek_bounds: Rc::new(Cell::new(Bounds::default())),
            np_seek_bounds: Rc::new(Cell::new(Bounds::default())),
            volume_bounds: Rc::new(Cell::new(Bounds::default())),
            crossfade_bounds: Rc::new(Cell::new(Bounds::default())),
            eq_bounds,
            bass_bounds: Rc::new(Cell::new(Bounds::default())),
            speed_bounds: Rc::new(Cell::new(Bounds::default())),
            pitch_bounds: Rc::new(Cell::new(Bounds::default())),
            reverb_bounds: Rc::new(Cell::new(Bounds::default())),
        };

        app.start_catalog_load(start_time);
        app.start_home_load();
        app.start_radio_fetch();
        app.restore_session();
        app.init_bandle_guest();
        app.start_instance_listener();
        app.init_install_and_update();
        app.apply_start_screen_env();
        app.refresh_tray();
        app.start_poll_loop(cx);
        app
    }

    pub fn cover_px(&self, logical_px: u32) -> u32 {
        ((logical_px as f32) * self.dpi_scale.clamp(1.0, 2.5)).round() as u32
    }

    fn apply_start_screen_env(&mut self) {
        let Ok(val) = std::env::var("NK_GPUI_SCREEN") else { return };
        match val.as_str() {
            "setlists" => self.screen = Screen::Setlists,
            "setlist0" => {
                self.screen = Screen::Setlists;
                self.open_setlist = Some(0);
            }
            "search" => {
                self.screen = Screen::Search;
                self.p2.active_input = ActiveInput::Search;
            }
            "artists" => self.screen = Screen::Artists,
            "explore" => {
                self.screen = Screen::Explore;
                self.load_explore_page(true);
            }
            "radio" => {
                self.screen = Screen::Radio;
                self.chat_toggle();
            }
            "listen" => {
                self.screen = Screen::ListenAlong;
                self.fetch_listen_rooms();
            }
            "quiz" => {
                self.screen = Screen::Quiz;
                self.quiz_enter();
            }
            "library" => self.screen = Screen::Library,
            "profile" => {
                self.screen = Screen::Profile;
                self.p2.selected_badge = Some(0);
            }
            "quotes" => {
                self.screen = Screen::Quotes;
                self.load_quotes();
            }
            "stats" => {
                self.screen = Screen::Stats;
                self.load_stats();
            }
            "settings" => self.screen = Screen::Settings,
            "bug" => self.open_bug_report(),
            "sleep" => {
                self.screen = Screen::Settings;
                self.sleep_open = true;
                self.p2.active_input = ActiveInput::SleepCustom;
            }
            "sound" => {
                self.screen = Screen::Home;
                self.sound_open = true;
            }
            "soundbites" => {
                self.screen = Screen::Soundbites;
                self.load_soundbites();
            }
            "videos" => {
                self.screen = Screen::Videos;
                self.load_videos();
            }
            "collapsed" => {
                self.screen = Screen::Home;
                self.sidebar_collapsed = true;
            }
            "queue" => {
                self.screen = Screen::Home;
                self.queue_open = true;
            }
            _ => {}
        }
    }

    pub fn save_settings(&mut self) {
        self.settings.volume = self.volume;
        self.settings.theme = self.theme_mode;
        self.settings.eq_enabled = self.eq_enabled;
        self.settings.eq_gains = self.eq_gains;
        self.settings.crossfade_secs = self.crossfade_secs;
        self.settings.fx_bass = self.effects.bass;
        self.settings.fx_speed = self.effects.speed;
        self.settings.fx_pitch = self.effects.pitch;
        self.settings.fx_reverb = self.effects.reverb;
        if let Some(path) = paths::settings_file() {
            let _ = settings::save(&path, &self.settings);
        }
    }

    pub fn navigate(&mut self, screen: Screen, window: &mut Window) {
        if self.screen == Screen::Quiz && screen != Screen::Quiz {
            self.quiz_leave();
        }
        self.screen = screen;
        self.np_fullscreen = false;
        self.sleep_open = false;
        self.p2.user_menu_open = false;
        if screen == Screen::Setlists {
            self.open_setlist = None;
        } else if screen == Screen::Artists {
            self.open_artist = None;
        } else if screen == Screen::Explore {
            self.open_explore = None;
            if self.explore_items.is_empty() && !self.explore_loading {
                self.load_explore_page(true);
            }
        } else if screen == Screen::Search {
            self.p2.active_input = ActiveInput::Search;
            self.search_focus.focus(window);
        } else if screen == Screen::Radio {
            self.start_radio_fetch();
        } else if screen == Screen::Soundbites && self.soundbites.items.is_empty() && !self.soundbites.loading {
            self.load_soundbites();
        } else if screen == Screen::Quotes && self.quotes.items.is_empty() && !self.quotes.loading {
            self.load_quotes();
        } else if screen == Screen::Videos && self.videos.items.is_empty() && !self.videos.loading {
            self.load_videos();
        } else if screen == Screen::Stats && self.stats_data.is_none() && !self.stats_loading {
            self.load_stats();
        } else if screen == Screen::ListenAlong {
            if self.p2.listen_rooms.is_empty() && !self.p2.listen_loading && self.p2.listen_room.is_none() {
                self.fetch_listen_rooms();
            }
        } else if screen == Screen::Quiz {
            self.quiz_enter();
        } else if screen == Screen::Profile {
            if self.p2.signed_in() && self.p2.profile.is_none() && !self.p2.profile_loading {
                self.refresh_profile();
            }
        } else if screen == Screen::Library && !self.p2.signed_in() {
            self.p2.active_input = ActiveInput::LoginUser;
        }
        self.sync_tap();
    }

    pub fn start_catalog_load(&mut self, start_time: Instant) {
        self.catalog_loading = true;
        self.catalog_error = None;
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-catalog".into()).spawn(move || {
            let credits_file = paths::credits_cache_file();
            let mut credits = credits_file
                .as_deref()
                .and_then(cache::read)
                .map(|b| CreditsCache::from_bytes(&b))
                .unwrap_or_default();
            let todo_for = |c: &Catalog, cr: &CreditsCache| -> Vec<(String, usize)> {
                let missing = cr.missing(c);
                c.setlists
                    .iter()
                    .filter(|p| missing.contains(&p.id))
                    .map(|p| (p.id.clone(), p.songs.len()))
                    .collect()
            };
            let mut pending: Vec<(String, usize)> = Vec::new();
            let mut cached: Option<Catalog> = None;
            if let Some(path) = paths::catalog_cache_file() {
                if let Some(bytes) = cache::read(&path) {
                    if let Ok(mut cat) = catalog::from_bytes(&bytes) {
                        cat.apply_credits(&credits);
                        pending = todo_for(&cat, &credits);
                        let _ = tx.send(BgMsg::CatalogLoaded {
                            catalog: cat.clone(),
                            elapsed_ms: start_time.elapsed().as_millis(),
                        });
                        cached = Some(cat);
                    }
                }
            }
            match catalog::fetch_bytes(&client) {
                Ok(bytes) => {
                    if let Ok(mut fresh) = catalog::from_bytes(&bytes) {
                        fresh.apply_credits(&credits);
                        pending = todo_for(&fresh, &credits);
                        if let Some(path) = paths::catalog_cache_file() {
                            let _ = cache::write_atomic(&path, &bytes);
                        }
                        if !cached.as_ref().is_some_and(|c| c.same_content(&fresh)) {
                            let _ = tx.send(BgMsg::CatalogLoaded {
                                catalog: fresh,
                                elapsed_ms: start_time.elapsed().as_millis(),
                            });
                        }
                    }
                }
                Err(e) => {
                    if cached.is_none() {
                        let _ = tx.send(BgMsg::CatalogError(e.to_string()));
                    }
                }
            }
            if let Ok(bios) = nk_core::api::artists::fetch(&client) {
                let _ = tx.send(BgMsg::ArtistBios(bios));
            }
            if !pending.is_empty() {
                let work = std::sync::Mutex::new(pending);
                let done = std::sync::Mutex::new(Vec::new());
                std::thread::scope(|s| {
                    for _ in 0..4 {
                        s.spawn(|| loop {
                            let Some((id, n)) = work.lock().unwrap().pop() else { break };
                            if let Ok(c) = credits::fetch(&client, &id) {
                                done.lock().unwrap().push((id, n, c));
                            }
                        });
                    }
                });
                let fetched = done.into_inner().unwrap();
                if !fetched.is_empty() {
                    for (id, n, c) in fetched {
                        credits.insert(&id, n, c);
                    }
                    if let Some(f) = &credits_file {
                        let _ = cache::write_atomic(f, &credits.to_bytes());
                    }
                    let _ = tx.send(BgMsg::CreditsLoaded(credits));
                }
            }
        });
    }

    pub fn start_home_load(&mut self) {
        self.home_loading = true;
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-home".into()).spawn(move || {
            let _ = tx.send(BgMsg::HomeLoaded(home::fetch(&client)));
        });
    }

    pub fn start_radio_fetch(&mut self) {
        self.radio_loading = self.radio_state.is_none();
        self.last_radio_poll = Instant::now();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-radio".into()).spawn(move || {
            let _ = tx.send(BgMsg::RadioLoaded(radio::fetch(&client).map_err(|e| e.to_string())));
        });
    }

    pub fn load_explore_page(&mut self, reset: bool) {
        if reset {
            self.explore_items.clear();
            self.explore_more = true;
            self.explore_error = None;
            self.explore_loading = false;
        }
        if self.explore_loading || !self.explore_more {
            return;
        }
        self.explore_loading = true;
        let start = self.explore_items.len();
        let sort = self.explore_sort;
        let query = self.explore_query.trim().to_owned();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-explore".into()).spawn(move || {
            let res = explore::fetch_page(&client, start, &query, sort).map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::ExplorePage { start, sort, query, items: res });
        });
    }

    pub fn open_explore_playlist(&mut self, idx: usize) {
        let Some(pl) = self.explore_items.get(idx) else { return };
        let id = pl.id.clone();
        self.open_explore = Some(idx);
        self.explore_detail_songs.clear();
        self.explore_detail_loading = true;
        self.explore_detail_error = None;
        self.p2.explore_pl_search.clear();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-exdet".into()).spawn(move || {
            let songs = explore::fetch_detail(&client, &id).map_err(|e| e.to_string());
            let _ = tx.send(BgMsg::ExploreDetail { id, songs });
        });
    }

    pub fn load_soundbites(&mut self) {
        self.load_soundbites_page(true);
    }

    /// `reset`: a new search or filter (first page); otherwise the next page, if there is one.
    pub fn load_soundbites_page(&mut self, reset: bool) {
        let (generation, page) = if reset {
            self.soundbites.reset();
            self.soundbites.request()
        } else {
            let Some(next) = self.soundbites.begin_more() else { return };
            next
        };
        let tag_str = self.soundbites_tag.map(media::soundbite_tag_label);
        let query = self.soundbites_query.trim().to_owned();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-sb".into()).spawn(move || {
            let res = media::fetch_soundbites(&client, page, tag_str, &query);
            let _ = tx.send(BgMsg::SoundbitesLoaded { generation, res });
        });
    }

    pub fn load_quotes(&mut self) {
        self.load_quotes_page(true);
    }

    pub fn load_quotes_page(&mut self, reset: bool) {
        let (generation, page) = if reset {
            self.quotes.reset();
            self.quotes.request()
        } else {
            let Some(next) = self.quotes.begin_more() else { return };
            next
        };
        let ch = self.quotes_character;
        let query = self.quotes_query.trim().to_owned();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-quotes".into()).spawn(move || {
            let res = media::fetch_quotes(&client, page, ch, &query);
            let _ = tx.send(BgMsg::QuotesLoaded { generation, res });
        });
    }

    pub fn load_videos(&mut self) {
        self.load_videos_page(true);
    }

    pub fn load_videos_page(&mut self, reset: bool) {
        let (generation, page) = if reset {
            self.videos.reset();
            self.videos.request()
        } else {
            let Some(next) = self.videos.begin_more() else { return };
            next
        };
        let query = self.videos_query.trim().to_owned();
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-videos".into()).spawn(move || {
            let res = media::fetch_videos(&client, page, &query);
            let _ = tx.send(BgMsg::VideosLoaded { generation, res });
        });
    }

    pub fn load_stats(&mut self) {
        self.stats_loading = true;
        let range = self.stats_range;
        let client = self.client.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-stats".into()).spawn(move || {
            let res = client
                .get_json(&media::dashboard_url(range))
                .map_err(|e| e.to_string())
                .and_then(|v| media::parse_dashboard(&v).ok_or_else(|| "Invalid stats payload".to_owned()));
            let _ = tx.send(BgMsg::StatsLoaded { range, data: res });
        });
    }

    fn start_poll_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            loop {
                let fast = this.read_with(cx, |app, _| app.viz_active()).unwrap_or(false);
                let interval = if fast { Duration::from_millis(16) } else { Duration::from_millis(45) };
                cx.background_executor().timer(interval).await;
                let ok = this
                    .update(cx, |app, cx| {
                        let mut dirty = false;
                        dirty |= app.poll_audio();
                        dirty |= app.poll_bg();
                        dirty |= app.poll_phase2();
                        dirty |= app.poll_tray(cx);
                        dirty |= app.covers.poll();
                        dirty |= app.tick_visualizer();
                        dirty |= app.tick_sleep_timer();
                        dirty |= app.tick_radio_retry();
                        app.listen_tick();
                        dirty |= app.chat_tick();
                        dirty |= app.tick_toast();
                        if (app.p2.chat_open || app.p2.listen_room.is_some()) && app.covers.has_animated_emotes() {
                            dirty = true;
                        }
                        if app.screen == Screen::Quiz {
                            app.quiz_poll();
                            dirty = true;
                        } else if app.quiz_poll() {
                            dirty = true;
                        }
                        app.tick_auto_update();
                        if let Some(act) = app.pending_window_act.take() {
                            let handle = app.window_handle;
                            cx.defer(move |cx| apply_window_act(handle, act, cx));
                        }
                        if app.quitting {
                            app.tray = None;
                            app.discord = None;
                            cx.quit();
                            return;
                        }
                        if (app.state.is_radio() || app.screen == Screen::Radio || app.screen == Screen::Home)
                            && app.last_radio_poll.elapsed() > Duration::from_secs(15)
                        {
                            app.start_radio_fetch();
                        }
                        if dirty {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn viz_active(&self) -> bool {
        self.viz_on && self.screen == Screen::NowPlaying && self.playing
    }

    pub fn sync_tap(&mut self) {
        let active = self.viz_active();
        self.tap.set_enabled(active);
        if !active {
            self.tap.clear();
            self.viz_bars = [0.0; BARS];
        }
    }

    fn tick_visualizer(&mut self) -> bool {
        if !self.viz_active() {
            return false;
        }
        let rate = self.tap.rate();
        if rate == 0 {
            return false;
        }
        if self.analyzer.as_ref().is_none_or(|(r, _)| *r != rate) {
            self.analyzer = Some((rate, Analyzer::new(rate)));
        }
        self.tap.snapshot(&mut self.viz_samples);
        let Some((_, analyzer)) = self.analyzer.as_mut() else { return false };
        let bars = mirror(&analyzer.bands(&self.viz_samples));
        let mut changed = false;
        for i in 0..BARS {
            if (self.viz_bars[i] - bars[i]).abs() > 0.002 {
                self.viz_bars[i] = bars[i];
                changed = true;
            }
        }
        changed
    }

    fn tick_sleep_timer(&mut self) -> bool {
        let Some(end) = self.sleep_end else { return false };
        if Instant::now() >= end {
            self.sleep_end = None;
            self.sleep_minutes = 0;
            self.last_sleep_tray_label = None;
            if self.playing {
                self.engine.pause();
                self.playing = false;
                self.discord_refresh();
                self.sync_tap();
            }
            self.refresh_tray();
            return true;
        }
        let label = self.sleep_left_label();
        let next_opt = (!label.is_empty()).then_some(label);
        if next_opt != self.last_sleep_tray_label {
            self.last_sleep_tray_label = next_opt;
            self.refresh_tray();
            return true;
        }
        false
    }

    pub fn sleep_left_label(&self) -> String {
        let Some(end) = self.sleep_end else { return String::new() };
        let rem = end.saturating_duration_since(Instant::now()).as_secs();
        if rem == 0 {
            return String::new();
        }
        let mins = rem.div_ceil(60);
        match (mins / 60, mins % 60) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        }
    }

    pub fn set_sleep_minutes(&mut self, mins: u64) {
        if mins == 0 {
            self.sleep_end = None;
            self.sleep_minutes = 0;
            self.last_sleep_tray_label = None;
        } else {
            self.sleep_end = Some(Instant::now() + Duration::from_secs(mins * 60));
            self.sleep_minutes = mins as u32;
            let lbl = self.sleep_left_label();
            self.last_sleep_tray_label = (!lbl.is_empty()).then_some(lbl);
        }
        self.sleep_custom_error.clear();
        self.sleep_custom_input.clear();
        self.sleep_open = false;
        if self.p2.active_input == ActiveInput::SleepCustom {
            self.p2.active_input = ActiveInput::None;
        }
        self.refresh_tray();
    }

    pub fn submit_sleep_custom(&mut self) {
        let t = self.sleep_custom_input.trim();
        if t.is_empty() {
            self.sleep_custom_error = "Type how many minutes.".to_owned();
            return;
        }
        match t.parse::<u32>() {
            Ok(m) if (1..=600).contains(&m) => {
                self.set_sleep_minutes(m as u64);
            }
            Ok(_) => {
                self.sleep_custom_error = "Between 1 and 600 minutes.".to_owned();
            }
            Err(_) if t.parse::<u64>().is_ok() => {
                self.sleep_custom_error = "Between 1 and 600 minutes.".to_owned();
            }
            Err(_) => {
                self.sleep_custom_error = "Whole minutes only, like 25.".to_owned();
            }
        }
    }

    pub fn should_hide_to_tray_on_close(&self) -> bool {
        !self.quitting && self.settings.close_to_tray && self.tray.is_some()
    }

    pub fn hide_to_tray(&mut self) {
        match self.hwnd {
            Some(h) => tray::hide_window(h),
            None => self.pending_window_act = Some(WindowAct::Hide),
        }
    }

    pub fn show_from_tray(&mut self) {
        match self.hwnd {
            Some(h) => tray::show_window(h),
            None => self.pending_window_act = Some(WindowAct::Show),
        }
    }

    pub fn set_always_on_top(&mut self, on: bool) {
        self.settings.always_on_top = on;
        self.save_settings();
        if let Some(h) = self.hwnd {
            tray::set_always_on_top(h, on);
        }
        self.refresh_tray();
    }

    pub fn set_close_to_tray(&mut self, on: bool) {
        self.settings.close_to_tray = on;
        self.save_settings();
        self.refresh_tray();
    }

    pub fn set_animations(&mut self, on: bool) {
        self.settings.animations = on;
        crate::motion::set_on(on);
        self.save_settings();
    }

    pub fn collapse_sidebar(&mut self, on: bool) {
        self.sidebar_collapsed = on;
        self.sidebar_moved = Some(Instant::now());
    }

    /// Changes whenever another page shows, also for a playlist opened inside a screen.
    pub fn page_id(&self) -> SharedString {
        let inner = match self.screen {
            Screen::Setlists => self.open_setlist.map(|i| i.to_string()),
            Screen::Explore => self.open_explore.map(|i| i.to_string()),
            Screen::Library => self.p2.open_lib_playlist.clone(),
            Screen::ListenAlong => (self.p2.listen_room.is_some() && self.p2.listen_viewing_room).then(|| "room".to_owned()),
            _ => None,
        };
        format!("page-{:?}-{}", self.screen, inner.unwrap_or_default()).into()
    }

    pub fn set_auto_update_check(&mut self, on: bool) {
        self.settings.auto_update_check = on;
        self.save_settings();
    }

    pub fn refresh_tray(&self) {
        let now_song = self.now_song();
        let win_title = match now_song {
            Some(s) => {
                let art = crate::widgets::artist_line(s);
                if art.is_empty() {
                    format!("{} — NeuroKaraoke", s.title)
                } else {
                    format!("{} — {} — NeuroKaraoke", s.title, art)
                }
            }
            None => "NeuroKaraoke".to_owned(),
        };
        if let Some(h) = self.hwnd {
            tray::set_window_title(h, &win_title);
        }
        if let Some(t) = self.tray.as_ref() {
            let tooltip = match now_song {
                Some(s) => format!("{} — NeuroKaraoke", s.title),
                None => "NeuroKaraoke".to_owned(),
            };
            let sleep_lbl = self.sleep_left_label();
            t.update(TraySnapshot {
                tooltip,
                playing: self.playing,
                can_skip: !self.state.is_radio() && (!self.state.is_room() || self.listen_controls().can_play_now),
                close_to_tray: self.settings.close_to_tray,
                always_on_top: self.settings.always_on_top,
                sleep_left: (!sleep_lbl.is_empty()).then_some(sleep_lbl),
            });
        }
    }

    fn poll_tray(&mut self, cx: &mut Context<Self>) -> bool {
        let mut dirty = false;
        while let Ok(cmd) = self.tray_rx.try_recv() {
            dirty = true;
            match cmd {
                TrayCmd::ToggleWindow => match self.hwnd {
                    Some(h) => tray::toggle_window(h),
                    None => self.pending_window_act = Some(WindowAct::Toggle),
                },
                TrayCmd::PlayPause => self.toggle_play_pause(),
                TrayCmd::Next => self.play_next(),
                TrayCmd::Previous => self.play_previous(),
                TrayCmd::Sleep(mins) => self.set_sleep_minutes(mins),
                TrayCmd::ToggleAlwaysOnTop => self.set_always_on_top(!self.settings.always_on_top),
                TrayCmd::ToggleCloseToTray => self.set_close_to_tray(!self.settings.close_to_tray),
                TrayCmd::Quit => {
                    self.quitting = true;
                    self.discord = None;
                    self.tray = None;
                    self.engine.quit();
                    cx.quit();
                    return false;
                }
            }
        }
        dirty
    }

    fn tick_auto_update(&mut self) {
        if !self.settings.auto_update_check || std::env::var_os("NK_GPUI_SCREEN").is_some() {
            return;
        }
        let due = match self.last_auto_update_check {
            None => self.startup_instant.elapsed() >= Duration::from_secs(10),
            Some(prev) => prev.elapsed() >= Duration::from_secs(24 * 60 * 60),
        };
        if due {
            self.last_auto_update_check = Some(Instant::now());
            self.check_for_updates_ex(false);
        }
    }

    fn poll_audio(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.audio_rx.try_recv() {
            if ev.id() != self.state.current_id {
                continue;
            }
            dirty = true;
            // In a room the room decides what plays next; a leader asks it to move on.
            if self.state.is_room() {
                match &ev {
                    PlayerEvent::Ended { .. } => {
                        self.listen_on_ended();
                        self.refresh_tray();
                        self.sync_tap();
                        continue;
                    }
                    PlayerEvent::Error { message, .. } => {
                        let message = message.clone();
                        self.listen_on_error(&message);
                        continue;
                    }
                    PlayerEvent::Playing { .. } => {
                        self.listen_on_engine_ready(None);
                    }
                    PlayerEvent::Position { ms, .. } => {
                        if self.listen_on_engine_ready(Some(*ms)) {
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            let error = match &ev {
                PlayerEvent::Error { message, .. } => Some(message.clone()),
                _ => None,
            };
            match self.state.on_event(&ev) {
                Action::None => {}
                Action::Reconnect(delay) => {
                    self.buffering = true;
                    self.radio_retry_at = Some(Instant::now() + delay);
                    self.show_toast("Reconnecting…");
                }
                Action::Advance(None) if self.state.is_radio() => {
                    self.player_stopped();
                    self.show_toast("Radio connection lost.");
                    self.playback_error = Some("Lost the radio stream. Press play to try again.".into());
                }
                Action::Advance(Some(_)) => {
                    self.load_current_track(false);
                    if let Some(message) = error {
                        self.playback_error = Some(format!("Skipped: {message}"));
                    }
                }
                Action::Advance(None) => {
                    // The queue finished (or every song in it failed).
                    self.has_track = false;
                    self.player_stopped();
                    self.playback_error = error;
                }
                Action::Update => self.on_player_update(ev),
            }
        }
        dirty
    }

    /// Playback stopped by itself (end of queue, lost stream, room song ended).
    fn player_stopped(&mut self) {
        self.buffering = false;
        self.playing = false;
        if let Some(m) = self.os_media.as_mut() {
            m.set_playback(false, None);
        }
        self.discord_refresh();
        self.refresh_tray();
        self.sync_tap();
    }

    fn on_player_update(&mut self, ev: PlayerEvent) {
        let external = self.state.is_external();
        match ev {
            PlayerEvent::Loading { .. } => {
                self.buffering = true;
                self.playback_error = None;
            }
            PlayerEvent::Playing { .. } => {
                self.buffering = false;
                self.playing = true;
                self.playback_error = None;
                if let Some(m) = self.os_media.as_mut() {
                    m.set_playback(true, (!self.state.is_radio()).then_some(self.position_ms));
                }
                self.discord_refresh();
                self.refresh_tray();
                self.sync_tap();
            }
            PlayerEvent::Paused { .. } => {
                self.buffering = false;
                self.playing = false;
                if let Some(m) = self.os_media.as_mut() {
                    m.set_playback(false, (!self.state.is_radio()).then_some(self.position_ms));
                }
                self.discord_refresh();
                self.refresh_tray();
                self.sync_tap();
            }
            PlayerEvent::Position { id, ms, duration_ms } => {
                if let Some((target, until)) = self.seek_guard {
                    let near = (ms as i64 - target as i64).abs() < 1_500;
                    if near || Instant::now() >= until {
                        self.seek_guard = None;
                    } else {
                        return;
                    }
                }
                self.buffering = false;
                self.position_ms = ms;
                if let Some(d) = duration_ms.filter(|&d| d > 0) {
                    self.duration_ms = d;
                }
                // Play counts and listening rewards: queue songs the server knows, after 30 s.
                if !external && self.has_track {
                    if let Some(song_id) =
                        self.state.queue.current().filter(|s| !s.is_soundbite()).and_then(|s| s.server_id.clone())
                    {
                        if self.play_counter.due(id, ms) {
                            let client = self.client.clone();
                            let who = self.p2.who();
                            let _ = std::thread::Builder::new().name("nk-gpui-playcnt".into()).spawn(move || {
                                let _ = plays::report_play(&client, &song_id, &who);
                            });
                        }
                    }
                }
                if self.playing {
                    let fade_ms = self.crossfade_secs as u64 * 1000;
                    if self.state.crossfade_due(ms, self.duration_ms, fade_ms).is_some() {
                        self.load_current_track_with(true, true);
                    }
                }
            }
            PlayerEvent::Ended { .. } => self.player_stopped(),
            PlayerEvent::Error { message, .. } => {
                self.player_stopped();
                self.playback_error = Some(message);
            }
        }
    }

    /// A dropped radio stream reconnects after a short wait (see `Action::Reconnect`).
    fn tick_radio_retry(&mut self) -> bool {
        let Some(at) = self.radio_retry_at else { return false };
        if Instant::now() < at {
            return false;
        }
        self.radio_retry_at = None;
        if self.state.is_radio() {
            self.load_current_track(false);
        }
        true
    }

    fn poll_bg(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(msg) = self.bg_rx.try_recv() {
            dirty = true;
            match msg {
                BgMsg::CatalogLoaded { catalog, elapsed_ms, .. } => {
                    self.catalog = catalog;
                    self.catalog_loading = false;
                    self.catalog_error = None;
                    if self.startup_ms.is_none() {
                        self.startup_ms = Some(elapsed_ms);
                    }
                    self.rebuild_indices();
                    if std::env::var("NK_GPUI_SCREEN").as_deref() == Ok("songinfo") && self.screen != Screen::SongInfo {
                        if let Some(song) = self.all_songs.iter().find(|s| s.server_id.is_some()).cloned() {
                            self.open_song_info(song);
                        }
                    }
                }
                BgMsg::CatalogError(err) => {
                    self.catalog_loading = false;
                    self.catalog_error = Some(err);
                }
                BgMsg::CreditsLoaded(credits) => {
                    self.catalog.apply_credits(&credits);
                    self.rebuild_indices();
                    if std::env::var("NK_GPUI_SCREEN").as_deref() == Ok("songinfo") && self.screen != Screen::SongInfo {
                        if let Some(song) = self.all_songs.iter().find(|s| s.server_id.is_some()).cloned() {
                            self.open_song_info(song);
                        }
                    }
                }
                BgMsg::ArtistBios(bios) => {
                    self.artist_bios = bios;
                    let song_refs: Vec<&Song> = self.all_songs.iter().collect();
                    self.artists = artists::group(&song_refs, &self.artist_bios);
                }
                BgMsg::HomeLoaded(data) => {
                    self.home_data = Some(data);
                    self.home_loading = false;
                }
                BgMsg::RadioLoaded(res) => {
                    self.radio_loading = false;
                    match res {
                        Ok(state) => {
                            if self.state.is_radio() {
                                if let Some(ref cur) = state.current {
                                    let mut song = cur.to_song();
                                    song.audio_url = radio::stream_url().to_owned();
                                    let changed = self
                                        .external_song
                                        .as_ref()
                                        .is_none_or(|old| old.title != song.title || old.artist != song.artist);
                                    if changed {
                                        self.external_song = Some(song.clone());
                                        if let Some(m) = self.os_media.as_mut() {
                                            m.set_song(Some(&song));
                                            m.set_playback(self.playing, None);
                                        }
                                        self.discord_refresh();
                                        self.fetch_lyrics_for(&song);
                                    }
                                }
                            }
                            self.radio_state = Some(state);
                            self.radio_error = None;
                        }
                        Err(e) => {
                            self.radio_error = Some(e);
                        }
                    }
                }
                BgMsg::ExplorePage { start, sort, query, items } => {
                    if sort == self.explore_sort
                        && query == self.explore_query.trim()
                        && start == self.explore_items.len()
                    {
                        self.explore_loading = false;
                        match items {
                            Ok(mut list) => {
                                self.explore_more = list.len() >= explore::PAGE_SIZE;
                                self.explore_items.append(&mut list);
                                self.explore_error = None;
                            }
                            Err(e) => self.explore_error = Some(format!("Couldn't load playlists: {e}")),
                        }
                    }
                }
                BgMsg::ExploreDetail { id, songs } => {
                    if self.open_explore.and_then(|i| self.explore_items.get(i)).is_some_and(|p| p.id == id) {
                        self.explore_detail_loading = false;
                        match songs {
                            Ok(list) => self.explore_detail_songs = list,
                            Err(e) => self.explore_detail_error = Some(e),
                        }
                    }
                }
                BgMsg::SoundbitesLoaded { generation, res } => {
                    self.soundbites.on_page(generation, res);
                }
                BgMsg::QuotesLoaded { generation, res } => {
                    self.quotes.on_page(generation, res);
                }
                BgMsg::VideosLoaded { generation, res } => {
                    self.videos.on_page(generation, res);
                }
                BgMsg::StatsLoaded { range, data } => {
                    if range == self.stats_range {
                        self.stats_loading = false;
                        match data {
                            Ok(d) => {
                                self.stats_data = Some(d);
                                self.stats_error = None;
                            }
                            Err(e) => self.stats_error = Some(e),
                        }
                    }
                }
                BgMsg::LyricsLoaded { generation, res } => {
                    self.lyrics.on_result(generation, res);
                }
            }
        }
        dirty
    }

    fn rebuild_indices(&mut self) {
        let refs = self.catalog.all_songs();
        self.all_songs = refs.into_iter().cloned().collect();
        let song_refs: Vec<&Song> = self.all_songs.iter().collect();
        self.search_index = SearchIndex::new(&song_refs);
        self.search_results = self.search_index.query(&self.search_query, MAX_RESULTS);
        self.artists = artists::group(&song_refs, &self.artist_bios);
    }

    pub fn current_singer(&self) -> Singer {
        self.now_song().map(|s| s.singer).unwrap_or(Singer::Neuro)
    }

    pub fn colors(&self) -> Colors {
        Colors::from_mode(self.theme_mode, self.current_singer())
    }

    /// The song the player bar shows: the radio's or the room's while one of them plays, else the
    /// queue's current song.
    pub fn now_song(&self) -> Option<&Song> {
        if self.state.is_external() {
            self.external_song.as_ref()
        } else {
            self.state.queue.current()
        }
    }

    /// The radio title when nothing is on air: offline (server says so, or it can't be reached).
    pub fn radio_idle_title(&self) -> &'static str {
        let offline = self.radio_state.as_ref().map_or(self.radio_error.is_some(), |r| r.offline);
        if offline { "Radio offline" } else { "NeuroKaraoke Radio" }
    }

    pub fn live_radio(&self) -> bool {
        self.state.is_radio()
    }

    pub fn play_list(&mut self, songs: Vec<Song>, start: usize) {
        if songs.is_empty() {
            return;
        }
        if self.p2.room.joined && !self.listen_before_local_play(PendingLocalPlay::List(songs.clone(), start)) {
            return;
        }
        if self.state.play_list(songs, start).is_some() {
            self.external_song = None;
            self.radio_retry_at = None;
            self.load_current_track(false);
        }
    }

    /// The Radio screen's Stop: leave radio mode and give the player bar back to the queue.
    pub fn radio_stop(&mut self) {
        self.engine.stop();
        self.state.detach();
        self.state.stop_radio();
        self.radio_retry_at = None;
        self.external_song = None;
        self.has_track = false;
        self.player_stopped();
    }

    /// Live radio. The queue stays as it was, to pick up again afterwards.
    pub fn play_radio(&mut self) {
        if !self.listen_before_local_play(PendingLocalPlay::Radio) {
            return;
        }
        let mut song = self
            .radio_state
            .as_ref()
            .and_then(|r| r.current.as_ref())
            .map(|c| c.to_song())
            .unwrap_or_else(|| Song {
                title: "NeuroKaraoke Radio".into(),
                artist: "24/7 Live Stream".into(),
                ..Default::default()
            });
        song.audio_url = self.state.start_radio();
        self.external_song = Some(song);
        self.radio_retry_at = None;
        self.load_current_track(false);
    }

    /// Adds a song after the current one or at the end; starts it when nothing is left to play.
    /// Never interrupts the radio or a room.
    pub fn enqueue_song(&mut self, song: Song, play_next: bool) {
        if self.state.enqueue(song, play_next, self.has_track).is_some() {
            self.load_current_track(false);
        }
    }

    /// Plays the queue's item `index` (a click in the queue panel); leaves the radio.
    pub fn play_queued(&mut self, index: usize) {
        if self.p2.room.joined {
            return;
        }
        if self.state.play_queued(index).is_some() {
            self.external_song = None;
            self.radio_retry_at = None;
            self.load_current_track(false);
        }
    }

    pub fn load_current_track(&mut self, allow_crossfade: bool) {
        self.load_current_track_with(allow_crossfade, true);
    }

    /// Loads `now_song()` into the engine; fades into it when `allow_crossfade`, crossfade is on
    /// and something is playing.
    pub fn load_current_track_with(&mut self, allow_crossfade: bool, start_playing: bool) {
        let Some(song) = self.now_song().cloned() else { return };
        self.position_ms = 0;
        self.duration_ms = song.duration_ms;
        self.seek_guard = None;
        let fade_ms = if allow_crossfade && !self.state.is_external() && self.playing && start_playing {
            self.crossfade_secs as u64 * 1000
        } else {
            0
        };
        let is_crossfade = fade_ms > 0;
        self.buffering = !is_crossfade;
        self.playing = start_playing;
        self.playback_error = None;
        self.has_track = true;
        self.state.current_id = if is_crossfade {
            self.engine.crossfade(song.audio_url.clone(), fade_ms)
        } else {
            self.engine.load(song.audio_url.clone())
        };
        if !is_crossfade {
            if start_playing {
                self.engine.play();
            } else {
                self.engine.pause();
            }
        }
        if let Some(m) = self.os_media.as_mut() {
            m.set_song(Some(&song));
            m.set_playback(start_playing, (!self.state.is_radio()).then_some(0));
        }
        self.discord_refresh();
        self.refresh_tray();
        self.sync_tap();
        self.fetch_lyrics_for(&song);
    }

    fn fetch_lyrics_for(&mut self, song: &Song) {
        let key = format!("{}|{}", song.title, song.artist);
        if self.lyrics_song_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.lyrics_song_key = Some(key);
        let generation = self.lyrics.request();
        let client = self.client.clone();
        let song_clone = song.clone();
        let tx = self.bg_tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-lyrics".into()).spawn(move || {
            let res = lyrics::fetch(&client, &song_clone);
            let _ = tx.send(BgMsg::LyricsLoaded { generation, res });
        });
    }

    pub fn toggle_play_pause(&mut self) {
        if self.state.is_room() {
            self.listen_toggle_pause();
            self.refresh_tray();
            self.sync_tap();
            return;
        }
        if self.state.is_radio() {
            if self.playing || self.buffering {
                // Pausing a live stream stops it; play reconnects at the live point.
                self.engine.stop();
                self.state.detach();
                self.radio_retry_at = None;
                self.player_stopped();
            } else {
                self.play_radio();
            }
            return;
        }
        if !self.has_track {
            if self.state.queue.current().is_some() {
                self.load_current_track(false);
            } else if let Some(first) = self.catalog.setlists.first() {
                if !first.songs.is_empty() {
                    self.play_list(first.songs.clone(), 0);
                }
            }
            return;
        }
        if self.playing {
            self.engine.pause();
            self.playing = false;
            self.buffering = false;
        } else {
            self.engine.play();
            self.playing = true;
        }
        self.discord_refresh();
        self.refresh_tray();
        self.sync_tap();
    }

    pub fn play_next(&mut self) {
        if self.state.is_room() {
            return self.listen_skip_next();
        }
        if self.state.skip(true).is_some() {
            self.load_current_track(true);
        }
    }

    pub fn play_previous(&mut self) {
        if self.state.is_room() {
            return self.listen_skip_prev();
        }
        if self.state.is_external() {
            return;
        }
        if self.position_ms > 3_000 {
            self.seek_to(0);
            return;
        }
        if self.state.skip(false).is_some() {
            self.load_current_track(false);
        }
    }

    pub fn seek_to(&mut self, ms: u64) {
        if self.state.is_room() {
            return self.listen_leader_seek(ms);
        }
        if self.state.is_radio() {
            return;
        }
        let clamped = if self.duration_ms > 0 { ms.min(self.duration_ms) } else { ms };
        self.position_ms = clamped;
        self.seek_guard = Some((clamped, Instant::now() + Duration::from_secs(1)));
        self.engine.seek(clamped);
        self.discord_refresh();
    }

    pub fn set_discord_presence(&mut self, on: bool) {
        self.settings.discord_presence = on;
        self.save_settings();
        self.discord = on.then(discord::start);
        self.discord_refresh();
    }

    pub fn discord_refresh(&self) {
        let Some(d) = self.discord.as_ref() else { return };
        let presence = self.now_song().map(|song| {
            let now_unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |dt| dt.as_secs());
            let dur_ms = if self.state.is_radio() {
                0
            } else if self.duration_ms > 0 {
                self.duration_ms
            } else {
                song.duration_ms
            };
            let (start_unix, end_unix) = if dur_ms > 0 {
                let start = now_unix.saturating_sub(self.position_ms / 1000);
                (Some(start), Some(start + dur_ms / 1000))
            } else {
                (None, None)
            };
            let artist = crate::widgets::artist_line(song);
            let cover_url = song
                .cover_url
                .clone()
                .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
            Presence {
                title: song.title.clone(),
                artist,
                cover_url,
                playing: self.playing,
                start_unix,
                end_unix,
            }
        });
        d.set(presence);
    }

    pub fn set_volume(&mut self, vol: f32) {
        let v = vol.clamp(0.0, 1.0);
        self.volume = v;
        if v > 0.001 {
            self.muted_prev_volume = None;
        }
        self.engine.set_volume(v);
        self.quiz_set_volume(v);
        self.tap.set_muted(v <= 0.001);
        self.save_settings();
    }

    pub fn toggle_mute(&mut self) {
        if self.volume > 0.001 {
            self.muted_prev_volume = Some(self.volume);
            self.volume = 0.0;
            self.engine.set_volume(0.0);
            self.quiz_set_volume(0.0);
            self.tap.set_muted(true);
        } else {
            let restore = self.muted_prev_volume.take().unwrap_or(0.8);
            self.set_volume(restore);
        }
    }

    pub fn toggle_shuffle(&mut self) {
        if self.state.is_room() {
            return self.listen_shuffle();
        }
        let next = !self.state.queue.shuffle();
        self.state.queue.set_shuffle(next);
    }

    pub fn cycle_repeat(&mut self) {
        if self.state.is_room() {
            return self.listen_cycle_repeat();
        }
        let next = match self.state.queue.repeat() {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.state.queue.set_repeat(next);
    }

    pub fn set_eq_enabled(&mut self, on: bool) {
        self.eq_enabled = on;
        self.engine.set_eq(on.then_some(self.eq_gains));
        self.save_settings();
    }

    pub fn set_eq_band(&mut self, band: usize, db: f32) {
        if band < 10 {
            self.eq_gains[band] = (db.clamp(-12.0, 12.0) * 2.0).round() / 2.0;
            if self.eq_enabled {
                self.engine.set_eq(Some(self.eq_gains));
            }
            self.save_settings();
        }
    }

    pub fn apply_eq_preset(&mut self, idx: usize) {
        if let Some(&(_, gains)) = PRESETS.get(idx) {
            self.eq_gains = gains;
            self.eq_enabled = true;
            self.engine.set_eq(Some(gains));
            self.save_settings();
        }
    }

    pub fn reset_eq(&mut self) {
        self.eq_gains = [0.0; 10];
        if self.eq_enabled {
            self.engine.set_eq(Some(self.eq_gains));
        }
        self.save_settings();
    }

    pub fn update_effects(&mut self, effects: EffectParams) {
        self.effects = effects.clamped();
        self.engine.set_effects(self.effects);
        self.save_settings();
    }

    pub fn sound_summary(&self) -> String {
        let cf = if self.crossfade_secs == 0 {
            "Crossfade off".to_owned()
        } else {
            format!("Crossfade {} s", self.crossfade_secs)
        };
        let eq = if self.eq_enabled { "equalizer on" } else { "equalizer off" };
        let fx = if !self.effects.is_neutral() { " · effects on" } else { "" };
        format!("{cf} · {eq}{fx}")
    }

    pub fn update_search(&mut self, query: String) {
        self.search_query = query;
        self.search_results = self.search_index.query(&self.search_query, MAX_RESULTS);
    }

    pub fn handle_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.handle_active_input_key(event, cx) {
            cx.notify();
            return;
        }
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();

        if key == "escape" {
            if self.p2.bug.open {
                self.close_bug_report();
                cx.notify();
                return;
            }
            if self.song_menu.is_some() {
                self.song_menu = None;
                cx.notify();
                return;
            }
            if self.p2.user_menu_open {
                self.p2.user_menu_open = false;
                cx.notify();
                return;
            }
            if self.np_fullscreen {
                self.np_fullscreen = false;
                cx.notify();
                return;
            }
            if self.sound_open {
                self.sound_open = false;
                cx.notify();
                return;
            }
            if self.sleep_open {
                self.sleep_open = false;
                cx.notify();
                return;
            }
            if self.p2.chat_open {
                self.p2.chat_open = false;
                cx.notify();
                return;
            }
            if self.queue_open {
                self.queue_open = false;
                cx.notify();
                return;
            }
            if self.p2.listen_confirm.is_some() {
                self.p2.listen_confirm = None;
                cx.notify();
                return;
            }
            if self.p2.listen_settings_open {
                self.p2.listen_settings_open = false;
                cx.notify();
                return;
            }
            if self.p2.listen_add_song_open {
                self.p2.listen_add_song_open = false;
                cx.notify();
                return;
            }
            if self.p2.listen_add_pl_open {
                self.p2.listen_add_pl_open = false;
                cx.notify();
                return;
            }
            if self.p2.edit_pl_open {
                self.p2.edit_pl_open = false;
                cx.notify();
                return;
            }
            if self.p2.delete_pl_confirm.is_some() {
                self.p2.delete_pl_confirm = None;
                cx.notify();
                return;
            }
            if self.screen == Screen::ListenAlong && self.p2.listen_room.is_some() && self.p2.listen_viewing_room {
                self.p2.listen_viewing_room = false;
                cx.notify();
                return;
            }
            return;
        }

        if mods.alt || mods.platform || mods.shift {
            return;
        }

        if mods.control {
            match key {
                "left" => {
                    self.play_previous();
                    cx.notify();
                }
                "right" => {
                    self.play_next();
                    cx.notify();
                }
                "up" => {
                    self.set_volume(self.volume + 0.05);
                    cx.notify();
                }
                "down" => {
                    self.set_volume(self.volume - 0.05);
                    cx.notify();
                }
                "s" => {
                    self.toggle_shuffle();
                    cx.notify();
                }
                "r" => {
                    self.cycle_repeat();
                    cx.notify();
                }
                "f" => {
                    self.navigate(Screen::Search, window);
                    self.p2.active_input = ActiveInput::Search;
                    cx.notify();
                }
                "," => {
                    self.navigate(Screen::Settings, window);
                    cx.notify();
                }
                _ => {}
            }
            return;
        }

        match key {
            "space" => {
                self.toggle_play_pause();
                cx.notify();
            }
            "right" => {
                self.seek_to(self.position_ms.saturating_add(5_000));
                cx.notify();
            }
            "left" => {
                self.seek_to(self.position_ms.saturating_sub(5_000));
                cx.notify();
            }
            "m" => {
                self.toggle_mute();
                cx.notify();
            }
            "q" => {
                self.queue_open = !self.queue_open;
                if self.queue_open {
                    self.p2.chat_open = false;
                }
                cx.notify();
            }
            "f11" => {
                if self.screen == Screen::NowPlaying {
                    self.np_fullscreen = !self.np_fullscreen;
                } else if self.now_song().is_some() {
                    self.navigate(Screen::NowPlaying, window);
                    self.np_fullscreen = true;
                }
                cx.notify();
            }
            "/" => {
                self.navigate(Screen::Search, window);
                self.p2.active_input = ActiveInput::Search;
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Drop for NeuroApp {
    fn drop(&mut self) {
        self.discord = None;
        self.tray = None;
        self.engine.quit();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAct {
    Show,
    Hide,
    Toggle,
}

/// Shows or hides the window where Win32 isn't available. GPUI can't unmap a window, and on
/// Linux closing the last window ends the app, so "hide" minimizes there; macOS hides the app.
fn apply_window_act(handle: AnyWindowHandle, act: WindowAct, cx: &mut App) {
    let active = handle.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
    let hide = match act {
        WindowAct::Show => false,
        WindowAct::Hide => true,
        WindowAct::Toggle => active,
    };
    #[cfg(target_os = "macos")]
    {
        if hide {
            cx.hide();
            return;
        }
        cx.activate(true);
    }
    let _ = handle.update(cx, |_, window, _| {
        if hide {
            window.minimize_window();
        } else {
            window.activate_window();
        }
    });
}
