//! Library screen: sign-in (username and password, Discord, or a pairing code), then the user's
//! favourites and own playlists.
//! The session itself (`LibraryState`) is pure and tested; this module does the I/O and binding.
use nk_app::playlist_view::filter;
use crate::app::{post, song_row, App};
use crate::images::to_slint;
use crate::models::{CardsModel, SongsModel};
use crate::screens::Screen;
use crate::SetlistCard;
use nk_app::state::{LibraryState, Session};
use nk_core::api::{auth as auth_api, discord, library};
use nk_core::auth;
use nk_core::images::{Rgba, ThumbSize};
use nk_core::models::{Playlist, Song};
use nk_core::NkError;
use slint::{Image, ModelRc};
use std::rc::Rc;

const EMPTY_FAVORITES: &str = "Nothing here yet — favourite a song on the web or in the app and it shows up here.";
const EMPTY_PLAYLISTS: &str = "You haven't made any playlists yet.";

#[derive(Default)]
pub struct LibraryScreenState {
    pub(crate) st: LibraryState,
    favorites_model: Option<Rc<SongsModel>>,
    favorites_gen: u64,
    favorites_error: Option<String>,
    playlists_loaded: bool,
    playlists_error: Option<String>,
    cards: Option<Rc<CardsModel>>,
    cards_gen: u64,
    songs: Vec<Song>,
    songs_model: Option<Rc<SongsModel>>,
    songs_gen: u64,
    showing_songs: bool,
    /// The open playlist's id (its songs are `songs`).
    pub(crate) open_id: Option<String>,
    /// "Search in playlist…" and the rows of `songs` it leaves, in order.
    query: String,
    view: Vec<usize>,
    avatar_gen: u64,
}

fn card(p: &Playlist) -> SetlistCard {
    let songs = if p.song_count == 1 { "1 song".to_owned() } else { format!("{} songs", p.song_count) };
    SetlistCard { title: p.title.as_str().into(), subtitle: songs.into(), cover: Image::default() }
}

fn token_path() -> Option<std::path::PathBuf> {
    nk_core::paths::token_file()
}

impl App {
    /// Restores a saved session off the UI thread, after startup work is under way.
    pub(crate) fn library_restore(&mut self) {
        std::thread::spawn(|| {
            let restored = token_path().and_then(|p| auth::restore(&p, auth::now_secs()));
            if let Some((token, claims)) = restored {
                post(move |app| {
                    if matches!(app.library.st.session, Session::SignedOut { .. }) {
                        app.library.st.restored(token, claims);
                        app.library_signed_in();
                    }
                });
            }
        });
    }

    pub(crate) fn library_enter(&mut self) {
        self.library_render();
        if self.library.st.token().is_some() {
            self.library_attach();
            self.library_refresh();
        }
    }

    pub(crate) fn library_leave(&mut self) {
        for m in [&self.library.favorites_model, &self.library.songs_model].into_iter().flatten() {
            m.clear_covers();
        }
        if let Some(m) = &self.library.cards {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_lib_favorites(ModelRc::default());
            w.set_lib_playlist_rows(ModelRc::default());
            w.set_lib_songs(ModelRc::default());
        }
    }

    fn library_attach(&self) {
        let Some(w) = self.ui() else { return };
        w.set_lib_favorites(self.library.favorites_model.clone().map(ModelRc::from).unwrap_or_default());
        w.set_lib_playlist_rows(self.library.cards.clone().map(ModelRc::from).unwrap_or_default());
        w.set_lib_songs(self.library.songs_model.clone().map(ModelRc::from).unwrap_or_default());
    }

    // ---- session ------------------------------------------------------------------------------

    pub fn library_sign_in(&mut self, input: &str) {
        match self.library.st.begin_sign_in(input) {
            Err(message) => {
                if let Some(w) = self.ui() {
                    w.set_lib_sign_in_message(message.into());
                }
            }
            Ok(code) => {
                self.library_render();
                let ticket = self.library.st.attempt();
                let client = self.client.clone();
                std::thread::spawn(move || {
                    let result = auth_api::redeem(&client, &code);
                    post(move |app| app.on_redeem(ticket, result));
                });
            }
        }
    }

