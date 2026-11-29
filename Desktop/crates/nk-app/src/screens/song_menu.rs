//! The "⋯" song menu, the new / edit playlist dialog, the delete confirmation, and the playlist
//! changes they make. Changes show at once; when the server refuses one, the playlist is fetched
//! again and a notice says so. A 401 ends the session, like favourites.
use crate::app::{post, App};
use crate::screens::Screen;
use crate::MenuFlags;
use nk_app::song_menu::{move_item, playlist_name, MenuContext, MenuItems};
use nk_core::api::{library, song_info};
use nk_core::models::{Playlist, Song};
use nk_core::NkError;
use slint::{ModelRc, SharedString, VecModel};

/// A move or remove on one of your playlists, waiting its turn to reach the server.
pub struct PlaylistEdit {
    session: u64,
    token: String,
    playlist_id: String,
    change: Change,
    failed: &'static str,
}

enum Change {
    Order { before: Vec<String>, after: Vec<String> },
    Remove { song_id: String },
}

/// The song a menu is open on.
pub struct MenuTarget {
    song: Song,
    /// Row in your own open playlist, when opened there.
    own_row: Option<usize>,
}

pub enum PlaylistDialog {
    New { then_add: Option<Song> },
    Edit { id: String },
}

pub enum Confirm {
    DeletePlaylist { id: String, name: String },
    /// The host leaves (and so ends) the room; then runs `ListenState::after_leave`.
    LeaveRoom,
    /// The host removes a listener.
    Kick { user_id: String },
    /// The host closes the room.
    CloseRoom,
}

fn quoted(name: &str) -> String {
    format!("\u{201c}{name}\u{201d}")
}

impl App {
    // ---- the menu -----------------------------------------------------------------------------

    /// `list` -1 is the playing song, -2 the Song info page's song; otherwise a row on screen.
    pub fn song_menu_open(&mut self, list: i32, row: usize, x: f32, y: f32) {
        let (song, own_row) = match list {
            -1 if self.has_track && !self.state.is_external() => (self.state.queue.current().cloned(), None),
            -1 => (None, None),
            _ if self.screen == Screen::SongInfo => (self.song_info_song_at(list, row), None),
            _ => {
                let own = (self.screen == Screen::Library && self.library_open_songs().is_some())
                    .then(|| self.library_open_row(row))
                    .flatten();
                (self.visible_song(list, row), own)
            }
        };
        let Some(song) = song else { return };
        let signed_in = self.library.st.token().is_some();
        let own_len = self.library_open_songs().map_or(0, <[Song]>::len);
        let items = MenuItems::for_context(&MenuContext {
            has_server_id: song.server_id.is_some(),
            signed_in,
            own_playlist_row: own_row.map(|r| (r, own_len)),
        });
        let names: Vec<SharedString> = self.library.st.playlists.iter().map(|p| p.title.as_str().into()).collect();
        if let Some(w) = self.ui() {
            w.set_menu_x(x);
            w.set_menu_y(y);
            w.set_menu_title(song.title.as_str().into());
            w.set_menu_artist(song.cover_artists.as_str().into());
            w.set_menu_flags(MenuFlags {
                queue: items.queue,
                favourite: items.favourite,
                add_to_playlist: items.add_to_playlist,
                info: items.info,
                link: items.link,
                move_up: items.move_up,
                move_down: items.move_down,
                remove: items.remove,
            });
            w.set_menu_fav_on(self.library.st.is_favorite(&song));
            w.set_menu_playlists(ModelRc::new(VecModel::from(names)));
            w.set_menu_page(0);
            w.set_menu_open(true);
        }
        self.menu = Some(MenuTarget { song, own_row });
    }

    /// Closes the menu; true if it was open.
    pub fn song_menu_close(&mut self) -> bool {
        let was = self.menu.take().is_some();
        if let Some(w) = self.ui() {
            w.set_menu_open(false);
            w.set_menu_playlists(ModelRc::default());
        }
        was
    }

