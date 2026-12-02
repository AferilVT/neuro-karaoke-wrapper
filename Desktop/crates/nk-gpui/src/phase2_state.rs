use crate::app::{NeuroApp, Screen};
use crate::installer::{self, InstallState, Target as InstallTarget, UpdateInstall};
use nk_core::api::auth as api_auth;
use nk_core::api::bandle::{
    self, AnswerSong, Attempt, Board, BoardPage, Clip, CompleteBody, Finished, GlobalToday, PlayStatus, Status, Today,
    UserData, Who,
};
use nk_core::api::discord::{self, Callback as DiscordCallback, Pkce};
use nk_core::api::library;
use nk_core::api::profile::{self, Badge, UploadLimits, UserProfile};
use nk_core::api::song_info::SongDetail;
use nk_core::auth::{self, Claims};
use nk_core::chat::conn::{ConnConfig, ConnEvent, ConnStatus, Connection};
use nk_core::chat::emotes;
use nk_core::chat::{self, ChatEvent, ChatMessage, EmoteSet, Identity, Lang, CHAT_WS};
use nk_core::instance::{self, Message as InstanceMessage};
use nk_core::listen::conn::{ListenConfig, ListenConnEvent, ListenStatus, RoomConnection};
use nk_core::listen::{
    self, Command, CreateRoom, ListenEvent, Listener, Playback, QueueItem, RepeatMode as ListenRepeatMode, Room,
    RoomSettings, RoomSong, Target, WsProfile, LISTEN_WS,
};
use nk_core::models::{Playlist, Song};
use nk_core::paths;
use nk_core::update::{self, Release, Target as UpdateTarget, Version};
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};

#[cfg(windows)]
pub fn local_utc_offset_secs() -> i32 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut info: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let id = unsafe { GetTimeZoneInformation(&mut info) };
    let bias_mins = match id {
        1 => info.Bias + info.StandardBias,
        2 => info.Bias + info.DaylightBias,
        u32::MAX => return 0,
        _ => info.Bias,
    };
    -bias_mins * 60
}