    fn on_redeem(&mut self, ticket: u64, result: Result<String, NkError>) {
        if !self.library.st.accept_attempt(ticket) {
            return; // superseded: another attempt, or the wait already ended
        }
        self.library.st.on_redeem(result, auth::now_secs());
        self.library_after_sign_in();
    }

    /// Any sign-in method finished: keep the token and load the library, or show why not.
    fn library_after_sign_in(&mut self) {
        if let Some(token) = self.library.st.token() {
            if let Some(p) = token_path() {
                let _ = auth::save_token(&p, token);
            }
            if let Some(w) = self.ui() {
                w.set_lib_code("".into());
                w.set_lib_password("".into());
                w.set_lib_show_code(false);
            }
            self.library_signed_in();
        } else {
            self.library_render();
        }
    }

    /// Username and password. The password only lives in the field and the request thread; the
    /// field is cleared on every attempt.
    pub fn library_password_sign_in(&mut self, username: &str, password: &str) {
        let checked = self.library.st.begin_password(username, password);
        if let Some(w) = self.ui() {
            w.set_lib_password("".into());
        }
        match checked {
            Err(message) => {
                if let Some(w) = self.ui() {
                    w.set_lib_sign_in_message(message.into());
                }
            }
            Ok(username) => {
                self.library_render();
                let ticket = self.library.st.attempt();
                let client = self.client.clone();
                let password = password.to_owned();
                std::thread::spawn(move || {
                    let result = auth_api::login(&client, &username, &password);
                    drop(password);
                    post(move |app| {
                        if !app.library.st.accept_attempt(ticket) {
                            return;
                        }
                        app.library.st.on_login(result, auth::now_secs());
                        app.library_after_sign_in();
                    });
                });
            }
        }
    }

    /// "Continue with Discord": make `neurokaraoke://` links reach this exe, then open Discord.
    pub fn library_discord_sign_in(&mut self) {
        let registered = std::env::current_exe()
            .map_err(|e| e.to_string())
            .map(|exe| nk_app::platform::launcher(&exe, std::env::var_os("APPIMAGE").as_deref()))
            .and_then(|exe| nk_app::platform::register_link(&exe));
        if registered.is_err() {
            return self.library_sign_in_message("Couldn't set up Discord sign-in here. Use a pairing code instead.");
        }
        let url = self.library.st.begin_discord(auth::now_secs());
        self.library_render();
        if nk_app::platform::open_url(&url).is_err() {
            self.library.st.cancel_discord();
            self.library_render();
            self.library_sign_in_message("Couldn't open your browser.");
        }
    }

    pub fn library_discord_again(&mut self) {
        if let Some(url) = self.library.st.discord_url() {
            if nk_app::platform::open_url(&url).is_err() {
                self.library_sign_in_message("Couldn't open your browser.");
            }
        }
    }

    pub fn library_discord_cancel(&mut self) {
        self.library.st.cancel_discord();
        self.library_render();
    }