    pub fn song_menu_action(&mut self, action: i32) {
        let Some(target) = self.menu.take() else { return };
        self.song_menu_close();
        let MenuTarget { song, own_row } = target;
        // The playlist may have re-rendered since the menu opened: follow the song, not the row.
        let own_row = own_row.and_then(|row| match (&song.server_id, self.library_open_songs()) {
            (Some(id), Some(songs)) => {
                let ids: Vec<Option<&str>> = songs.iter().map(|s| s.server_id.as_deref()).collect();
                nk_app::song_menu::current_row(&ids, row, id)
            }
            _ => Some(row),
        });
        let link = song.server_id.as_deref().map(song_info::song_link);
        match action {
            0 | 1 => self.enqueue_song(song, action == 0),
            2 => self.toggle_favorite_song(song),
            4 => self.song_info_open(song),
            5 => {
                let Some(link) = link else { return };
                match nk_app::platform::copy_text(&link) {
                    Ok(()) => self.show_notice("Link copied"),
                    Err(_) => self.show_notice("Couldn't copy the link"),
                }
            }
            6 => {
                if let Some(link) = link {
                    let _ = nk_app::platform::open_url(&link);
                }
            }
            7 | 8 => {
                if let Some(row) = own_row {
                    self.playlist_move_song(row, action == 7);
                }
            }
            9 => {
                if let Some(row) = own_row {
                    self.playlist_remove_song(row);
                }
            }
            _ => {}
        }
    }

    pub fn song_menu_add_to(&mut self, index: usize) {
        let Some(target) = self.menu.take() else { return };
        self.song_menu_close();
        let Some(p) = self.library.st.playlists.get(index).cloned() else { return };
        self.playlist_add_song(p.id, p.title, target.song);
    }

    pub fn song_menu_new_playlist(&mut self) {
        let Some(target) = self.menu.take() else { return };
        self.song_menu_close();
        self.playlist_dialog_open(PlaylistDialog::New { then_add: Some(target.song) }, "", "", false);
    }

    // ---- new / edit dialog --------------------------------------------------------------------

    pub fn library_new_playlist(&mut self) {
        self.playlist_dialog_open(PlaylistDialog::New { then_add: None }, "", "", false);
    }

    pub fn library_edit_playlist(&mut self) {
        let Some(p) = self.open_playlist() else { return };
        self.playlist_dialog_open(PlaylistDialog::Edit { id: p.id.clone() }, &p.title, &p.description, p.is_public);
    }

    fn open_playlist(&self) -> Option<Playlist> {
        let id = self.library.open_id.as_deref()?;
        self.library.st.playlists.iter().find(|p| p.id == id).cloned()
    }

    fn playlist_dialog_open(&mut self, kind: PlaylistDialog, name: &str, description: &str, public: bool) {
        let editing = matches!(kind, PlaylistDialog::Edit { .. });
        self.pl_dialog = Some(kind);
        self.pl_ticket.next();
        if let Some(w) = self.ui() {
            w.set_pl_title(if editing { "Edit playlist" } else { "New playlist" }.into());
            w.set_pl_save_label(if editing { "Save" } else { "Create" }.into());
            w.set_pl_name(name.into());
            w.set_pl_description(description.into());
            w.set_pl_public(public);
            w.set_pl_message("".into());
            w.set_pl_busy(false);
            w.set_pl_open(true);
        }
    }

    /// Closes the dialog; true if it was open.
    pub fn playlist_dialog_close(&mut self) -> bool {
        let was = self.pl_dialog.take().is_some();
        if let Some(w) = self.ui() {
            w.set_pl_open(false);
            w.set_pl_busy(false);
        }
        was
    }

    pub fn playlist_dialog_save(&mut self, name: &str, description: &str, public: bool) {
        let Some(kind) = self.pl_dialog.as_ref() else { return };
        let name = match playlist_name(name) {
            Ok(n) => n,
            Err(message) => {
                if let Some(w) = self.ui() {
                    w.set_pl_message(message.into());
                }
                return;
            }
        };
        let Some(token) = self.library.st.token().map(str::to_owned) else {
            self.playlist_dialog_close();
            return self.show_notice("Sign in to make playlists");
        };
        let id = match kind {
            PlaylistDialog::Edit { id } => Some(id.clone()),
            PlaylistDialog::New { .. } => None,
        };
        if let Some(w) = self.ui() {
            w.set_pl_busy(true);
            w.set_pl_message("".into());
        }
        let session = self.library.st.session_gen();
        let ticket = self.pl_ticket.current();
        let client = self.client.clone();
        let description = description.trim().to_owned();
        std::thread::spawn(move || {
            let result = library::save_playlist(&client, &token, id.as_deref(), &name, &description, public);
            post(move |app| app.on_playlist_saved(session, ticket, name, description, public, result));
        });
    }