#[cfg(not(windows))]
pub fn local_utc_offset_secs() -> i32 {
    0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveInput {
    #[default]
    None,
    Search,
    PairingCode,
    LoginUser,
    LoginPass,
    NewPlaylistName,
    EditPlaylistName,
    EditPlaylistDesc,
    LibPlaylistSearch,
    ExplorePlaylistSearch,
    ExploreSearch,
    SoundbitesSearch,
    QuotesSearch,
    VideosSearch,
    RadioChat,
    ChatEmoteSearch,
    RoomChat,
    RoomEmoteSearch,
    RoomInviteCode,
    CreateRoomName,
    ListenAddSongSearch,
    QuizGuess,
    SleepCustom,
}

#[derive(Debug, Clone)]
pub enum PendingLocalPlay {
    List(Vec<Song>, usize),
    Radio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListenTab {
    #[default]
    Queue,
    Listeners,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListenControls {
    pub is_host: bool,
    pub is_leader: bool,
    pub can_add: bool,
    pub can_play_now: bool,
    pub can_edit_queue: bool,
    pub can_manage_people: bool,
    pub can_settings: bool,
    pub can_close: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryTab {
    #[default]
    Favorites,
    Playlists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuizTab {
    #[default]
    Play,
    Leaderboard,
}

pub enum P2Msg {
    InstanceMsg(InstanceMessage),
    AuthOk { token: String, claims: Claims },
    AuthErr(String),
    FavoritesLoaded(Result<Vec<Song>, String>),
    PlaylistsLoaded(Result<Vec<Playlist>, String>),
    PlaylistDetailLoaded { id: String, res: Result<Playlist, String> },
    PlaylistMutated(Result<(), String>),
    ProfileLoaded(Result<(UserProfile, Vec<Badge>, Option<UploadLimits>), String>),
    EmotesLoaded(EmoteSet),
    Chat { gen: u64, ev: ConnEvent },
    ListenRooms(Result<Vec<Room>, String>),
    Listen { gen: u64, ev: ListenConnEvent },
    QuizInit {
        today: Result<Today, String>,
        status: Result<PlayStatus, String>,
        user: Result<UserData, String>,
        global: Result<GlobalToday, String>,
        songs: Result<Vec<AnswerSong>, String>,
    },
    QuizClip(Result<Clip, String>),
    QuizAttemptDone(Result<Attempt, String>),
    QuizFinished(Result<Finished, String>),
    QuizBoard { board: Board, res: Result<BoardPage, String> },
    SongInfoLoaded { gen: u64, res: Result<SongDetail, String> },
    UpdateChecked { manual: bool, res: Result<Option<Release>, String> },
    UpdateProgress(u32),
    UpdateSwapped(Result<(), String>),
    InstallDone { target: InstallTarget, res: Result<(), String> },
}

pub struct Phase2State {
    pub tx: Sender<P2Msg>,
    pub rx: Receiver<P2Msg>,
    pub active_input: ActiveInput,
    pub guest_id: String,

    // Auth & Library & Profile
    pub token: Option<String>,
    pub claims: Option<Claims>,
    pub show_code: bool,
    pub show_pass: bool,
    pub discord_pkce: Option<Pkce>,
    pub discord_waiting: bool,
    pub pairing_input: String,
    pub login_user: String,
    pub login_pass: String,
    pub auth_busy: bool,
    pub auth_error: Option<String>,
    pub user_menu_open: bool,

    pub lib_tab: LibraryTab,
    pub favorites: Vec<Song>,
    pub favorite_ids: HashSet<String>,
    pub lib_playlists: Vec<Playlist>,
    pub lib_loading: bool,
    pub open_lib_playlist: Option<String>,
    pub open_lib_playlist_data: Option<Playlist>,
    pub new_playlist_open: bool,
    pub new_playlist_name: String,
    pub edit_pl_open: bool,
    pub edit_pl_id: String,
    pub edit_pl_name: String,
    pub edit_pl_desc: String,
    pub edit_pl_public: bool,
    pub delete_pl_confirm: Option<(String, String)>,
    pub lib_pl_search: String,
    pub explore_pl_search: String,

    pub profile: Option<UserProfile>,
    pub upload_limits: Option<UploadLimits>,
    pub badges: Vec<Badge>,
    pub badge_rarity_filter: i32,
    pub selected_badge: Option<usize>,
    pub profile_loading: bool,

    // Radio Live Chat & Emotes
    pub emotes: EmoteSet,
    pub emotes_loading: bool,
    pub chat_open: bool,
    pub chat_lang: Lang,
    pub chat_gen: u64,
    pub chat_status: String,
    pub chat_user_count: u32,
    pub chat_now_playing: Option<chat::NowPlaying>,
    pub utc_offset_secs: i32,
    pub chat_messages: Vec<ChatMessage>,
    pub chat_draft: String,
    pub chat_reply_to: Option<(String, String)>, // (id, display_name)
    pub chat_notice: Option<String>,
    pub chat_conn: Option<Connection>,
    pub chat_picker_open: bool,
    pub chat_picker_query: String,
    pub room_picker_open: bool,
    pub room_picker_query: String,

    // Listen Along
    pub listen_rooms: Vec<Room>,
    pub listen_loading: bool,
    pub listen_error: Option<String>,
    pub listen_invite_input: String,
    pub listen_create_name: String,
    pub listen_create_public: bool,
    pub listen_gen: u64,
    pub listen_conn: Option<RoomConnection>,
    pub listen_status: String,
    pub listen_room: Option<Room>,
    pub listen_queue: Vec<RoomSong>,
    pub listen_listeners: Vec<Listener>,
    pub listen_chat: Vec<ChatMessage>,
    pub listen_chat_draft: String,
    pub listen_playback: Playback,
    pub listen_repeat: ListenRepeatMode,
    pub listen_tab: ListenTab,
    pub listen_add_song_open: bool,
    pub listen_add_song_query: String,
    pub listen_add_pl_open: bool,
    pub listen_settings_open: bool,
    pub listen_settings_draft: RoomSettings,
    pub listen_close_confirm: bool,
    pub listen_viewing_room: bool,
    pub listen_leave_confirm: Option<PendingLocalPlay>,

    // Daily Bandle Quiz
    pub quiz_tab: QuizTab,
    pub quiz_loading: bool,
    pub quiz_error: Option<String>,
    pub quiz_today: Option<Today>,
    pub quiz_status: PlayStatus,
    pub quiz_user: UserData,
    pub quiz_global: Option<GlobalToday>,
    pub quiz_songs: Vec<AnswerSong>,
    pub quiz_clip: Option<Clip>,
    pub quiz_finished: Option<Finished>,
    pub quiz_guess_input: String,
    pub quiz_selected_song: Option<AnswerSong>,
    pub quiz_busy: bool,
    pub quiz_board_tab: Board,
    pub quiz_board: Option<BoardPage>,
    pub quiz_board_loading: bool,

    // Auto-update & Windows installer
    pub update_checking: bool,
    pub update_status: String,
    pub update_release: Option<Release>,
    pub update_install: Option<UpdateInstall>,
    pub update_busy: bool,
    pub update_percent: u32,
    pub update_later: bool,
    pub install_state: InstallState,
    pub install_message: String,
    pub installing: bool,
    pub install_offer: bool,
}

impl Phase2State {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            active_input: ActiveInput::None,
            guest_id: bandle::new_guest_id(),
            token: None,
            claims: None,
            show_code: false,
            show_pass: false,
            discord_pkce: None,
            discord_waiting: false,
            pairing_input: String::new(),
            login_user: String::new(),
            login_pass: String::new(),
            auth_busy: false,
            auth_error: None,
            user_menu_open: false,
            lib_tab: LibraryTab::Favorites,
            favorites: Vec::new(),
            favorite_ids: HashSet::new(),
            lib_playlists: Vec::new(),
            lib_loading: false,
            open_lib_playlist: None,
            open_lib_playlist_data: None,
            new_playlist_open: false,
            new_playlist_name: String::new(),
            edit_pl_open: false,
            edit_pl_id: String::new(),
            edit_pl_name: String::new(),
            edit_pl_desc: String::new(),
            edit_pl_public: false,
            delete_pl_confirm: None,
            lib_pl_search: String::new(),
            explore_pl_search: String::new(),
            profile: None,
            upload_limits: None,
            badges: Vec::new(),
            badge_rarity_filter: 0,
            selected_badge: None,
            profile_loading: false,
            emotes: EmoteSet::default(),
            emotes_loading: false,
            chat_open: false,
            chat_lang: Lang::En,
            chat_gen: 0,
            chat_status: "Disconnected".into(),
            chat_user_count: 0,
            chat_now_playing: None,
            utc_offset_secs: local_utc_offset_secs(),
            chat_messages: Vec::new(),
            chat_draft: String::new(),
            chat_reply_to: None,
            chat_notice: None,
            chat_conn: None,
            chat_picker_open: false,
            chat_picker_query: String::new(),
            room_picker_open: false,
            room_picker_query: String::new(),
            listen_rooms: Vec::new(),
            listen_loading: false,
            listen_error: None,
            listen_invite_input: String::new(),
            listen_create_name: String::new(),
            listen_create_public: true,
            listen_gen: 0,
            listen_conn: None,
            listen_status: String::new(),
            listen_room: None,
            listen_queue: Vec::new(),
            listen_listeners: Vec::new(),
            listen_chat: Vec::new(),
            listen_chat_draft: String::new(),
            listen_playback: Playback::default(),
            listen_repeat: ListenRepeatMode::Off,
            listen_tab: ListenTab::Queue,
            listen_add_song_open: false,
            listen_add_song_query: String::new(),
            listen_add_pl_open: false,
            listen_settings_open: false,
            listen_settings_draft: RoomSettings::default(),
            listen_close_confirm: false,
            listen_viewing_room: false,
            listen_leave_confirm: None,
            quiz_tab: QuizTab::Play,
            quiz_loading: false,
            quiz_error: None,
            quiz_today: None,
            quiz_status: PlayStatus::default(),
            quiz_user: UserData::default(),
            quiz_global: None,
            quiz_songs: Vec::new(),
            quiz_clip: None,
            quiz_finished: None,
            quiz_guess_input: String::new(),
            quiz_selected_song: None,
            quiz_busy: false,
            quiz_board_tab: Board::Today,
            quiz_board: None,
            quiz_board_loading: false,
            update_checking: false,
            update_status: String::new(),
            update_release: None,
            update_install: None,
            update_busy: false,
            update_percent: 0,
            update_later: false,
            install_state: InstallState::Unsupported,
            install_message: String::new(),
            installing: false,
            install_offer: false,
        }
    }

    pub fn signed_in(&self) -> bool {
        self.token.is_some() && self.claims.is_some()
    }

    pub fn identity(&self) -> Identity {
        match &self.token {
            Some(t) => Identity::Token(t.clone()),
            None => Identity::Guest(self.guest_id.clone()),
        }
    }

    pub fn who(&self) -> Who {
        Who { token: self.token.clone(), guest_id: self.guest_id.clone() }
    }

    pub fn ws_profile(&self) -> Option<WsProfile> {
        let claims = self.claims.as_ref()?;
        Some(WsProfile {
            user_id: claims.user_id.clone(),
            display_name: self
                .profile
                .as_ref()
                .map(|p| p.display_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| claims.username.clone()),
            avatar_url: self
                .profile
                .as_ref()
                .and_then(|p| p.avatar_url.clone())
                .or_else(|| Some(claims.avatar_url())),
            level: self.profile.as_ref().map_or(0, |p| p.level),
        })
    }

    pub fn user_initials(&self) -> String {
        let name = self
            .profile
            .as_ref()
            .map(|p| p.display_name.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| self.claims.as_ref().map(|c| c.username.as_str()))
            .unwrap_or("?");
        name.chars().take(2).collect::<String>().to_uppercase()
    }

    pub fn is_favorite(&self, song: &Song) -> bool {
        song.server_id.as_deref().is_some_and(|id| self.favorite_ids.contains(id))
    }

    pub fn quiz_suggestions(&self) -> Vec<&AnswerSong> {
        let q = self.quiz_guess_input.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let terms: Vec<&str> = q.split_whitespace().collect();
        self.quiz_songs
            .iter()
            .filter(|s| {
                let hay = s.label.to_lowercase();
                terms.iter().all(|t| hay.contains(t))
            })
            .take(8)
            .collect()
    }
}

impl NeuroApp {
    pub fn restore_session(&mut self) {
        if let Some(path) = paths::token_file() {
            if let Some((token, claims)) = auth::restore(&path, auth::now_secs()) {
                self.p2.token = Some(token);
                self.p2.claims = Some(claims);
                self.refresh_library();
                self.refresh_profile();
            }
        }
    }

    pub fn start_instance_listener(&mut self) {
        let Some(path) = paths::instance_file() else { return };
        let tx = self.p2.tx.clone();
        let _ = instance::listen(&path, move |msg| {
            let _ = tx.send(P2Msg::InstanceMsg(msg));
        });
    }

    pub fn start_discord_sign_in(&mut self) {
        if self.p2.auth_busy {
            return;
        }
        if let Err(err) = register_neurokaraoke_protocol() {
            self.p2.auth_error = Some(format!("Couldn't register neurokaraoke:// link ({err}). Use a pairing code instead."));
            return;
        }
        let pkce = Pkce::new();
        let url = discord::authorize_url(&pkce);
        self.p2.discord_pkce = Some(pkce);
        self.p2.discord_waiting = true;
        self.p2.auth_error = None;
        if webbrowser::open(&url).is_err() {
            self.p2.discord_waiting = false;
            self.p2.discord_pkce = None;
            self.p2.auth_error = Some("Couldn't open your browser.".into());
        }
    }

    pub fn open_discord_again(&mut self) {
        if let Some(ref pkce) = self.p2.discord_pkce {
            let url = discord::authorize_url(pkce);
            if webbrowser::open(&url).is_err() {
                self.p2.auth_error = Some("Couldn't open your browser.".into());
            }
        }
    }

    pub fn cancel_discord_sign_in(&mut self) {
        self.p2.discord_waiting = false;
        self.p2.discord_pkce = None;
        self.p2.auth_busy = false;
    }

    pub fn handle_discord_callback(&mut self, url: &str) {
        self.screen = Screen::Library;
        match discord::parse_callback(url) {
            DiscordCallback::Denied => {
                self.p2.discord_waiting = false;
                self.p2.discord_pkce = None;
                self.p2.auth_error = Some("Discord sign-in was cancelled.".into());
            }
            DiscordCallback::Invalid => {
                self.p2.auth_error = Some("Invalid Discord sign-in callback.".into());
            }
            DiscordCallback::Code { code, state } => {
                let Some(pkce) = self.p2.discord_pkce.take() else {
                    self.p2.discord_waiting = false;
                    self.p2.auth_error = Some("No Discord sign-in is in progress — click Continue with Discord again.".into());
                    return;
                };
                if pkce.state != state {
                    self.p2.discord_waiting = false;
                    self.p2.auth_error = Some("Sign-in state mismatch — please try again.".into());
                    return;
                }
                self.p2.discord_waiting = false;
                self.p2.auth_busy = true;
                self.p2.auth_error = None;
                let client = self.client.clone();
                let tx = self.p2.tx.clone();
                let _ = std::thread::Builder::new().name("nk-gpui-discord".into()).spawn(move || {
                    match discord::sign_in(&client, &code, &pkce.verifier) {
                        Ok(token) => match auth::decode(&token) {
                            Some(claims) => {
                                if let Some(path) = paths::token_file() {
                                    let _ = auth::save_token(&path, &token);
                                }
                                let _ = tx.send(P2Msg::AuthOk { token, claims });
                            }
                            None => {
                                let _ = tx.send(P2Msg::AuthErr("Server returned an unreadable token.".into()));
                            }
                        },
                        Err(e) => {
                            let _ = tx.send(P2Msg::AuthErr(format!("Discord sign-in failed: {e}")));
                        }
                    }
                });
            }
        }
    }

    pub fn submit_pairing_code(&mut self) {
        if self.p2.auth_busy {
            return;
        }
        let code = match auth::normalize_code(&self.p2.pairing_input) {
            Ok(c) => c,
            Err(auth::CodeError::Length) => {
                self.p2.auth_error = Some("Enter a 6-character pairing code.".into());
                return;
            }
            Err(auth::CodeError::Characters) => {
                self.p2.auth_error = Some("Code contains invalid characters (no 0/O/1/I).".into());
                return;
            }
        };
        self.p2.auth_busy = true;
        self.p2.auth_error = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-auth".into()).spawn(move || {
            match api_auth::redeem(&client, &code) {
                Ok(token) => match auth::decode(&token) {
                    Some(claims) => {
                        if let Some(path) = paths::token_file() {
                            let _ = auth::save_token(&path, &token);
                        }
                        let _ = tx.send(P2Msg::AuthOk { token, claims });
                    }
                    None => {
                        let _ = tx.send(P2Msg::AuthErr("Server returned an unreadable token.".into()));
                    }
                },
                Err(e) => {
                    let _ = tx.send(P2Msg::AuthErr(format!("Sign-in failed: {e}")));
                }
            }
        });
    }

    pub fn submit_password_login(&mut self) {
        if self.p2.auth_busy {
            return;
        }
        let user = self.p2.login_user.trim().to_owned();
        let pass = self.p2.login_pass.clone();
        if user.is_empty() || pass.is_empty() {
            self.p2.auth_error = Some("Enter both username and password.".into());
            return;
        }
        self.p2.auth_busy = true;
        self.p2.auth_error = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-login".into()).spawn(move || {
            match api_auth::login(&client, &user, &pass) {
                Ok(token) => match auth::decode(&token) {
                    Some(claims) => {
                        if let Some(path) = paths::token_file() {
                            let _ = auth::save_token(&path, &token);
                        }
                        let _ = tx.send(P2Msg::AuthOk { token, claims });
                    }
                    None => {
                        let _ = tx.send(P2Msg::AuthErr("Server returned an unreadable token.".into()));
                    }
                },
                Err(e) => {
                    let _ = tx.send(P2Msg::AuthErr(format!("Login failed: {e}")));
                }
            }
        });
    }

    pub fn sign_out(&mut self) {
        if let Some(path) = paths::token_file() {
            auth::clear_token(&path);
        }
        self.p2.token = None;
        self.p2.claims = None;
        self.p2.favorites.clear();
        self.p2.favorite_ids.clear();
        self.p2.lib_playlists.clear();
        self.p2.open_lib_playlist = None;
        self.p2.open_lib_playlist_data = None;
        self.p2.profile = None;
        self.p2.upload_limits = None;
        self.p2.badges.clear();
        self.p2.user_menu_open = false;
        if self.p2.chat_open {
            self.chat_connect();
        }
    }

    pub fn refresh_library(&mut self) {
        let Some(token) = self.p2.token.clone() else { return };
        self.p2.lib_loading = true;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-lib".into()).spawn(move || {
            let favs = library::fetch_favorites(&client, &token).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::FavoritesLoaded(favs));
            let pls = library::fetch_playlists(&client, &token).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistsLoaded(pls));
        });
    }

    pub fn refresh_profile(&mut self) {
        let Some(token) = self.p2.token.clone() else { return };
        self.p2.profile_loading = true;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-prof".into()).spawn(move || {
            let limits = profile::fetch_upload_limits(&client, &token).ok();
            let res = profile::fetch_profile(&client, &token)
                .map(|r| (r.profile, r.badges, limits))
                .map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::ProfileLoaded(res));
        });
    }

    pub fn toggle_favorite_current(&mut self) {
        let Some(song) = self.queue.current().cloned() else { return };
        self.toggle_favorite_song(song);
    }

    pub fn toggle_favorite_song(&mut self, song: Song) {
        let Some(token) = self.p2.token.clone() else { return };
        let Some(song_id) = song.server_id.clone() else { return };
        let add = !self.p2.favorite_ids.contains(&song_id);
        if add {
            self.p2.favorite_ids.insert(song_id.clone());
            self.p2.favorites.insert(0, song);
            self.show_toast("Added to favourites");
        } else {
            self.p2.favorite_ids.remove(&song_id);
            self.p2.favorites.retain(|s| s.server_id.as_deref() != Some(song_id.as_str()));
            self.show_toast("Removed from favourites");
        }
        let client = self.client.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-fav".into()).spawn(move || {
            let _ = library::set_favorite(&client, &token, &song_id, add);
        });
    }

    pub fn open_lib_playlist(&mut self, id: String) {
        let Some(token) = self.p2.token.clone() else { return };
        self.p2.open_lib_playlist = Some(id.clone());
        self.p2.open_lib_playlist_data = None;
        self.p2.lib_pl_search.clear();
        self.p2.edit_pl_open = false;
        self.p2.delete_pl_confirm = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-pld".into()).spawn(move || {
            let res = library::fetch_playlist(&client, &token, &id).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistDetailLoaded { id, res });
        });
    }

    pub fn open_edit_lib_playlist(&mut self) {
        let Some(pl) = self.p2.open_lib_playlist_data.clone() else { return };
        self.p2.edit_pl_id = pl.id;
        self.p2.edit_pl_name = pl.title;
        self.p2.edit_pl_desc = pl.description;
        self.p2.edit_pl_public = pl.is_public;
        self.p2.edit_pl_open = true;
        self.p2.active_input = ActiveInput::EditPlaylistName;
    }

    pub fn save_edit_lib_playlist(&mut self) {
        let Some(token) = self.p2.token.clone() else { return };
        let id = self.p2.edit_pl_id.clone();
        let name = self.p2.edit_pl_name.trim().to_owned();
        if id.is_empty() || name.is_empty() {
            return;
        }
        let desc = self.p2.edit_pl_desc.trim().to_owned();
        let is_public = self.p2.edit_pl_public;
        self.p2.edit_pl_open = false;
        if matches!(self.p2.active_input, ActiveInput::EditPlaylistName | ActiveInput::EditPlaylistDesc) {
            self.p2.active_input = ActiveInput::None;
        }
        if let Some(ref mut cur) = self.p2.open_lib_playlist_data {
            if cur.id == id {
                cur.title = name.clone();
                cur.description = desc.clone();
                cur.is_public = is_public;
            }
        }
        self.show_toast("Playlist updated");
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-pledit".into()).spawn(move || {
            let res = library::save_playlist(&client, &token, Some(&id), &name, &desc, is_public)
                .map(drop)
                .map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }

    pub fn play_list_from_last(&mut self, mut songs: Vec<Song>) {
        if songs.is_empty() {
            return;
        }
        songs.reverse();
        self.queue.set_shuffle(false);
        self.play_list(songs, 0);
    }

    pub fn create_lib_playlist(&mut self) {
        let Some(token) = self.p2.token.clone() else { return };
        let name = self.p2.new_playlist_name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.p2.new_playlist_name.clear();
        self.p2.new_playlist_open = false;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-plnew".into()).spawn(move || {
            let res = library::save_playlist(&client, &token, None, &name, "", false)
                .map(drop)
                .map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }

    pub fn delete_lib_playlist(&mut self, id: String) {
        let Some(token) = self.p2.token.clone() else { return };
        self.p2.open_lib_playlist = None;
        self.p2.open_lib_playlist_data = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-pldel".into()).spawn(move || {
            let res = library::delete_playlist(&client, &token, &id).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }

    // ---- Radio Live Chat -----------------------------------------------------------------------

    pub fn chat_toggle(&mut self) {
        self.p2.chat_open = !self.p2.chat_open;
        if self.p2.chat_open {
            self.queue_open = false;
            if self.p2.chat_conn.is_none() {
                self.chat_connect();
            }
        }
    }

    pub fn chat_set_lang(&mut self, lang: Lang) {
        if self.p2.chat_lang == lang && self.p2.chat_conn.is_some() {
            return;
        }
        self.p2.chat_lang = lang;
        self.chat_connect();
    }

    pub fn load_chat_emotes(&mut self) {
        if !self.p2.emotes.is_empty() || self.p2.emotes_loading {
            return;
        }
        self.p2.emotes_loading = true;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-emotes".into()).spawn(move || {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let cache_path = paths::chat_emotes_cache_file();
            if let Ok(set) = emotes::load_emote_list(&client, cache_path.as_deref(), now) {
                let _ = tx.send(P2Msg::EmotesLoaded(set));
            }
        });
    }

    pub fn pick_chat_emote(&mut self, name: &str, is_room: bool) {
        let draft = if is_room {
            &mut self.p2.listen_chat_draft
        } else {
            &mut self.p2.chat_draft
        };
        if !draft.is_empty() && !draft.ends_with(' ') {
            draft.push(' ');
        }
        let token = format!(":{name}: ");
        if draft.chars().count() + token.chars().count() <= chat::MAX_CHARS {
            draft.push_str(&token);
        }
        self.p2.active_input = if is_room {
            ActiveInput::RoomChat
        } else {
            ActiveInput::RadioChat
        };
    }

    pub fn backspace_guest_emote(&mut self, is_room: bool) {
        let draft = if is_room {
            &mut self.p2.listen_chat_draft
        } else {
            &mut self.p2.chat_draft
        };
        let trimmed = draft.trim_end();
        let new_len = match trimmed.rfind(' ') {
            Some(pos) => pos,
            None => 0,
        };
        draft.truncate(new_len);
        if !draft.is_empty() {
            draft.push(' ');
        }
    }

    pub fn chat_connect(&mut self) {
        self.load_chat_emotes();
        if let Some(old) = self.p2.chat_conn.take() {
            old.close();
        }
        self.p2.chat_gen += 1;
        let gen = self.p2.chat_gen;
        self.p2.chat_messages.clear();
        self.p2.chat_status = "Connecting…".into();
        self.p2.chat_notice = None;
        let cfg = ConnConfig {
            base: CHAT_WS.to_owned(),
            lang: self.p2.chat_lang,
            identity: self.p2.identity(),
            gen,
            delay_unit_ms: 1000,
            ping_every_ms: 25_000,
            connect_timeout_ms: 10_000,
        };
        let tx = self.p2.tx.clone();
        self.p2.chat_conn = Some(Connection::start(cfg, move |g, ev| {
            let _ = tx.send(P2Msg::Chat { gen: g, ev });
        }));
    }

    pub fn chat_send(&mut self) {
        let text = self.p2.chat_draft.trim().to_owned();
        if text.is_empty() {
            return;
        }
        if !self.p2.signed_in() && !chat::is_guest_line(&text, &self.p2.emotes) {
            self.p2.chat_notice = Some("Guests can only send emotes. Sign in on Library to send text.".into());
            return;
        }
        let reply_id = self.p2.chat_reply_to.as_ref().map(|(id, _)| id.clone());
        if let Some(conn) = &self.p2.chat_conn {
            match conn.send(&text, reply_id.as_deref()) {
                Ok(()) => {
                    self.p2.chat_draft.clear();
                    self.p2.chat_reply_to = None;
                    self.p2.chat_notice = None;
                    self.p2.chat_picker_open = false;
                    self.chat_vscroll.scroll_to_bottom();
                }
                Err(e) => self.p2.chat_notice = Some(e.to_string()),
            }
        }
    }

    // ---- Listen Along --------------------------------------------------------------------------

    pub fn fetch_listen_rooms(&mut self) {
        self.p2.listen_loading = true;
        self.p2.listen_error = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-rooms".into()).spawn(move || {
            let res = listen::fetch_public_rooms(&client).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::ListenRooms(res));
        });
    }

    pub fn join_listen_target(&mut self, target: Target) {
        self.load_chat_emotes();
        if let Some(old) = self.p2.listen_conn.take() {
            old.close();
        }
        self.p2.listen_gen += 1;
        let gen = self.p2.listen_gen;
        self.p2.listen_room = None;
        self.p2.listen_queue.clear();
        self.p2.listen_listeners.clear();
        self.p2.listen_chat.clear();
        self.p2.listen_status = "Connecting to room…".into();
        self.p2.listen_error = None;

        let cfg = ListenConfig {
            base: LISTEN_WS.to_owned(),
            target,
            identity: self.p2.identity(),
            gen,
            delay_unit_ms: 1000,
            ping_every_ms: 25_000,
            connect_timeout_ms: 10_000,
            profile: self.p2.ws_profile(),
            on_open: Vec::new(),
        };
        let tx = self.p2.tx.clone();
        self.p2.listen_conn = Some(RoomConnection::start(cfg, move |g, ev| {
            let _ = tx.send(P2Msg::Listen { gen: g, ev });
        }));
    }

    pub fn create_listen_room(&mut self) {
        let name = self.p2.listen_create_name.trim().to_owned();
        if name.is_empty() {
            self.p2.listen_error = Some("Enter a room name first.".into());
            return;
        }
        if !self.p2.signed_in() {
            self.p2.listen_error = Some("Sign in on Library to host a Listen Along room.".into());
            return;
        }
        let public = self.p2.listen_create_public;
        self.p2.listen_create_name.clear();
        self.join_listen_target(Target::Create(CreateRoom {
            name,
            settings: RoomSettings { public, listeners_add: true, listeners_control: false, ..RoomSettings::default() },
        }));
    }

    pub fn leave_listen_room(&mut self) {
        if let Some(conn) = self.p2.listen_conn.take() {
            conn.close();
        }
        self.p2.listen_room = None;
        self.p2.listen_queue.clear();
        self.p2.listen_listeners.clear();
        self.p2.listen_chat.clear();
        self.p2.listen_status.clear();
        self.p2.listen_add_song_open = false;
        self.p2.listen_add_pl_open = false;
        self.p2.listen_settings_open = false;
        self.p2.listen_close_confirm = false;
        self.p2.listen_viewing_room = false;
        self.p2.listen_leave_confirm = None;
        self.p2.room_picker_open = false;
        self.live_radio = false;
        self.engine.pause();
        self.playing = false;
        self.refresh_tray();
        self.sync_tap();
    }

    pub fn listen_controls(&self) -> ListenControls {
        let Some(room) = self.p2.listen_room.as_ref() else {
            return ListenControls::default();
        };
        let mut ids: Vec<&str> = Vec::new();
        if let Some(cl) = self.p2.claims.as_ref() {
            ids.push(cl.user_id.as_str());
            ids.push(cl.username.as_str());
        }
        if let Some(pr) = self.p2.profile.as_ref() {
            ids.push(pr.user_id.as_str());
            ids.push(pr.display_name.as_str());
        }
        let mine = |id: &str| !id.is_empty() && ids.iter().any(|m| !m.is_empty() && m.eq_ignore_ascii_case(id));
        let is_host = mine(&room.host_user_id);
        let is_cohost = !is_host && room.co_hosts.iter().any(|c| mine(c));
        let is_leader = is_host || is_cohost;
        ListenControls {
            is_host,
            is_leader,
            can_add: is_leader || room.settings.listeners_add,
            can_play_now: is_leader || room.settings.listeners_control,
            can_edit_queue: is_leader,
            can_manage_people: is_host,
            can_settings: is_host,
            can_close: is_host,
        }
    }

    pub fn listen_send_cmd(&mut self, cmd: Command) {
        if let Some(conn) = &self.p2.listen_conn {
            if let Err(e) = conn.send(&cmd) {
                self.p2.listen_error = Some(e.to_string());
            }
        }
    }

    pub fn listen_play_pause(&mut self) {
        if !self.listen_controls().is_leader {
            return;
        }
        if self.p2.listen_playback.playing {
            self.listen_send_cmd(Command::Pause);
        } else {
            self.listen_send_cmd(Command::Play);
        }
    }

    pub fn listen_skip_next(&mut self) {
        let ctl = self.listen_controls();
        if ctl.is_leader {
            self.listen_send_cmd(Command::SkipNext);
        } else if ctl.can_play_now {
            self.listen_send_cmd(Command::ListenerSkipNext);
        }
    }

    pub fn listen_skip_prev(&mut self) {
        if self.listen_controls().is_leader {
            self.listen_send_cmd(Command::SkipPrevious);
        }
    }

    pub fn listen_shuffle(&mut self) {
        if self.listen_controls().can_edit_queue {
            self.listen_send_cmd(Command::ShuffleQueue);
            self.show_toast("Shuffled room queue");
        }
    }

    pub fn listen_cycle_repeat(&mut self) {
        if !self.listen_controls().is_leader {
            return;
        }
        let next = match self.p2.listen_repeat {
            ListenRepeatMode::Off => ListenRepeatMode::All,
            ListenRepeatMode::All => ListenRepeatMode::One,
            ListenRepeatMode::One => ListenRepeatMode::Off,
        };
        self.p2.listen_repeat = next;
        self.listen_send_cmd(Command::SetRepeatMode(next));
    }

    pub fn listen_play_song_at(&mut self, idx: usize) {
        let Some(item) = self.p2.listen_queue.get(idx) else { return };
        let id = item.queue_item_id.clone();
        let ctl = self.listen_controls();
        if ctl.is_leader {
            self.listen_send_cmd(Command::PlaySongAt(id));
        } else if ctl.can_play_now {
            self.listen_send_cmd(Command::ListenerPlaySongAt(id));
        }
    }

    pub fn listen_prioritize_song(&mut self, idx: usize) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(item) = self.p2.listen_queue.get(idx) else { return };
        let id = item.queue_item_id.clone();
        self.listen_send_cmd(Command::PrioritizeSong(id));
    }

    pub fn listen_move_song(&mut self, idx: usize, up: bool) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(item) = self.p2.listen_queue.get(idx) else { return };
        if (up && idx == 0) || (!up && idx + 1 >= self.p2.listen_queue.len()) {
            return;
        }
        let new_order = if up { i64::from(item.order) - 1 } else { i64::from(item.order) + 1 };
        let song_id = item.queue_item_id.clone();
        self.listen_send_cmd(Command::ReorderQueue { song_id, new_order });
    }

    pub fn listen_remove_song(&mut self, idx: usize) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(item) = self.p2.listen_queue.get(idx) else { return };
        let id = item.queue_item_id.clone();
        self.listen_send_cmd(Command::RemoveSong(id));
    }

    pub fn listen_add_song(&mut self, song: &Song) {
        let ctl = self.listen_controls();
        if !ctl.can_add {
            return;
        }
        let order = self.p2.listen_queue.len() as u32;
        let Some(item) = QueueItem::from_song(song, order) else {
            self.show_toast("Song cannot be added to room");
            return;
        };
        if ctl.is_leader {
            self.listen_send_cmd(Command::AddSong(item));
        } else {
            self.listen_send_cmd(Command::ListenerAddSong(item));
        }
        self.show_toast(format!("Added \"{}\" to room", song.title));
    }

    pub fn listen_add_playlist_songs(&mut self, name: &str, songs: &[Song]) {
        let ctl = self.listen_controls();
        if !ctl.can_add {
            return;
        }
        let items: Vec<QueueItem> = songs
            .iter()
            .filter_map(|s| QueueItem::from_song(s, 0))
            .enumerate()
            .map(|(i, mut q)| {
                q.order = i as u32;
                q
            })
            .collect();
        if items.is_empty() {
            self.show_toast("No playable songs in that playlist");
            return;
        }
        let count = items.len();
        if ctl.is_leader && self.p2.listen_queue.is_empty() {
            self.listen_send_cmd(Command::SetPlaylist(items));
        } else {
            for item in items.into_iter().take(50) {
                if ctl.is_leader {
                    self.listen_send_cmd(Command::AddSong(item));
                } else {
                    self.listen_send_cmd(Command::ListenerAddSong(item));
                }
            }
        }
        self.p2.listen_add_pl_open = false;
        self.show_toast(format!("Added {count} songs from \"{name}\""));
    }

    pub fn listen_kick_user(&mut self, user_id: String, name: &str) {
        if !self.listen_controls().can_manage_people {
            return;
        }
        self.listen_send_cmd(Command::KickUser(user_id));
        self.show_toast(format!("Removed {name} from room"));
    }

    pub fn listen_toggle_cohost(&mut self, user_id: String, make_cohost: bool, name: &str) {
        if !self.listen_controls().can_manage_people {
            return;
        }
        if make_cohost {
            self.listen_send_cmd(Command::PromoteCoHost(user_id));
            self.show_toast(format!("Made {name} a co-host"));
        } else {
            self.listen_send_cmd(Command::DemoteCoHost(user_id));
            self.show_toast(format!("Removed {name} as co-host"));
        }
    }

    pub fn listen_open_settings(&mut self) {
        if let Some(room) = self.p2.listen_room.as_ref() {
            self.p2.listen_settings_draft = room.settings.clone();
            self.p2.listen_settings_open = true;
        }
    }

    pub fn listen_save_settings(&mut self) {
        if !self.listen_controls().can_settings {
            return;
        }
        let s = self.p2.listen_settings_draft.clone();
        self.listen_send_cmd(Command::UpdateRoomSettings(s));
        self.p2.listen_settings_open = false;
        self.show_toast("Room settings saved");
    }

    pub fn listen_close_room_now(&mut self) {
        if self.listen_controls().can_close {
            self.listen_send_cmd(Command::CloseRoom);
        }
        self.leave_listen_room();
        self.show_toast("Room closed");
    }

    pub fn send_listen_chat(&mut self) {
        let text = self.p2.listen_chat_draft.trim().to_owned();
        if text.is_empty() {
            return;
        }
        if let Some(conn) = &self.p2.listen_conn {
            if conn.send_chat(&text, None).is_ok() {
                self.p2.listen_chat_draft.clear();
                self.p2.room_picker_open = false;
                self.room_chat_vscroll.scroll_to_bottom();
            }
        }
    }

    fn apply_room_playback(&mut self, pb: Playback) {
        self.p2.listen_playback = pb.clone();
        let Some(rs) = pb.song else {
            self.engine.pause();
            self.playing = false;
            return;
        };
        if rs.audio_url.is_empty() {
            return;
        }
        let song = rs.to_song();
        let same_url = self.queue.current().is_some_and(|c| c.audio_url == song.audio_url);
        self.live_radio = true;
        if !same_url {
            self.queue.set_items(vec![song], 0);
            self.load_current_track_with(false, pb.playing);
            if pb.position_ms > 2_000 {
                self.engine.seek(pb.position_ms);
                self.position_ms = pb.position_ms;
            }
        } else {
            let drift = self.position_ms.abs_diff(pb.position_ms);
            if drift > 3_000 {
                self.engine.seek(pb.position_ms);
                self.position_ms = pb.position_ms;
            }
            if pb.playing && !self.playing {
                self.engine.play();
            } else if !pb.playing && self.playing {
                self.engine.pause();
            }
        }
    }

    // ---- Daily Bandle Quiz ---------------------------------------------------------------------

    pub fn load_quiz(&mut self) {
        self.p2.quiz_loading = true;
        self.p2.quiz_error = None;
        let client = self.client.clone();
        let who = self.p2.who();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-quiz".into()).spawn(move || {
            let today = bandle::today(&client, &who).map_err(|e| e.to_string());
            let status = bandle::has_played(&client, &who).map_err(|e| e.to_string());
            let user = bandle::user_data(&client, &who).map_err(|e| e.to_string());
            let global = bandle::global_today(&client).map_err(|e| e.to_string());
            let songs = bandle::songs(&client, &who).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::QuizInit { today, status, user, global, songs });
        });
    }

    pub fn start_or_fetch_quiz_clip(&mut self, attempt_num: u8, need_start: bool) {
        let client = self.client.clone();
        let who = self.p2.who();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-qclip".into()).spawn(move || {
            if need_start {
                let _ = bandle::start(&client, &who);
            }
            let res = bandle::clip(&client, &who, attempt_num).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::QuizClip(res));
        });
    }

    pub fn play_quiz_clip(&mut self) {
        let Some(clip) = self.p2.quiz_clip.clone() else { return };
        let song = Song {
            title: format!("Bandle Clip #{} ({}s)", clip.attempt, clip.clip_secs),
            artist: "Daily Bandle Quiz".into(),
            audio_url: clip.url,
            duration_ms: clip.clip_secs as u64 * 1000,
            ..Default::default()
        };
        self.play_list(vec![song], 0);
    }

    pub fn submit_quiz_guess(&mut self, skip: bool) {
        if self.p2.quiz_busy || self.p2.quiz_finished.is_some() {
            return;
        }
        let guess_id = if skip {
            None
        } else {
            let picked = self
                .p2
                .quiz_selected_song
                .clone()
                .or_else(|| self.p2.quiz_suggestions().first().copied().cloned());
            match picked {
                Some(s) => Some(s.id),
                None => {
                    self.p2.quiz_error = Some("Pick a song from the suggestions before guessing.".into());
                    return;
                }
            }
        };
        let next_num = (self.p2.quiz_status.attempts.len() as u8 + 1).min(6);
        self.p2.quiz_busy = true;
        self.p2.quiz_error = None;
        let client = self.client.clone();
        let who = self.p2.who();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-qtry".into()).spawn(move || {
            let res = bandle::attempt(&client, &who, next_num, guess_id.as_deref()).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::QuizAttemptDone(res));
        });
    }

    pub fn load_quiz_board(&mut self, board: Board) {
        self.p2.quiz_board_tab = board;
        self.p2.quiz_board_loading = true;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-qbrd".into()).spawn(move || {
            let res = bandle::board(&client, board).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::QuizBoard { board, res });
        });
    }

    // ---- Auto-update & Windows installer -------------------------------------------------------

    pub fn init_install_and_update(&mut self) {
        self.p2.update_install = installer::detect_update_install();
        if let Some(ref ui) = self.p2.update_install {
            if ui.self_update {
                installer::cleanup(&ui.file);
            }
        }
        let (st, msg) = installer::install_status();
        self.p2.install_state = st;
        self.p2.install_message = msg;
        let suppress = std::env::var_os("NK_GPUI_SCREEN").is_some();
        self.p2.install_offer = !suppress && st == InstallState::NotInstalled && !self.settings.install_dismissed;
    }

    pub fn refresh_install_state(&mut self) {
        let (st, msg) = installer::install_status();
        self.p2.install_state = st;
        self.p2.install_message = msg;
    }

    pub fn install_dismiss(&mut self) {
        self.settings.install_dismissed = true;
        self.p2.install_offer = false;
        self.save_settings();
    }

    pub fn install_now(&mut self) {
        #[cfg(windows)]
        {
            if self.p2.installing || !installer::can_install(self.p2.install_state) {
                return;
            }
            let (Some(t), Ok(src)) = (installer::target(), std::env::current_exe()) else {
                self.show_toast("Couldn't find where to install.");
                return;
            };
            let replace = match (installer::replaceable(), &t.test_root) {
                (Some(old), None) => {
                    let yes = installer::message_box(
                        &format!(
                            "\"{}\" (the older app) is installed.\n\nRemove it and install this one instead? Its own settings are removed with it.",
                            old.display_name
                        ),
                        "Install Neuro Karaoke Player",
                        true,
                    );
                    if !yes {
                        self.show_toast("Not installed: the older app is still there.");
                        return;
                    }
                    Some(old)
                }
                _ => None,
            };
            self.p2.installing = true;
            self.p2.install_offer = false;
            let tx = self.p2.tx.clone();
            let _ = std::thread::Builder::new().name("nk-gpui-install".into()).spawn(move || {
                let res = installer::stage_and_finish(&t, &src, replace);
                let _ = tx.send(P2Msg::InstallDone { target: t, res });
            });
        }
    }

    pub fn check_for_updates(&mut self) {
        self.check_for_updates_ex(true);
    }

    pub fn check_for_updates_ex(&mut self, manual: bool) {
        if self.p2.update_checking || self.p2.update_busy {
            return;
        }
        self.p2.update_checking = true;
        if manual {
            self.p2.update_status = "Checking…".into();
        }
        let target = self
            .p2
            .update_install
            .as_ref()
            .map(|i| i.target)
            .unwrap_or(if cfg!(windows) {
                UpdateTarget::Windows
            } else if cfg!(target_os = "macos") {
                UpdateTarget::Mac
            } else {
                UpdateTarget::AppImage
            });
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-upd".into()).spawn(move || {
            let cur = Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(1, 9, 0));
            let res = client
                .get_json(update::FEED_URL)
                .and_then(|v| update::pick(&v, cur, target))
                .map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::UpdateChecked { manual, res });
        });
    }

    pub fn update_later(&mut self) {
        self.p2.update_later = true;
    }

    pub fn update_accept(&mut self) {
        if self.p2.update_busy {
            return;
        }
        let Some(found) = self.p2.update_release.clone() else { return };
        let Some(inst) = self.p2.update_install.clone() else {
            let _ = webbrowser::open(&found.page_url);
            self.p2.update_later = true;
            return;
        };
        if !inst.self_update {
            if webbrowser::open(&found.page_url).is_err() {
                self.show_toast("Couldn't open the download page.");
                return;
            }
            self.p2.update_later = true;
            return;
        }
        self.p2.update_busy = true;
        self.p2.update_percent = 0;
        self.p2.update_status = "Downloading… 0%".into();
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-upd-dl".into()).spawn(move || {
            let tx_p = tx.clone();
            let res = installer::download_and_swap(&client, &inst, &found, &mut move |pct| {
                let _ = tx_p.send(P2Msg::UpdateProgress(pct));
            });
            let _ = tx.send(P2Msg::UpdateSwapped(res));
        });
    }

    // ---- Polling Phase 2 messages & OS media keys ----------------------------------------------

    pub fn poll_phase2(&mut self) -> bool {
        let mut dirty = false;

        // OS media commands (SMTC / MPRIS / macOS Now Playing)
        while let Ok(cmd) = self.os_media_rx.try_recv() {
            dirty = true;
            use crate::media_os::OsMediaCmd::*;
            match cmd {
                Toggle => self.toggle_play_pause(),
                Play if !self.playing => self.toggle_play_pause(),
                Pause if self.playing => self.toggle_play_pause(),
                Next => self.play_next(),
                Previous => self.play_previous(),
                Stop => {
                    if self.playing {
                        self.toggle_play_pause();
                    }
                }
                _ => {}
            }
        }

        while let Ok(msg) = self.p2.rx.try_recv() {
            dirty = true;
            match msg {
                P2Msg::InstanceMsg(im) => match im {
                    InstanceMessage::Link(url) => {
                        self.show_from_tray();
                        self.handle_discord_callback(&url);
                    }
                    InstanceMessage::Show => self.show_from_tray(),
                    InstanceMessage::Quit => {
                        self.quitting = true;
                    }
                },
                P2Msg::AuthOk { token, claims } => {
                    self.p2.auth_busy = false;
                    self.p2.discord_waiting = false;
                    self.p2.discord_pkce = None;
                    self.p2.show_code = false;
                    self.p2.auth_error = None;
                    self.p2.pairing_input.clear();
                    self.p2.login_pass.clear();
                    self.p2.token = Some(token);
                    self.p2.claims = Some(claims);
                    self.refresh_library();
                    self.refresh_profile();
                    if self.p2.chat_open {
                        self.chat_connect();
                    }
                }
                P2Msg::AuthErr(e) => {
                    self.p2.auth_busy = false;
                    self.p2.discord_waiting = false;
                    self.p2.auth_error = Some(e);
                }
                P2Msg::FavoritesLoaded(res) => {
                    self.p2.lib_loading = false;
                    if let Ok(list) = res {
                        self.p2.favorite_ids = list.iter().filter_map(|s| s.server_id.clone()).collect();
                        self.p2.favorites = list;
                    }
                }
                P2Msg::PlaylistsLoaded(res) => {
                    self.p2.lib_loading = false;
                    if let Ok(list) = res {
                        self.p2.lib_playlists = list;
                    }
                }
                P2Msg::PlaylistDetailLoaded { id, res } => {
                    if self.p2.open_lib_playlist.as_deref() == Some(id.as_str()) {
                        if let Ok(pl) = res {
                            self.p2.open_lib_playlist_data = Some(pl);
                        }
                    }
                }
                P2Msg::PlaylistMutated(Ok(())) => {
                    self.refresh_library();
                }
                P2Msg::PlaylistMutated(Err(e)) => {
                    self.p2.auth_error = Some(e);
                }
                P2Msg::ProfileLoaded(res) => {
                    self.p2.profile_loading = false;
                    if let Ok((prof, badges, limits)) = res {
                        self.p2.profile = Some(prof);
                        self.p2.badges = badges;
                        if limits.is_some() {
                            self.p2.upload_limits = limits;
                        }
                    }
                }
                P2Msg::EmotesLoaded(set) => {
                    self.p2.emotes_loading = false;
                    self.p2.emotes = set;
                }
                P2Msg::Chat { gen, ev } => {
                    if gen != self.p2.chat_gen {
                        continue;
                    }
                    let max_y: f32 = self.chat_vscroll.max_offset().height.into();
                    let cur_y: f32 = (-self.chat_vscroll.offset().y).into();
                    let was_at_bottom = max_y <= 4.0 || cur_y >= max_y - 48.0;
                    match ev {
                        ConnEvent::Status(ConnStatus::Connecting) => self.p2.chat_status = "Connecting…".into(),
                        ConnEvent::Status(ConnStatus::Connected) => self.p2.chat_status = "Connected".into(),
                        ConnEvent::Status(ConnStatus::Reconnecting { attempt }) => {
                            self.p2.chat_status = format!("Reconnecting (#{attempt})…");
                        }
                        ConnEvent::Status(ConnStatus::AuthRefused) => {
                            self.p2.chat_status = "Auth expired".into();
                        }
                        ConnEvent::Event(ChatEvent::History(mut msgs)) => {
                            self.p2.chat_messages.clear();
                            self.p2.chat_messages.append(&mut msgs);
                            self.chat_vscroll.scroll_to_bottom();
                        }
                        ConnEvent::Event(ChatEvent::Message(m)) => {
                            self.p2.chat_messages.push(m);
                            if self.p2.chat_messages.len() > 250 {
                                self.p2.chat_messages.remove(0);
                            }
                            if was_at_bottom {
                                self.chat_vscroll.scroll_to_bottom();
                            }
                        }
                        ConnEvent::Event(ChatEvent::Deleted(id)) => {
                            if let Some(m) = self.p2.chat_messages.iter_mut().find(|m| m.id == id) {
                                m.is_deleted = true;
                            }
                        }
                        ConnEvent::Event(ChatEvent::Purged) => self.p2.chat_messages.clear(),
                        ConnEvent::Event(ChatEvent::UserCount(n)) => self.p2.chat_user_count = n,
                        ConnEvent::Event(ChatEvent::NowPlaying(np)) => self.p2.chat_now_playing = Some(np),
                        ConnEvent::Event(ChatEvent::TimedOut { remaining_secs, .. }) => {
                            let msg = match remaining_secs {
                                Some(s) if s > 0 => format!("Timed out for {s}s."),
                                _ => "You are timed out from chatting.".to_owned(),
                            };
                            self.p2.chat_notice = Some(msg);
                        }
                    }
                }
                P2Msg::ListenRooms(res) => {
                    self.p2.listen_loading = false;
                    match res {
                        Ok(rooms) => {
                            self.p2.listen_rooms = rooms;
                            self.p2.listen_error = None;
                        }
                        Err(e) => self.p2.listen_error = Some(e),
                    }
                }
                P2Msg::Listen { gen, ev } => {
                    if gen != self.p2.listen_gen {
                        continue;
                    }
                    match ev {
                        ListenConnEvent::Status(ListenStatus::Connecting) => {
                            self.p2.listen_status = "Connecting…".into();
                        }
                        ListenConnEvent::Status(ListenStatus::Connected) => {
                            self.p2.listen_status = "Connected".into();
                        }
                        ListenConnEvent::Status(ListenStatus::Reconnecting { attempt }) => {
                            self.p2.listen_status = format!("Reconnecting (#{attempt})…");
                        }
                        ListenConnEvent::Status(ListenStatus::JoinFailed) => {
                            self.p2.listen_error = Some("Could not join room.".into());
                            self.leave_listen_room();
                        }
                        ListenConnEvent::Status(ListenStatus::AuthRefused) => {
                            self.p2.listen_error = Some("Sign in required for this room.".into());
                            self.leave_listen_room();
                        }
                        ListenConnEvent::Status(ListenStatus::Kicked) => {
                            self.p2.listen_error = Some("You were removed from the room.".into());
                            self.leave_listen_room();
                        }
                        ListenConnEvent::Status(ListenStatus::Closed) => {
                            self.p2.listen_error = Some("The host closed the room.".into());
                            self.leave_listen_room();
                        }
                        ListenConnEvent::Event(ListenEvent::State { room, queue, listeners, playback, repeat }) => {
                            let first_join = self.p2.listen_room.is_none();
                            self.p2.listen_room = Some(room);
                            if first_join {
                                self.p2.listen_viewing_room = true;
                            }
                            self.p2.listen_queue = queue;
                            self.p2.listen_listeners = listeners;
                            self.p2.listen_repeat = repeat;
                            self.p2.listen_status = "Synced".into();
                            self.apply_room_playback(playback);
                            self.refresh_tray();
                        }
                        ListenConnEvent::Event(ListenEvent::Sync(pb)) => {
                            self.apply_room_playback(pb);
                        }
                        ListenConnEvent::Event(ListenEvent::Queue(q)) => {
                            self.p2.listen_queue = q;
                        }
                        ListenConnEvent::Event(ListenEvent::Listeners(n)) => {
                            if let Some(ref mut r) = self.p2.listen_room {
                                r.listener_count = n;
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::ListenerJoined(l)) => {
                            if !self.p2.listen_listeners.iter().any(|x| x.user_id == l.user_id) {
                                self.p2.listen_listeners.push(l);
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::ListenerLeft(uid)) => {
                            self.p2.listen_listeners.retain(|x| x.user_id != uid);
                        }
                        ListenConnEvent::Event(ListenEvent::ChatHistory(msgs)) => {
                            self.p2.listen_chat = msgs;
                            self.room_chat_vscroll.scroll_to_bottom();
                        }
                        ListenConnEvent::Event(ListenEvent::ChatMessage(m)) => {
                            let max_y: f32 = self.room_chat_vscroll.max_offset().height.into();
                            let cur_y: f32 = (-self.room_chat_vscroll.offset().y).into();
                            let was_at_bottom = max_y <= 4.0 || cur_y >= max_y - 48.0;
                            self.p2.listen_chat.push(m);
                            if self.p2.listen_chat.len() > 200 {
                                self.p2.listen_chat.remove(0);
                            }
                            if was_at_bottom {
                                self.room_chat_vscroll.scroll_to_bottom();
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::MessageDeleted(id)) => {
                            if let Some(m) = self.p2.listen_chat.iter_mut().find(|m| m.id == id) {
                                m.is_deleted = true;
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::MessagesPurged) => {
                            self.p2.listen_chat.clear();
                        }
                        ListenConnEvent::Event(ListenEvent::CoHosts(ids)) => {
                            if let Some(ref mut r) = self.p2.listen_room {
                                r.co_hosts = ids.clone();
                            }
                            for l in &mut self.p2.listen_listeners {
                                l.is_co_host = ids.iter().any(|id| id.eq_ignore_ascii_case(&l.user_id));
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::Settings(s)) => {
                            if let Some(ref mut r) = self.p2.listen_room {
                                r.settings = s;
                            }
                        }
                        ListenConnEvent::Event(ListenEvent::Repeat(m)) => {
                            self.p2.listen_repeat = m;
                        }
                        ListenConnEvent::Event(ListenEvent::Error(e)) => {
                            self.p2.listen_error = Some(e);
                        }
                        _ => {}
                    }
                }
                P2Msg::QuizInit { today, status, user, global, songs } => {
                    self.p2.quiz_loading = false;
                    match today {
                        Ok(t) => self.p2.quiz_today = Some(t),
                        Err(e) => self.p2.quiz_error = Some(e),
                    }
                    if let Ok(st) = status {
                        self.p2.quiz_status = st;
                    }
                    if let Ok(u) = user {
                        if self.p2.quiz_status.has_played {
                            self.p2.quiz_finished = u.last.clone();
                        }
                        self.p2.quiz_user = u;
                    }
                    if let Ok(g) = global {
                        self.p2.quiz_global = Some(g);
                    }
                    if let Ok(s) = songs {
                        self.p2.quiz_songs = s;
                    }
                    if !self.p2.quiz_status.has_played
                        && self.p2.quiz_today.as_ref().is_some_and(|t| t.invalid.is_none())
                    {
                        let next_att = (self.p2.quiz_status.attempts.len() as u8 + 1).min(6);
                        let need_start = !self.p2.quiz_status.in_progress && self.p2.quiz_status.attempts.is_empty();
                        self.start_or_fetch_quiz_clip(next_att, need_start);
                    }
                }
                P2Msg::QuizClip(res) => match res {
                    Ok(c) => self.p2.quiz_clip = Some(c),
                    Err(e) => self.p2.quiz_error = Some(e),
                },
                P2Msg::QuizAttemptDone(res) => {
                    self.p2.quiz_busy = false;
                    self.p2.quiz_guess_input.clear();
                    self.p2.quiz_selected_song = None;
                    match res {
                        Ok(att) => {
                            let won = att.status == Status::Correct;
                            self.p2.quiz_status.attempts.push(att.clone());
                            let done = won || self.p2.quiz_status.attempts.len() >= 6;
                            if done {
                                let attempts = self.p2.quiz_status.attempts.clone();
                                let attempt_number = attempts.len() as u8;
                                let client = self.client.clone();
                                let who = self.p2.who();
                                let tx = self.p2.tx.clone();
                                let body = CompleteBody {
                                    won,
                                    attempt_number,
                                    song_id: att.guessed_id.unwrap_or_default(),
                                    song_title: att.guessed_title.unwrap_or_default(),
                                    artist: String::new(),
                                    attempts,
                                };
                                let _ = std::thread::Builder::new().name("nk-gpui-qfin".into()).spawn(move || {
                                    let res = bandle::complete(&client, &who, &body).map_err(|e| e.to_string());
                                    let _ = tx.send(P2Msg::QuizFinished(res));
                                });
                            } else {
                                let next_att = (self.p2.quiz_status.attempts.len() as u8 + 1).min(6);
                                self.start_or_fetch_quiz_clip(next_att, false);
                            }
                        }
                        Err(e) => self.p2.quiz_error = Some(e),
                    }
                }
                P2Msg::QuizFinished(res) => match res {
                    Ok(fin) => {
                        self.p2.quiz_status.has_played = true;
                        self.p2.quiz_finished = Some(fin);
                    }
                    Err(e) => self.p2.quiz_error = Some(e),
                },
                P2Msg::QuizBoard { board, res } => {
                    if board == self.p2.quiz_board_tab {
                        self.p2.quiz_board_loading = false;
                        if let Ok(page) = res {
                            self.p2.quiz_board = Some(page);
                        }
                    }
                }
                P2Msg::SongInfoLoaded { gen, res } => {
                    if gen == self.song_info.gen {
                        self.song_info.loading = false;
                        match res {
                            Ok(d) => {
                                self.song_info.song = Some(d.song.clone());
                                self.song_info.detail = Some(d);
                                self.song_info.error = None;
                            }
                            Err(e) => {
                                self.song_info.error = Some(e);
                            }
                        }
                    }
                }
                P2Msg::UpdateChecked { manual, res } => {
                    self.p2.update_checking = false;
                    match res {
                        Ok(Some(rel)) => {
                            self.p2.update_status = format!("Version {} is ready.", rel.version);
                            self.p2.update_release = Some(rel);
                            if manual {
                                self.p2.update_later = false;
                            }
                        }
                        Ok(None) => {
                            self.p2.update_status = "You have the latest version.".to_owned();
                            self.p2.update_release = None;
                        }
                        Err(e) => {
                            if manual {
                                self.p2.update_status = format!("Couldn't check for updates: {e}");
                            }
                        }
                    }
                }
                P2Msg::UpdateProgress(pct) => {
                    self.p2.update_percent = pct;
                    self.p2.update_status = format!("Downloading… {pct}%");
                }
                P2Msg::UpdateSwapped(res) => {
                    let file = self.p2.update_install.as_ref().map(|i| i.file.clone());
                    match (res, file) {
                        (Ok(()), Some(f)) => match installer::launch_after_exit(&f) {
                            Ok(()) => {
                                self.quitting = true;
                            }
                            Err(e) => {
                                self.p2.update_busy = false;
                                self.p2.update_status = format!("Update failed: {e}");
                                self.show_toast(format!("Update failed: {e}"));
                            }
                        },
                        (Err(e), _) => {
                            self.p2.update_busy = false;
                            self.p2.update_status = format!("Update failed: {e}");
                            self.show_toast(format!("Update failed: {e}"));
                        }
                        (Ok(()), None) => {
                            self.p2.update_busy = false;
                        }
                    }
                }
                P2Msg::InstallDone { target, res } => {
                    self.p2.installing = false;
                    match res {
                        Ok(()) => {
                            if target.test_root.is_some() {
                                self.show_toast(format!("Installed (test) in {}", target.dir.display()));
                                self.refresh_install_state();
                            } else {
                                installer::message_box(
                                    "Neuro Karaoke Player is installed. It will now start from the Start menu copy.",
                                    "Install Neuro Karaoke Player",
                                    false,
                                );
                                match installer::launch_after_exit(&target.exe) {
                                    Ok(()) => self.quitting = true,
                                    Err(e) => {
                                        self.show_toast(format!("Installed, but couldn't restart: {e}"));
                                        self.refresh_install_state();
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.show_toast(format!("Install failed: {e}"));
                            self.refresh_install_state();
                        }
                    }
                }
            }
        }
        dirty
    }

    pub fn handle_active_input_key(&mut self, event: &gpui::KeyDownEvent, cx: &gpui::App) -> bool {
        let target = self.p2.active_input;
        if target == ActiveInput::None {
            return false;
        }
        // Only handle input if its screen/panel is actually visible!
        let visible = match target {
            ActiveInput::Search => self.screen == Screen::Search,
            ActiveInput::PairingCode
            | ActiveInput::LoginUser
            | ActiveInput::LoginPass
            | ActiveInput::NewPlaylistName
            | ActiveInput::LibPlaylistSearch => self.screen == Screen::Library,
            ActiveInput::EditPlaylistName | ActiveInput::EditPlaylistDesc => {
                self.screen == Screen::Library && self.p2.edit_pl_open
            }
            ActiveInput::ExplorePlaylistSearch => self.screen == Screen::Explore && self.open_explore.is_some(),
            ActiveInput::ExploreSearch => self.screen == Screen::Explore && self.open_explore.is_none(),
            ActiveInput::SoundbitesSearch => self.screen == Screen::Soundbites,
            ActiveInput::QuotesSearch => self.screen == Screen::Quotes,
            ActiveInput::VideosSearch => self.screen == Screen::Videos,
            ActiveInput::RadioChat => self.p2.chat_open,
            ActiveInput::ChatEmoteSearch => self.p2.chat_open && self.p2.chat_picker_open,
            ActiveInput::RoomChat | ActiveInput::RoomInviteCode | ActiveInput::CreateRoomName => {
                self.screen == Screen::ListenAlong
            }
            ActiveInput::ListenAddSongSearch => self.screen == Screen::ListenAlong && self.p2.listen_add_song_open,
            ActiveInput::RoomEmoteSearch => self.screen == Screen::ListenAlong && self.p2.room_picker_open,
            ActiveInput::QuizGuess => self.screen == Screen::Quiz,
            ActiveInput::SleepCustom => self.sleep_open,
            ActiveInput::None => false,
        };
        if !visible {
            self.p2.active_input = ActiveInput::None;
            return false;
        }

        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;

        // Ctrl+V paste & Ctrl+Backspace / Ctrl+U clear
        if ctrl && key.eq_ignore_ascii_case("v") {
            if let Some(pasted) = cx.read_from_clipboard().and_then(|c| c.text()) {
                let clean: String = pasted.chars().filter(|c| !c.is_control()).collect();
                let max_len = if target == ActiveInput::RadioChat || target == ActiveInput::RoomChat {
                    chat::MAX_CHARS
                } else if target == ActiveInput::PairingCode {
                    12
                } else {
                    120
                };
                let buf = self.active_input_buf_mut(target);
                for ch in clean.chars() {
                    if buf.chars().count() < max_len {
                        buf.push(ch);
                    }
                }
                if target == ActiveInput::Search {
                    let q = self.search_query.clone();
                    self.update_search(q);
                } else if target == ActiveInput::QuizGuess {
                    self.p2.quiz_selected_song = None;
                }
            }
            return true;
        }
        if ctrl && (key == "backspace" || key.eq_ignore_ascii_case("u")) {
            self.active_input_buf_mut(target).clear();
            if target == ActiveInput::Search {
                self.update_search(String::new());
            } else if target == ActiveInput::QuizGuess {
                self.p2.quiz_selected_song = None;
            }
            return true;
        }
        match key {
            "escape" => {
                if target == ActiveInput::SleepCustom {
                    self.sleep_open = false;
                } else if target == ActiveInput::ChatEmoteSearch {
                    self.p2.chat_picker_open = false;
                } else if target == ActiveInput::RoomEmoteSearch {
                    self.p2.room_picker_open = false;
                } else if target == ActiveInput::ListenAddSongSearch {
                    self.p2.listen_add_song_open = false;
                } else if matches!(target, ActiveInput::EditPlaylistName | ActiveInput::EditPlaylistDesc) {
                    self.p2.edit_pl_open = false;
                }
                self.p2.active_input = ActiveInput::None;
                return true;
            }
            "tab" => {
                if target == ActiveInput::LoginUser {
                    self.p2.active_input = ActiveInput::LoginPass;
                    return true;
                } else if target == ActiveInput::LoginPass {
                    self.p2.active_input = ActiveInput::LoginUser;
                    return true;
                }
                return false;
            }
            "enter" => {
                match target {
                    ActiveInput::Search => {
                        if !self.search_results.is_empty() {
                            let songs: Vec<Song> = self.search_results.iter().map(|&i| self.all_songs[i].clone()).collect();
                            self.play_list(songs, 0);
                        }
                    }
                    ActiveInput::PairingCode => self.submit_pairing_code(),
                    ActiveInput::LoginUser => self.p2.active_input = ActiveInput::LoginPass,
                    ActiveInput::LoginPass => self.submit_password_login(),
                    ActiveInput::NewPlaylistName => self.create_lib_playlist(),
                    ActiveInput::EditPlaylistName => self.p2.active_input = ActiveInput::EditPlaylistDesc,
                    ActiveInput::EditPlaylistDesc => self.save_edit_lib_playlist(),
                    ActiveInput::LibPlaylistSearch | ActiveInput::ExplorePlaylistSearch => {}
                    ActiveInput::ExploreSearch => self.load_explore_page(true),
                    ActiveInput::SoundbitesSearch => self.load_soundbites_page(true),
                    ActiveInput::QuotesSearch => self.load_quotes_page(true),
                    ActiveInput::VideosSearch => self.load_videos_page(true),
                    ActiveInput::RadioChat => self.chat_send(),
                    ActiveInput::ChatEmoteSearch => {
                        if let Some(first) = self.p2.emotes.search(&self.p2.chat_picker_query, 1).into_iter().next() {
                            let name = first.name.clone();
                            self.pick_chat_emote(&name, false);
                        }
                    }
                    ActiveInput::RoomChat => self.send_listen_chat(),
                    ActiveInput::RoomEmoteSearch => {
                        if let Some(first) = self.p2.emotes.search(&self.p2.room_picker_query, 1).into_iter().next() {
                            let name = first.name.clone();
                            self.pick_chat_emote(&name, true);
                        }
                    }
                    ActiveInput::RoomInviteCode => {
                        let code = self.p2.listen_invite_input.trim().to_owned();
                        if !code.is_empty() {
                            self.p2.listen_invite_input.clear();
                            self.join_listen_target(Target::Code(code));
                        }
                    }
                    ActiveInput::CreateRoomName => self.create_listen_room(),
                    ActiveInput::ListenAddSongSearch => {}
                    ActiveInput::QuizGuess => self.submit_quiz_guess(false),
                    ActiveInput::SleepCustom => self.submit_sleep_custom(),
                    ActiveInput::None => {}
                }
                return true;
            }
            "backspace" => {
                let buf = self.active_input_buf_mut(target);
                buf.pop();
                if target == ActiveInput::Search {
                    let q = self.search_query.clone();
                    self.update_search(q);
                } else if target == ActiveInput::QuizGuess {
                    self.p2.quiz_selected_song = None;
                }
                return true;
            }
            _ => {
                if !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform
                {
                    let to_push = if let Some(ch) = &event.keystroke.key_char {
                        if !ch.is_empty() && !ch.chars().all(|c| c.is_control()) {
                            Some(ch.clone())
                        } else {
                            None
                        }
                    } else if key == "space" {
                        Some(" ".to_owned())
                    } else {
                        None
                    };
                    if let Some(s) = to_push {
                        let max_len = if target == ActiveInput::RadioChat || target == ActiveInput::RoomChat {
                            chat::MAX_CHARS
                        } else if target == ActiveInput::PairingCode {
                            12
                        } else if target == ActiveInput::SleepCustom {
                            6
                        } else {
                            120
                        };
                        let buf = self.active_input_buf_mut(target);
                        if buf.chars().count() < max_len {
                            buf.push_str(&s);
                        }
                        if target == ActiveInput::Search {
                            let q = self.search_query.clone();
                            self.update_search(q);
                        } else if target == ActiveInput::QuizGuess {
                            self.p2.quiz_selected_song = None;
                        } else if target == ActiveInput::SleepCustom {
                            self.sleep_custom_error.clear();
                        }
                        return true;
                    }
                }
            }
        }
        false
    }

    fn active_input_buf_mut(&mut self, target: ActiveInput) -> &mut String {
        match target {
            ActiveInput::Search => &mut self.search_query,
            ActiveInput::PairingCode => &mut self.p2.pairing_input,
            ActiveInput::LoginUser => &mut self.p2.login_user,
            ActiveInput::LoginPass => &mut self.p2.login_pass,
            ActiveInput::NewPlaylistName => &mut self.p2.new_playlist_name,
            ActiveInput::EditPlaylistName => &mut self.p2.edit_pl_name,
            ActiveInput::EditPlaylistDesc => &mut self.p2.edit_pl_desc,
            ActiveInput::LibPlaylistSearch => &mut self.p2.lib_pl_search,
            ActiveInput::ExplorePlaylistSearch => &mut self.p2.explore_pl_search,
            ActiveInput::ExploreSearch => &mut self.explore_query,
            ActiveInput::SoundbitesSearch => &mut self.soundbites_query,
            ActiveInput::QuotesSearch => &mut self.quotes_query,
            ActiveInput::VideosSearch => &mut self.videos_query,
            ActiveInput::RadioChat => &mut self.p2.chat_draft,
            ActiveInput::ChatEmoteSearch => &mut self.p2.chat_picker_query,
            ActiveInput::RoomChat => &mut self.p2.listen_chat_draft,
            ActiveInput::RoomEmoteSearch => &mut self.p2.room_picker_query,
            ActiveInput::RoomInviteCode => &mut self.p2.listen_invite_input,
            ActiveInput::CreateRoomName => &mut self.p2.listen_create_name,
            ActiveInput::ListenAddSongSearch => &mut self.p2.listen_add_song_query,
            ActiveInput::QuizGuess => &mut self.p2.quiz_guess_input,
            ActiveInput::SleepCustom => &mut self.sleep_custom_input,
            ActiveInput::None => &mut self.search_query,
        }
    }
}

/// Registers `neurokaraoke://` per-user (HKCU on Windows) so Discord's OAuth callback
/// returns directly to this executable.
fn register_neurokaraoke_protocol() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
            REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
        };

        const ROOT: &str = r"Software\Classes\neurokaraoke";
        const COMMAND: &str = r"Software\Classes\neurokaraoke\shell\open\command";
        let cmd = format!("\"{}\" \"%1\"", exe.display());

        let wide = |s: &str| -> Vec<u16> { OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
        let read_cmd = || -> Option<String> {
            let sub = wide(COMMAND);
            let mut buf = vec![0u16; 1024];
            let mut size = (buf.len() * 2) as u32;
            let rc = unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    sub.as_ptr(),
                    null(),
                    RRF_RT_REG_SZ,
                    null_mut(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            if rc != ERROR_SUCCESS {
                return None;
            }
            let len = (size as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
        };
        if read_cmd().as_deref() == Some(cmd.as_str()) {
            return Ok(());
        }
        let write_val = |subkey: &str, name: Option<&str>, val: &str| -> Result<(), String> {
            let sub = wide(subkey);
            let mut key: HKEY = null_mut();
            let rc = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    sub.as_ptr(),
                    0,
                    null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    null(),
                    &mut key,
                    null_mut(),
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(format!("RegCreateKeyExW failed ({rc})"));
            }
            let name_w = name.map(wide);
            let data = wide(val);
            let rc = unsafe {
                RegSetValueExW(
                    key,
                    name_w.as_ref().map_or(null(), |n| n.as_ptr()),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                )
            };
            unsafe { RegCloseKey(key) };
            if rc == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed ({rc})"))
            }
        };
        write_val(ROOT, None, "URL:NeuroKaraoke")?;
        write_val(ROOT, Some("URL Protocol"), "")?;
        write_val(COMMAND, None, &cmd)
    }
    #[cfg(target_os = "linux")]
    {
        let home = std::env::var_os("HOME").ok_or("HOME not set")?;
        let apps_dir = std::path::PathBuf::from(home).join(".local/share/applications");
        std::fs::create_dir_all(&apps_dir).map_err(|e| e.to_string())?;
        let desktop_path = apps_dir.join("neurokaraoke-gpui-handler.desktop");
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Neuro Karaoke Player\nExec=\"{}\" %u\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/neurokaraoke;\n",
            exe.display()
        );
        std::fs::write(&desktop_path, body).map_err(|e| e.to_string())?;
        let _ = std::process::Command::new("xdg-mime")
            .args(["default", "neurokaraoke-gpui-handler.desktop", "x-scheme-handler/neurokaraoke"])
            .status();
        Ok(())
    }
    #[cfg(all(not(windows), not(target_os = "linux")))]
    {
        let _ = exe;
        Ok(())
    }
}