    /// The browser came back with a `neurokaraoke://auth` link (via the single-instance channel
    /// or a cold start).
    pub(crate) fn library_discord_callback(&mut self, url: &str) {
        self.navigate(Screen::Library);
        let Some((code, verifier)) = self.library.st.on_callback(url, auth::now_secs()) else {
            return self.library_render();
        };
        self.library_render();
        let ticket = self.library.st.attempt();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = discord::sign_in(&client, &code, &verifier);
            post(move |app| {
                if !app.library.st.accept_attempt(ticket) {
                    return;
                }
                app.library.st.on_discord(result, auth::now_secs());
                app.library_after_sign_in();
            });
        });
    }

    pub fn library_open_site(&mut self) {
        let _ = nk_app::platform::open_url("https://neurokaraoke.com");
    }

    fn library_sign_in_message(&self, message: &str) {
        if let Some(w) = self.ui() {
            w.set_lib_sign_in_message(message.into());
        }
    }

    /// A session just started (sign-in or restore): load the avatar and the library.
    fn library_signed_in(&mut self) {
        self.library_render();
        if let Session::SignedIn { claims, .. } = &self.library.st.session {
            self.library.avatar_gen += 1;
            let gen = self.library.avatar_gen;
            let width = ThumbSize::PlayerBar.decode_width(self.scale);
            self.loader.request(claims.avatar_url(), width, crate::images::PINNED, move |rgba| {
                post(move |app| app.on_avatar(gen, rgba))
            });
        }
        self.library_refresh();
        self.profile_on_signed_in();
        self.on_session_changed();
    }

    fn on_avatar(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.library.avatar_gen && self.library.st.token().is_some() {
            if let Some(w) = self.ui() {
                w.set_lib_avatar(to_slint(&rgba));
            }
        }
    }

    pub fn library_sign_out(&mut self) {
        self.library.st.sign_out();
        self.library_ended();
    }

    /// The server rejected the token (401): drop the session and say why.
    pub(crate) fn library_unauthorized(&mut self) {
        self.library.st.sign_out_expired();
        self.library_ended();
    }

    fn library_ended(&mut self) {
        if let Some(p) = token_path() {
            auth::clear_token(&p);
        }
        let avatar_gen = self.library.avatar_gen + 1;
        let st = std::mem::take(&mut self.library.st);
        self.library = LibraryScreenState { st, avatar_gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_lib_avatar(Image::default());
            w.set_lib_tab(0);
        }
        self.library_attach();
        self.library_render();
        self.profile_on_signed_out();
        self.on_session_changed();
    }

    /// Anything that depends on who is signed in or on the favourites: the player-bar heart.
    pub(crate) fn on_session_changed(&mut self) {
        self.chat_identity_changed();
        self.listen_identity_changed();
        self.refresh_heart();
    }

    pub(crate) fn refresh_heart(&self) {
        let Some(w) = self.ui() else { return };
        // External sources (radio / listen-along room): no queue-song heart in the player bar.
        let external = self.state.is_external();
        let song = (self.has_track && !external).then(|| self.state.queue.current()).flatten();
        let signed_in = self.library.st.token().is_some();
        w.set_fav_visible(signed_in && !external);
        w.set_fav_enabled(signed_in && song.is_some_and(|s| s.server_id.is_some()));
        w.set_fav_on(song.is_some_and(|s| self.library.st.is_favorite(s)));
    }

    pub fn toggle_favorite(&mut self) {
        if !self.has_track || self.state.is_external() {
            return;
        }
        let Some(song) = self.state.queue.current().cloned() else { return };
        self.toggle_favorite_song(song);
    }

    /// The player-bar heart and the song menu's Favourite.
    pub(crate) fn toggle_favorite_song(&mut self, song: Song) {
        let Some((id, on)) = self.library.st.toggle_favorite(&song) else { return };
        self.library_favorites_changed();
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        let session = self.library.st.session_gen();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = library::set_favorite(&client, &token, &id, on);
            post(move |app| app.on_favorite_result(session, song, on, result));
        });
    }

    fn on_favorite_result(&mut self, session: u64, song: Song, on: bool, result: Result<(), NkError>) {
        if !self.library.st.is_session(session) {
            return; // signed out (or in as someone else) while in flight
        }
        let failed = result.is_err();
        self.library.st.on_favorite_result(&song, on, result);
        if self.library.st.token().is_none() {
            self.library_ended();
            return;
        }
        if failed {
            self.library_favorites_changed();
            self.show_notice("Couldn't update favourites");
        }
    }

    /// The favourites list changed locally: refresh the heart and, if loaded, the list.
    fn library_favorites_changed(&mut self) {
        if self.library.st.favorites_loaded {
            self.library_rebuild_favorites();
            self.library_render();
        }
        self.refresh_heart();
    }

    // ---- data ---------------------------------------------------------------------------------

    /// Re-fetches favourites and playlists in the background; what is shown stays until they land.
    pub(crate) fn library_refresh(&mut self) {
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        let session = self.library.st.session_gen();
        let ticket = self.library.st.begin_favorites();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let favorites = library::fetch_favorites(&client, &token);
            post(move |app| app.on_library_favorites(session, ticket, favorites));
            let playlists = library::fetch_playlists(&client, &token);
            post(move |app| app.on_library_playlists(session, playlists));
        });
    }

    fn on_library_favorites(&mut self, session: u64, ticket: u64, result: Result<Vec<Song>, NkError>) {
        if !self.library.st.is_session(session) {
            return; // signed out (or in as someone else) while in flight
        }
        let error = result.as_ref().err().cloned();
        if !self.library.st.on_favorites_from(ticket, result) {
            return; // a newer refresh or a heart toggle superseded this list
        }
        if self.library.st.token().is_none() {
            // `LibraryState` already cleared the session on a 401; finish the app side.
            self.library_ended();
            return;
        }
        match error {
            Some(e) => self.library.favorites_error = Some(e.to_string()),
            None => {
                self.library.favorites_error = None;
                self.library_rebuild_favorites();
            }
        }
        self.library_render();
        self.on_session_changed();
    }

    pub(crate) fn library_rebuild_favorites(&mut self) {
        self.library.favorites_gen += 1;
        let gen = self.library.favorites_gen;
        let songs = &self.library.st.favorites;
        let model = Rc::new(SongsModel::new(
            songs.iter().map(song_row).collect(),
            songs.iter().map(|s| s.cover_url.clone()).collect(),
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_library_favorite_cover(gen, i, rgba))),
        ));
        self.library.favorites_model = Some(model.clone());
        if self.screen == Screen::Library {
            if let Some(w) = self.ui() {
                w.set_lib_favorites(ModelRc::from(model));
            }
        }
    }

    fn on_library_favorite_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.library.favorites_gen {
            if let Some(m) = &self.library.favorites_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    fn on_library_playlists(&mut self, session: u64, result: Result<Vec<Playlist>, NkError>) {
        if !self.library.st.is_session(session) {
            return;
        }
        match result {
            Err(NkError::Http(401)) => return self.library_unauthorized(),
            Err(e) => self.library.playlists_error = Some(e.to_string()),
            Ok(lists) => {
                self.library.playlists_error = None;
                self.library.playlists_loaded = true;
                self.library.st.playlists = lists;
                self.library.cards_gen += 1;
                let gen = self.library.cards_gen;
                let lists = &self.library.st.playlists;
                let model = Rc::new(CardsModel::new(
                    lists.iter().map(card).collect(),
                    lists.iter().map(|p| p.display_cover().map(str::to_owned)).collect(),
                    self.columns,
                    self.requester(ThumbSize::Card, move |i, rgba| post(move |app| app.on_library_card_cover(gen, i, rgba))),
                ));
                self.library.cards = Some(model.clone());
                if self.screen == Screen::Library {
                    if let Some(w) = self.ui() {
                        w.set_lib_playlist_rows(ModelRc::from(model));
                    }
                }
            }
        }
        self.library_render();
    }

    fn on_library_card_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.library.cards_gen {
            if let Some(m) = &self.library.cards {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub(crate) fn library_set_columns(&self, columns: usize) {
        if let Some(m) = &self.library.cards {
            m.set_columns(columns);
        }
    }

    // ---- one playlist ---------------------------------------------------------------------------

    pub fn library_open(&mut self, index: usize) {
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        let Some(p) = self.library.st.playlists.get(index) else { return };
        let id = p.id.clone();
        self.library_show_header(p.clone());
        self.bump_images();
        let gen = self.library.st.open_detail();
        self.library.songs.clear();
        self.library.songs_model = None;
        self.library.showing_songs = true;
        self.library.open_id = Some(id.clone());
        self.library.query.clear();
        self.library.view.clear();
        if let Some(w) = self.ui() {
            w.set_lib_pl_query("".into());
            w.set_lib_songs_state(0);
            w.set_lib_songs(ModelRc::default());
            w.set_lib_showing_songs(true);
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let detail = library::fetch_playlist(&client, &token, &id);
            post(move |app| app.on_library_detail(gen, detail));
        });
    }

    /// Title and subtitle of the open playlist.
    pub(crate) fn library_show_header(&self, p: Playlist) {
        let subtitle = if p.description.is_empty() { card(&p).subtitle.to_string() } else { p.description.clone() };
        if let Some(w) = self.ui() {
            w.set_lib_open_title(p.title.as_str().into());
            w.set_lib_open_subtitle(subtitle.into());
        }
    }

    /// Fetches the open playlist again (after an edit, or to undo one that failed).
    pub(crate) fn library_reload_open(&mut self) {
        let (Some(token), Some(id)) = (self.library.st.token().map(str::to_owned), self.library.open_id.clone()) else {
            return;
        };
        let gen = self.library.st.open_detail();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let detail = library::fetch_playlist(&client, &token, &id);
            post(move |app| app.on_library_detail(gen, detail));
        });
    }

    fn on_library_detail(&mut self, gen: u64, result: Result<Playlist, NkError>) {
        if !self.library.st.accept_detail(gen) {
            return;
        }
        match result {
            Err(NkError::Http(401)) => self.library_unauthorized(),
            Ok(p) => self.library_set_songs(p.songs),
            Err(e) => {
                if let Some(w) = self.ui() {
                    w.set_lib_songs_message(format!("Couldn't load this playlist: {e}").into());
                    w.set_lib_songs_state(2);
                }
            }
        }
    }

    /// Shows `songs` as the open playlist.
    pub(crate) fn library_set_songs(&mut self, songs: Vec<Song>) {
        self.library.songs = songs;
        self.library_render_songs();
    }

    /// The open playlist's songs that match the search box.
    fn library_render_songs(&mut self) {
        let Some(w) = self.ui() else { return };
        self.library.view = filter(&self.library.songs, &self.library.query);
        if self.library.view.is_empty() {
            self.library.songs_model = None;
            w.set_lib_songs(ModelRc::default());
            let message = if self.library.songs.is_empty() {
                "This playlist has no songs yet. Add some from any song's ⋯ menu.".to_owned()
            } else {
                format!("No songs match “{}”.", self.library.query.trim())
            };
            w.set_lib_songs_message(message.into());
            w.set_lib_songs_state(2);
            return;
        }
        let visible = self.library_visible();
        self.library.songs_gen += 1;
        let sgen = self.library.songs_gen;
        let model = Rc::new(SongsModel::new(
            visible.iter().map(song_row).collect(),
            visible.iter().map(|s| s.cover_url.clone()).collect(),
            self.requester(ThumbSize::List, move |i, rgba| post(move |app| app.on_library_song_cover(sgen, i, rgba))),
        ));
        self.library.songs_model = Some(model.clone());
        w.set_lib_songs(ModelRc::from(model));
        w.set_lib_songs_state(1);
    }

    /// The open playlist's songs as listed (search applied).
    fn library_visible(&self) -> Vec<Song> {
        self.library.view.iter().filter_map(|&i| self.library.songs.get(i).cloned()).collect()
    }

    /// The open playlist's index of on-screen row `row`.
    pub(crate) fn library_open_row(&self, row: usize) -> Option<usize> {
        self.library.view.get(row).copied()
    }

    pub fn library_search(&mut self, query: &str) {
        self.library.query = query.to_owned();
        if self.library.songs.is_empty() {
            return; // still loading, failed to load, or the playlist has no songs
        }
        self.bump_images();
        self.library_render_songs();
    }

    pub fn library_play_order(&mut self, from_last: bool) {
        self.play_songs_ordered(self.library_visible(), from_last);
    }

    pub fn library_shuffle_play(&mut self) {
        self.shuffle_play_songs(self.library_visible());
    }

    /// The open playlist's songs (for editing).
    pub(crate) fn library_open_songs(&self) -> Option<&[Song]> {
        self.library.showing_songs.then_some(self.library.songs.as_slice())
    }

    fn on_library_song_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.library.songs_gen {
            if let Some(m) = &self.library.songs_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn library_back(&mut self) {
        self.bump_images();
        self.library.st.open_detail(); // drops a detail still in flight
        self.library.showing_songs = false;
        self.library.open_id = None;
        self.library.query.clear();
        self.library.view.clear();
        self.library.songs.clear();
        self.library.songs_model = None;
        self.library.songs_gen += 1;
        if let Some(w) = self.ui() {
            w.set_lib_showing_songs(false);
            w.set_lib_songs(ModelRc::default());
        }
    }

    // ---- playback -------------------------------------------------------------------------------

    pub fn library_play_favorite(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.library_play_favorite(row));
            return;
        }
        if let Some(url) = self.state.play_list(self.library.st.favorites.clone(), row) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }

    /// Click on the open playlist: plays the listed (searched) songs from there.
    pub fn library_play(&mut self, row: usize) {
        self.play_songs_from(self.library_visible(), row);
    }

    // ---- binding --------------------------------------------------------------------------------

    pub(crate) fn library_render(&self) {
        let Some(w) = self.ui() else { return };
        let lib = &self.library;
        match &lib.st.session {
            Session::SignedOut { message } => {
                w.set_lib_session(0);
                w.set_lib_sign_in_message(message.clone().unwrap_or_default().into());
            }
            Session::SigningIn => {
                w.set_lib_session(1);
                w.set_lib_sign_in_message("".into());
            }
            Session::WaitingForBrowser => {
                w.set_lib_session(3);
                w.set_lib_sign_in_message("".into());
            }
            Session::SignedIn { claims, .. } => {
                w.set_lib_session(2);
                w.set_lib_user_name(claims.username.as_str().into());
            }
        }
        let favs = &lib.st.favorites;
        w.set_lib_favorites_label(
            if lib.st.favorites_loaded { format!("Favourites ({})", favs.len()) } else { "Favourites".into() }.into(),
        );
        w.set_lib_playlists_label(
            if lib.playlists_loaded { format!("Playlists ({})", lib.st.playlists.len()) } else { "Playlists".into() }.into(),
        );
        let (state, message) = match (lib.st.favorites_loaded, &lib.favorites_error) {
            (true, _) if favs.is_empty() => (2, EMPTY_FAVORITES.to_owned()),
            (true, _) => (1, String::new()),
            (false, Some(e)) => (2, format!("Couldn't load favourites: {e}")),
            (false, None) => (0, String::new()),
        };
        w.set_lib_favorites_state(state);
        w.set_lib_favorites_message(message.into());
        let (state, message) = match (lib.playlists_loaded, &lib.playlists_error) {
            (true, _) if lib.st.playlists.is_empty() => (2, EMPTY_PLAYLISTS.to_owned()),
            (true, _) => (1, String::new()),
            (false, Some(e)) => (2, format!("Couldn't load playlists: {e}")),
            (false, None) => (0, String::new()),
        };
        w.set_lib_playlists_state(state);
        w.set_lib_playlists_message(message.into());
        w.set_lib_showing_songs(lib.showing_songs);
    }
}

impl App {
    /// Row `row` of the list on screen: an open playlist, else the favourites.
    pub(crate) fn library_song_at(&self, row: usize) -> Option<Song> {
        if self.library.showing_songs {
            return self.library_open_row(row).and_then(|i| self.library.songs.get(i).cloned());
        }
        self.library.st.favorites.get(row).cloned()
    }
}