    fn on_playlist_saved(
        &mut self,
        session: u64,
        ticket: u64,
        name: String,
        description: String,
        public: bool,
        result: Result<String, NkError>,
    ) {
        // A reply for a dialog that was cancelled (maybe with another opened since) is dropped.
        if !self.library.st.is_session(session) || self.pl_dialog.is_none() || !self.pl_ticket.is_current(ticket) {
            return;
        }
        let id = match result {
            Err(NkError::Http(401)) => {
                self.playlist_dialog_close();
                return self.library_unauthorized();
            }
            Err(e) => {
                if let Some(w) = self.ui() {
                    w.set_pl_busy(false);
                    w.set_pl_message(format!("Couldn't save: {e}").into());
                }
                return;
            }
            Ok(id) => id,
        };
        let kind = self.pl_dialog.take();
        self.playlist_dialog_close();
        match kind {
            Some(PlaylistDialog::New { then_add }) => {
                self.show_notice(&format!("Created {}", quoted(&name)));
                if let Some(song) = then_add {
                    self.playlist_add_song(id, name, song);
                }
            }
            Some(PlaylistDialog::Edit { id: edited }) => {
                if let Some(p) = self.library.st.playlists.iter_mut().find(|p| p.id == edited) {
                    p.title = name;
                    p.description = description;
                    p.is_public = public;
                    let p = p.clone();
                    if self.library.open_id.as_deref() == Some(edited.as_str()) {
                        self.library_show_header(p);
                    }
                }
            }
            None => {}
        }
        self.library_refresh();
    }

    // ---- delete -------------------------------------------------------------------------------

    pub fn library_delete_playlist(&mut self) {
        let Some(p) = self.open_playlist() else { return };
        if let Some(w) = self.ui() {
            w.set_confirm_title("Delete playlist?".into());
            w.set_confirm_text(format!("{} will be deleted for good. This can't be undone.", quoted(&p.title)).into());
            w.set_confirm_label("Delete".into());
            w.set_confirm_busy(false);
            w.set_confirm_open(true);
        }
        self.confirm = Some(Confirm::DeletePlaylist { id: p.id, name: p.title });
    }

    /// Closes the confirmation; true if it was open.
    pub fn confirm_close(&mut self) -> bool {
        let was = self.confirm.take().is_some();
        self.listen.after_leave = None;
        if let Some(w) = self.ui() {
            w.set_confirm_open(false);
            w.set_confirm_busy(false);
        }
        was
    }

    pub fn confirm_yes(&mut self) {
        if matches!(self.confirm, Some(Confirm::LeaveRoom | Confirm::Kick { .. } | Confirm::CloseRoom)) {
            self.listen_confirm_yes();
            return;
        }
        let Some(Confirm::DeletePlaylist { id, name }) = self.confirm.as_ref() else { return };
        let (id, name) = (id.clone(), name.clone());
        let Some(token) = self.library.st.token().map(str::to_owned) else {
            self.confirm_close();
            return;
        };
        if let Some(w) = self.ui() {
            w.set_confirm_busy(true);
        }
        let session = self.library.st.session_gen();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = library::delete_playlist(&client, &token, &id);
            post(move |app| app.on_playlist_deleted(session, id, name, result));
        });
    }

    fn on_playlist_deleted(&mut self, session: u64, id: String, name: String, result: Result<(), NkError>) {
        if !self.library.st.is_session(session) {
            return;
        }
        self.confirm_close();
        match result {
            Err(NkError::Http(401)) => self.library_unauthorized(),
            Err(e) => self.show_notice(&format!("Couldn't delete {}: {e}", quoted(&name))),
            Ok(()) => {
                self.library.st.playlists.retain(|p| p.id != id);
                if self.library.open_id.as_deref() == Some(id.as_str()) {
                    self.library_back();
                }
                self.show_notice(&format!("Deleted {}", quoted(&name)));
                self.library_refresh();
            }
        }
    }

    // ---- songs in a playlist ------------------------------------------------------------------

    fn playlist_add_song(&mut self, playlist_id: String, playlist_name: String, song: Song) {
        let Some(song_id) = song.server_id.clone() else { return };
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        let session = self.library.st.session_gen();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = library::add_song(&client, &token, &playlist_id, &song_id);
            post(move |app| app.on_playlist_song_added(session, playlist_id, playlist_name, result));
        });
    }

    fn on_playlist_song_added(&mut self, session: u64, playlist_id: String, name: String, result: Result<(), NkError>) {
        if !self.library.st.is_session(session) {
            return;
        }
        match result {
            Err(NkError::Http(401)) => self.library_unauthorized(),
            Err(e) => self.show_notice(&format!("Couldn't add to {}: {e}", quoted(&name))),
            Ok(()) => {
                self.show_notice(&format!("Added to {}", quoted(&name)));
                if self.library.open_id.as_deref() == Some(playlist_id.as_str()) {
                    self.library_reload_open();
                }
                self.library_refresh();
            }
        }
    }

    fn playlist_move_song(&mut self, row: usize, up: bool) {
        let (Some(pid), Some(songs)) = (self.library.open_id.clone(), self.library_open_songs()) else { return };
        let Some(to) = (if up { row.checked_sub(1) } else { Some(row + 1) }) else { return };
        let Some(after) = move_item(songs, row, to) else { return };
        let ids = |l: &[Song]| l.iter().map(|s| s.server_id.clone()).collect::<Option<Vec<String>>>();
        let (Some(before_ids), Some(after_ids)) = (ids(songs), ids(&after)) else {
            return self.show_notice("This playlist has songs that can't be moved here");
        };
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        self.library_set_songs(after);
        self.playlist_edit(PlaylistEdit {
            session: self.library.st.session_gen(),
            token,
            playlist_id: pid,
            change: Change::Order { before: before_ids, after: after_ids },
            failed: "Couldn't move the song",
        });
    }

    fn playlist_remove_song(&mut self, row: usize) {
        let (Some(pid), Some(songs)) = (self.library.open_id.clone(), self.library_open_songs()) else { return };
        let Some(song_id) = songs.get(row).and_then(|s| s.server_id.clone()) else { return };
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        let mut after = songs.to_vec();
        after.remove(row);
        self.library_set_songs(after);
        self.playlist_edit(PlaylistEdit {
            session: self.library.st.session_gen(),
            token,
            playlist_id: pid,
            change: Change::Remove { song_id },
            failed: "Couldn't remove the song",
        });
    }

    /// Sends `edit` now, or after the ones before it.
    fn playlist_edit(&mut self, edit: PlaylistEdit) {
        if let Some(edit) = self.pl_edits.submit(edit) {
            self.playlist_edit_send(edit);
        }
    }

    fn playlist_edit_send(&self, edit: PlaylistEdit) {
        let client = self.client.clone();
        std::thread::spawn(move || {
            let PlaylistEdit { session, token, playlist_id, change, failed } = edit;
            let result = match &change {
                Change::Order { before, after } => library::save_order(&client, &token, &playlist_id, before, after),
                Change::Remove { song_id } => library::remove_song(&client, &token, &playlist_id, song_id),
            };
            post(move |app| app.on_playlist_changed(session, playlist_id, failed, result));
        });
    }

    /// A move or remove finished: send the next one, or on failure drop the rest and show the
    /// server's version again.
    fn on_playlist_changed(&mut self, session: u64, playlist_id: String, failed: &str, result: Result<(), NkError>) {
        let current = self.library.st.is_session(session);
        let next = self.pl_edits.finish(current && result.is_ok());
        if let Some(edit) = next {
            self.playlist_edit_send(edit);
            return;
        }
        if !current {
            return;
        }
        match result {
            Err(NkError::Http(401)) => self.library_unauthorized(),
            Err(e) => {
                self.show_notice(&format!("{failed}: {e}"));
                if self.library.open_id.as_deref() == Some(playlist_id.as_str()) {
                    self.library_reload_open();
                }
            }
            Ok(()) => self.library_refresh(),
        }
    }
}
