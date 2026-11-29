//! Listen Along hosting: create a room, role and permissions, host/co-host playback control
//! (the room stays the source of truth, as on the site), position reports and auto-advance.
use crate::app::{post, song_row, with_app, App};
use crate::images::to_slint;
use crate::models::SongsModel;
use crate::screens::song_menu::Confirm;
use crate::PickPlaylistRow;
use nk_app::listen_host::{
    controls, in_queue, is_leader, merge_playlists, move_targets, next_repeat, queue_items, repeat_index, role,
    room_name_ok, Controls, Role, ROOM_NAME_MAX,
};
use nk_core::images::{Rgba, ThumbSize};
use nk_app::state::Session;
use nk_core::api::explore::{self, Sort};
use nk_core::api::library;
use nk_core::listen::{Command, CreateRoom, QueueItem, RepeatMode, RoomSettings, Target, WsProfile};
use nk_core::models::{Playlist, Song};
use nk_core::NkError;
use slint::{Model, ModelRc, Timer, TimerMode, VecModel};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How often a leader checks whether to send `ReportPosition` (site: 5 s).
pub(crate) const REPORT_EVERY: Duration = Duration::from_secs(5);

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(u64::MAX as u128) as u64)
}

/// The bar's repeat index for a room repeat mode (0 off, 2 all, 1 one — the bar's own mapping).
pub(crate) fn bar_repeat(m: RepeatMode) -> i32 {
    repeat_index(m)
}

impl App {
    /// Our ids as the room may know them: the token's id, then the profile's if different.
    pub(crate) fn listen_my_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        if let Some(id) = self.own_user_id().filter(|s| !s.is_empty()) {
            ids.push(id);
        }
        if let Some(p) = self.profile.user() {
            if !p.user_id.is_empty() && !ids.contains(&p.user_id) {
                ids.push(p.user_id.clone());
            }
        }
        ids
    }

    /// Identity params for the connect URL (signed in only), like the site sends.
    pub(crate) fn listen_ws_profile(&self) -> Option<WsProfile> {
        let Session::SignedIn { claims, .. } = &self.library.st.session else { return None };
        let profile = self.profile.user();
        let display_name = profile
            .map(|p| p.display_name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| claims.username.clone());
        let avatar_url = profile.and_then(|p| p.avatar_url.clone()).or_else(|| Some(claims.avatar_url()));
        Some(WsProfile {
            user_id: claims.user_id.clone(),
            display_name,
            avatar_url,
            level: profile.map_or(0, |p| p.level),
        })
    }

    pub(crate) fn listen_role(&self) -> Role {
        self.listen.role
    }

    pub(crate) fn listen_is_leader(&self) -> bool {
        self.listen.joined && is_leader(self.listen.role)
    }

    pub(crate) fn listen_controls(&self) -> Controls {
        let settings = self.listen.room.as_ref().map(|r| r.settings.clone()).unwrap_or_default();
        if !self.listen.joined {
            return Controls::default();
        }
        controls(self.listen.role, &settings)
    }

    /// Send one room command; a local failure shows `fail` in the player bar.
    pub(crate) fn listen_send(&mut self, cmd: Command, fail: &str) -> bool {
        let sent = self.listen.conn.as_ref().is_some_and(|c| c.send(&cmd).is_ok());
        if !sent {
            self.show_notice(fail);
        }
        sent
    }

    /// Recompute our role after `RoomState` / `CoHostsUpdated`, and push it to the bar.
    /// Returns false when a room we hosted no longer names us host (the room has ended).
    pub(crate) fn listen_refresh_role(&mut self) -> bool {
        let ids = self.listen_my_ids();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let new_role = self.listen.room.as_ref().map_or(Role::Listener, |r| role(r, &refs));
        if self.listen.hosting && new_role != Role::Host {
            return false;
        }
        if new_role == Role::Host {
            self.listen.hosting = true;
        }
        if new_role != self.listen.role {
            self.listen.role = new_role;
            self.listen.report.force();
        }
        self.listen_bar_controls();
        true
    }

    /// Player-bar buttons for the current role (leaders drive the room from the bar).
    pub(crate) fn listen_bar_controls(&mut self) {
        let in_room = self.state.is_room();
        let c = self.listen_controls();
        let leader = in_room && self.listen_is_leader();
        let repeat = bar_repeat(self.listen.repeat);
        if let Some(w) = self.ui() {
            w.set_room_leader(leader);
            w.set_room_skip(in_room && c.skip);
            if in_room {
                w.set_repeat(if leader { repeat } else { 0 });
            }
        }
        self.listen_host_render();
    }

    /// Create a room: connect with `action=create`, then send the starting playlist.
    pub(crate) fn listen_create(&mut self, name: String, settings: RoomSettings, songs: Vec<Song>) {
        let items = queue_items(&songs);
        let skipped = songs.len() - items.len();
        let on_open = if items.is_empty() { Vec::new() } else { vec![Command::SetPlaylist(items).to_frame()] };
        self.listen.pending_on_open = on_open;
        self.listen_join(Target::Create(CreateRoom { name, settings }));
        if skipped > 0 {
            self.show_notice(&format!("{skipped} songs couldn't be added"));
        }
    }

    // ---- leader playback --------------------------------------------------------------------

    /// Leader play/pause: tell the room and apply at once (the site does both).
    pub(crate) fn listen_leader_toggle(&mut self) {
        if self.playing {
            if self.listen_send(Command::Pause, "Couldn't change playback") {
                self.engine.pause();
                self.set_playing(false);
            }
        } else if self.listen_send(Command::Play, "Couldn't change playback") {
            if self.has_track && !self.listen.ended {
                self.engine.play();
                self.set_playing(true);
            }
        }
        self.listen.report.force();
    }

    /// Leader seek: seek here, then tell the room.
    pub(crate) fn listen_leader_seek(&mut self, ms: i32) {
        if !self.has_track {
            return;
        }
        let ms = ms.max(0) as u64;
        if self.listen_send(Command::Seek(ms as f64 / 1000.0), "Couldn't seek") {
            self.listen_seek(ms);
            self.listen.report.force();
        }
    }

    pub(crate) fn listen_room_next(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::SkipNext, "Couldn't skip");
        } else if self.listen_controls().skip {
            self.listen_send(Command::ListenerSkipNext, "Couldn't skip");
        }
    }

    pub(crate) fn listen_room_previous(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::SkipPrevious, "Couldn't skip");
        }
    }

    pub(crate) fn listen_room_shuffle(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::ShuffleQueue, "Couldn't shuffle");
        }
    }

    pub(crate) fn listen_room_repeat(&mut self) {
        if self.listen_is_leader() {
            let next = next_repeat(self.listen.repeat);
            self.listen_send(Command::SetRepeatMode(next), "Couldn't change repeat");
        }
    }

    /// Called every sync tick: position reports and auto-advance retries (leaders only).
    pub(crate) fn listen_host_tick(&mut self) {
        if !self.listen_is_leader() {
            return;
        }
        if self.listen.advance.tick(now_ms()) && !self.listen_send(Command::AutoAdvance, "Couldn't move to the next song") {
            self.listen.advance.send_failed();
        }
        let due_check = self.listen.report_at.is_none_or(|t| t.elapsed() >= REPORT_EVERY);
        if due_check && self.has_track && !self.listen.loading && !self.listen.ended {
            self.listen.report_at = Some(Instant::now());
            let pos = self.position_ms.max(0) as u64;
            if self.listen.report.due(pos, self.playing) {
                let cmd = Command::ReportPosition { position_secs: pos as f64 / 1000.0, playing: self.playing };
                if self.listen.conn.as_ref().is_some_and(|c| c.send(&cmd).is_err()) {
                    self.listen.report.force();
                }
            }
        }
    }

    /// Our song ended: a leader asks the room to move on.
    pub(crate) fn listen_host_on_ended(&mut self) {
        if !self.listen_is_leader() {
            return;
        }
        let Some(item) = self.listen.loaded_item.clone() else { return };
        if self.listen.advance.on_end(&item, now_ms()) && !self.listen_send(Command::AutoAdvance, "Couldn't move to the next song") {
            self.listen.advance.send_failed();
        }
    }
}

// ---- leaving while hosting, and host confirmations -------------------------------------------

impl App {
    pub(crate) fn listen_guard_needed(&self) -> bool {
        nk_app::listen_host::guard_needed(self.listen.role, self.listen.joined)
    }

    fn listen_open_confirm(&mut self, title: &str, text: &str, label: &str, c: Confirm) {
        if let Some(w) = self.ui() {
            w.set_confirm_title(title.into());
            w.set_confirm_text(text.into());
            w.set_confirm_label(label.into());
            w.set_confirm_busy(false);
            w.set_confirm_open(true);
        }
        self.confirm = Some(c);
    }

    /// Ask the host before leaving; on "Leave anyway" leave, then run `then`.
    pub(crate) fn listen_confirm_leave(&mut self, then: impl FnOnce(&mut App) + 'static) {
        self.listen_open_confirm(
            "Leave the room?",
            "You're the host. Leaving ends the room for everyone.",
            "Leave anyway",
            Confirm::LeaveRoom,
        );
        self.listen.after_leave = Some(Box::new(then));
    }

    /// The Leave button and the Stop media key.
    pub fn listen_leave_ask(&mut self) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(|_| {});
        } else {
            self.listen_leave();
        }
    }

    pub(crate) fn listen_confirm_kick(&mut self, user_id: &str, name: &str) {
        self.listen_open_confirm(
            "Remove from the room?",
            &format!("{name} will be removed from the room."),
            "Remove",
            Confirm::Kick { user_id: user_id.to_owned() },
        );
    }

    pub(crate) fn listen_confirm_close_room(&mut self) {
        self.listen_open_confirm("Close the room?", "Everyone will be disconnected.", "Close room", Confirm::CloseRoom);
    }

    /// "Yes" on one of the hosting confirmations.
    pub(crate) fn listen_confirm_yes(&mut self) {
        let confirm = self.confirm.take();
        let then = self.listen.after_leave.take();
        if let Some(w) = self.ui() {
            w.set_confirm_open(false);
            w.set_confirm_busy(false);
        }
        match confirm {
            Some(Confirm::LeaveRoom) => {
                self.listen_leave();
                if let Some(f) = then {
                    f(self);
                }
            }
            Some(Confirm::Kick { user_id }) => {
                self.listen_send(Command::KickUser(user_id), "Couldn't remove them");
            }
            Some(Confirm::CloseRoom) => {
                self.listen_send(Command::CloseRoom, "Couldn't close the room");
            }
            _ => {}
        }
    }
}

// ---- the "Create a room" dialog ---------------------------------------------------------------

/// Wait this long after typing before searching public playlists.
const PICK_SEARCH_DELAY: Duration = Duration::from_millis(300);

/// A playlist the picker can show: `(id, title, song_count)`.
type PickEntry = (String, String, u32);

/// State of the "Create a room" dialog (dropped on close).
#[derive(Default)]
pub(crate) struct CreateUi {
    pub(crate) open: bool,
    /// The room's "Add playlists" (sets the queue) rather than "Create a room".
    pub(crate) for_room: bool,
    busy: bool,
    /// Bumped on open and close, so a late playlist fetch never lands on another dialog.
    gen: u64,
    /// Chosen playlists `(id, title)`, in the order picked.
    picked: Vec<(String, String)>,
    mine: Vec<PickEntry>,
    public: Vec<PickEntry>,
    mine_model: Option<Rc<VecModel<PickPlaylistRow>>>,
    public_model: Option<Rc<VecModel<PickPlaylistRow>>>,
    search_gen: u64,
    search_timer: Option<Timer>,
}

impl CreateUi {
    fn is_picked(&self, id: &str) -> bool {
        self.picked.iter().any(|(p, _)| p == id)
    }

    fn rows(&self, list: &[PickEntry]) -> Vec<PickPlaylistRow> {
        list.iter()
            .map(|(id, title, n)| PickPlaylistRow {
                id: id.as_str().into(),
                title: title.as_str().into(),
                count: (if *n == 1 { "1 song".to_owned() } else { format!("{n} songs") }).into(),
                picked: self.is_picked(id),
            })
            .collect()
    }
}

fn entries(list: Vec<Playlist>) -> Vec<PickEntry> {
    list.into_iter().map(|p| (p.id, p.title, p.song_count)).collect()
}

impl App {
    /// "Create room": sign-in first for guests; a host is asked before leaving their room.
    pub fn listen_create_open(&mut self) {
        let Some(token) = self.library.st.token().map(str::to_owned) else {
            self.profile_open_sign_in();
            return;
        };
        if self.listen_guard_needed() {
            self.listen_confirm_leave(|a| a.listen_create_open());
            return;
        }
        self.listen_picker_open(false, token);
    }

    /// "Add playlist" in a room we lead.
    pub fn listen_add_playlist_open(&mut self) {
        if !self.listen_controls().edit_queue {
            return;
        }
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        self.listen_picker_open(true, token);
    }

    fn listen_picker_open(&mut self, for_room: bool, token: String) {
        let gen = self.listen.create.gen + 1;
        let mine = entries(self.library.st.playlists.clone());
        let fetch_mine = mine.is_empty();
        let mut c = CreateUi { open: true, for_room, gen, mine, search_gen: self.listen.create.search_gen + 1, ..Default::default() };
        let mine_model = Rc::new(VecModel::from(c.rows(&c.mine)));
        let public_model = Rc::new(VecModel::<PickPlaylistRow>::default());
        c.mine_model = Some(mine_model.clone());
        c.public_model = Some(public_model.clone());
        self.listen.create = c;
        if let Some(w) = self.ui() {
            w.set_la_create_name("".into());
            w.set_la_create_name_ok(false);
            w.set_la_create_public(true);
            w.set_la_create_add(false);
            w.set_la_create_control(false);
            w.set_la_create_message("".into());
            w.set_la_create_busy(false);
            w.set_la_pick_tab(0);
            w.set_la_pick_query("".into());
            w.set_la_pick_loading(fetch_mine);
            w.set_la_pick_count(0);
            w.set_la_pick_mine(ModelRc::from(mine_model));
            w.set_la_pick_public(ModelRc::from(public_model));
            w.set_la_create_open(!for_room);
            w.set_la_addpl_open(for_room);
        }
        if fetch_mine {
            // The library list is loaded on the Library screen; fetch our own copy if it isn't.
            let client = self.client.clone();
            std::thread::spawn(move || {
                let res = library::fetch_playlists(&client, &token);
                post(move |a| a.on_listen_pick_mine(gen, res));
            });
        }
    }

    fn on_listen_pick_mine(&mut self, gen: u64, res: Result<Vec<Playlist>, NkError>) {
        let c = &mut self.listen.create;
        if !c.open || c.gen != gen {
            return;
        }
        if let Ok(list) = res {
            c.mine = entries(list);
            if let Some(m) = &c.mine_model {
                m.set_vec(c.rows(&c.mine));
            }
        }
        if let Some(w) = self.ui() {
            w.set_la_pick_loading(false);
        }
    }

    /// Close the dialog; false when it wasn't open (Escape falls through).
    pub(crate) fn listen_create_close(&mut self) -> bool {
        if !self.listen.create.open {
            return false;
        }
        let (gen, search_gen) = (self.listen.create.gen + 1, self.listen.create.search_gen + 1);
        self.listen.create = CreateUi { gen, search_gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_la_create_open(false);
            w.set_la_addpl_open(false);
            w.set_la_create_busy(false);
            w.set_la_pick_mine(ModelRc::default());
            w.set_la_pick_public(ModelRc::default());
        }
        true
    }

    pub fn listen_create_cancel(&mut self) {
        self.listen_create_close();
    }

    pub fn listen_create_name_edited(&mut self, text: &str) {
        let too_long = text.trim().chars().count() > ROOM_NAME_MAX;
        if let Some(w) = self.ui() {
            w.set_la_create_name_ok(room_name_ok(text));
            let msg = if too_long { format!("Room names can be up to {ROOM_NAME_MAX} characters.") } else { String::new() };
            w.set_la_create_message(msg.into());
        }
    }

    /// Pick or unpick a playlist from either tab.
    pub fn listen_pick_toggle(&mut self, id: &str, public: bool) {
        let c = &mut self.listen.create;
        if !c.open || c.busy {
            return;
        }
        if let Some(i) = c.picked.iter().position(|(p, _)| p == id) {
            c.picked.remove(i);
        } else {
            let list = if public { &c.public } else { &c.mine };
            let Some(title) = list.iter().find(|e| e.0 == id).map(|e| e.1.clone()) else { return };
            c.picked.push((id.to_owned(), title));
        }
        let on = c.is_picked(id);
        for m in [&c.mine_model, &c.public_model].into_iter().flatten() {
            for i in 0..m.row_count() {
                if let Some(mut row) = m.row_data(i) {
                    if row.id == id {
                        row.picked = on;
                        m.set_row_data(i, row);
                    }
                }
            }
        }
        let count = c.picked.len() as i32;
        if let Some(w) = self.ui() {
            w.set_la_pick_count(count);
        }
    }

    /// Search public playlists, 300 ms after the last keystroke (an empty query lists popular ones).
    pub fn listen_pick_search(&mut self, query: &str) {
        if !self.listen.create.open {
            return;
        }
        self.listen.create.search_gen += 1;
        let gen = self.listen.create.search_gen;
        let query = query.trim().to_owned();
        if let Some(w) = self.ui() {
            w.set_la_pick_loading(true);
        }
        let timer = Timer::default();
        timer.start(TimerMode::SingleShot, PICK_SEARCH_DELAY, move || {
            let query = query.clone();
            with_app(move |a| a.listen_pick_fetch(gen, query));
        });
        self.listen.create.search_timer = Some(timer);
    }

    fn listen_pick_fetch(&mut self, gen: u64, query: String) {
        if !self.listen.create.open || self.listen.create.search_gen != gen {
            return;
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let res = explore::fetch_page(&client, 0, &query, Sort::default());
            post(move |a| a.on_listen_pick_page(gen, res));
        });
    }

    fn on_listen_pick_page(&mut self, gen: u64, res: Result<Vec<Playlist>, NkError>) {
        let c = &mut self.listen.create;
        if !c.open || c.search_gen != gen {
            return;
        }
        let failed = res.is_err();
        c.public = res.map(entries).unwrap_or_default();
        if let Some(m) = &c.public_model {
            m.set_vec(c.rows(&c.public));
        }
        if let Some(w) = self.ui() {
            w.set_la_pick_loading(false);
            if failed {
                w.set_la_create_message("Couldn't search playlists.".into());
            }
        }
    }

    /// "Create room": load the picked playlists (if any), then connect with `action=create`.
    pub fn listen_create_submit(&mut self) {
        if !self.listen.create.open || self.listen.create.busy {
            return;
        }
        let Some(w) = self.ui() else { return };
        let for_room = self.listen.create.for_room;
        let name = w.get_la_create_name().trim().to_owned();
        if for_room && self.listen.create.picked.is_empty() {
            return;
        }
        if !for_room && !room_name_ok(&name) {
            return;
        }
        let settings = RoomSettings {
            public: w.get_la_create_public(),
            listeners_add: w.get_la_create_add(),
            listeners_control: w.get_la_create_control(),
            ..Default::default()
        };
        let Some(token) = self.library.st.token().map(str::to_owned) else {
            self.listen_create_close();
            self.profile_open_sign_in();
            return;
        };
        let picked = self.listen.create.picked.clone();
        if picked.is_empty() {
            self.listen_create_close();
            self.listen_create(name, settings, Vec::new());
            return;
        }
        self.listen.create.busy = true;
        w.set_la_create_busy(true);
        w.set_la_create_message("".into());
        let gen = self.listen.create.gen;
        let client = self.client.clone();
        std::thread::spawn(move || {
            let mut lists = Vec::new();
            let mut failed = Vec::new();
            for (id, title) in picked {
                match library::fetch_playlist(&client, &token, &id) {
                    Ok(p) => lists.push(p.songs),
                    Err(_) => failed.push(title),
                }
            }
            post(move |a| a.on_listen_create_lists(gen, name, settings, lists, failed));
        });
    }

    fn on_listen_create_lists(
        &mut self,
        gen: u64,
        name: String,
        settings: RoomSettings,
        lists: Vec<Vec<Song>>,
        failed: Vec<String>,
    ) {
        if !self.listen.create.open || self.listen.create.gen != gen {
            return; // cancelled while loading
        }
        let for_room = self.listen.create.for_room;
        self.listen_create_close();
        if for_room {
            self.listen_set_queue(merge_playlists(lists));
        } else {
            self.listen_create(name, settings, merge_playlists(lists));
        }
        match failed.as_slice() {
            [] => {}
            [one] => self.show_notice(&format!("Couldn't load {one}")),
            many => self.show_notice(&format!("Couldn't load {} playlists", many.len())),
        }
    }
}

// ---- room tools: queue, add song, people, settings ---------------------------------------------

/// Most search rows the "Add a song" dialog shows.
const ADD_MAX_ROWS: usize = 50;

/// State of the "Add a song" dialog (dropped on close).
#[derive(Default)]
pub(crate) struct AddUi {
    open: bool,
    gen: u64,
    results: Vec<Song>,
    model: Option<Rc<SongsModel>>,
    added: Option<Rc<VecModel<bool>>>,
}

impl App {
    /// Role, permissions and invite code for the room view; closes dialogs the role lost.
    pub(crate) fn listen_host_render(&mut self) {
        let c = self.listen_controls();
        let role = if self.listen.joined {
            match self.listen_role() {
                Role::Host => 2,
                Role::CoHost => 1,
                Role::Listener => 0,
            }
        } else {
            0
        };
        let code = self.listen.room.as_ref().map(|r| r.invite_code.clone()).unwrap_or_default();
        if let Some(w) = self.ui() {
            w.set_la_role(role);
            w.set_la_ctl_transport(c.transport);
            w.set_la_ctl_edit(c.edit_queue);
            w.set_la_ctl_add(c.add);
            w.set_la_ctl_play_now(c.play_now);
            w.set_la_ctl_people(c.manage_people);
            w.set_la_ctl_settings(c.settings);
            w.set_la_ctl_close(c.close);
            w.set_la_invite_code(code.into());
        }
        if !c.add {
            self.listen_add_close();
        }
        if !c.settings {
            self.listen_settings_close();
        }
        if !c.edit_queue && self.listen.create.open && self.listen.create.for_room {
            self.listen_create_close();
        }
    }

    /// Replace the room's queue (the site's "Add playlist").
    fn listen_set_queue(&mut self, songs: Vec<Song>) {
        let items = queue_items(&songs);
        if items.is_empty() {
            self.show_notice("Those playlists have no songs to add");
            return;
        }
        self.listen_send(Command::SetPlaylist(items), "Couldn't set the queue");
    }

    fn listen_queue_song_id(&self, i: usize) -> Option<String> {
        self.listen.queue.get(i).map(|s| s.song_id.clone()).filter(|id| !id.is_empty())
    }

    pub fn listen_q_play_now(&mut self, i: usize) {
        let Some(id) = self.listen_queue_song_id(i) else { return };
        if self.listen_is_leader() {
            self.listen_send(Command::PlaySongAt(id), "Couldn't play that song");
        } else if self.listen_controls().play_now {
            self.listen_send(Command::ListenerPlaySongAt(id), "Couldn't play that song");
        }
    }

    pub fn listen_q_play_next(&mut self, i: usize) {
        if !self.listen_controls().edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        self.listen_send(Command::PrioritizeSong(id), "Couldn't move that song");
    }

    pub fn listen_q_remove(&mut self, i: usize) {
        if !self.listen_controls().edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        self.listen_send(Command::RemoveSong(id), "Couldn't remove that song");
    }

    pub fn listen_q_move(&mut self, i: usize, up: bool) {
        if !self.listen_controls().edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        let (to_up, to_down) = move_targets(&self.listen.queue, i);
        let Some(new_order) = (if up { to_up } else { to_down }) else { return };
        self.listen_send(Command::ReorderQueue { song_id: id, new_order }, "Couldn't reorder");
    }

    pub fn listen_add_song_open(&mut self) {
        if !self.listen_controls().add {
            return;
        }
        if !self.search_index_ready() {
            self.show_notice("The song list is still loading");
            return;
        }
        let gen = self.listen.add.gen + 1;
        self.listen.add = AddUi { open: true, gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_la_add_query("".into());
            w.set_la_add_results(ModelRc::default());
            w.set_la_add_added(ModelRc::default());
            w.set_la_add_open(true);
        }
    }

    pub fn listen_add_search(&mut self, query: &str) {
        if !self.listen.add.open {
            return;
        }
        let query = query.trim();
        let songs = if query.is_empty() { Vec::new() } else { self.search_songs(query, ADD_MAX_ROWS) };
        let added: Vec<bool> = songs
            .iter()
            .map(|s| s.server_id.as_deref().is_some_and(|id| in_queue(&self.listen.queue, id)))
            .collect();
        let rows = songs.iter().map(song_row).collect();
        let urls = songs.iter().map(|s| s.cover_url.clone()).collect();
        self.listen.add.gen += 1;
        let gen = self.listen.add.gen;
        let model = Rc::new(SongsModel::new(
            rows,
            urls,
            self.requester(ThumbSize::List, move |i, rgba| post(move |a| a.on_listen_add_cover(gen, i, rgba))),
        ));
        let added = Rc::new(VecModel::from(added));
        if let Some(old) = self.listen.add.model.replace(model.clone()) {
            old.clear_covers();
        }
        self.listen.add.added = Some(added.clone());
        self.listen.add.results = songs;
        if let Some(w) = self.ui() {
            w.set_la_add_results(ModelRc::from(model));
            w.set_la_add_added(ModelRc::from(added));
        }
    }

    fn on_listen_add_cover(&mut self, gen: u64, i: usize, rgba: Rgba) {
        if self.listen.add.open && self.listen.add.gen == gen {
            if let Some(m) = &self.listen.add.model {
                m.set_cover(i, to_slint(&rgba));
            }
        }
    }

    /// Add search row `i` to the room's queue (once: a second click before the queue updates
    /// is caught by the row's "Added" flag).
    pub fn listen_add_pick(&mut self, i: usize) {
        if !self.listen.add.open || !self.listen_controls().add {
            return;
        }
        let Some(song) = self.listen.add.results.get(i).cloned() else { return };
        let already = self.listen.add.added.as_ref().and_then(|m| m.row_data(i)).unwrap_or(false)
            || song.server_id.as_deref().is_some_and(|id| in_queue(&self.listen.queue, id));
        if already {
            self.show_notice("Already in the queue");
            return;
        }
        let Some(item) = QueueItem::from_song(&song, self.listen.queue.len() as u32) else {
            self.show_notice("Couldn't add that song");
            return;
        };
        let cmd = if self.listen_is_leader() { Command::AddSong(item) } else { Command::ListenerAddSong(item) };
        if self.listen_send(cmd, "Couldn't add that song") {
            if let Some(m) = &self.listen.add.added {
                m.set_row_data(i, true);
            }
        }
    }

    /// Close "Add a song" and free its covers; false when it wasn't open.
    pub(crate) fn listen_add_close(&mut self) -> bool {
        if !self.listen.add.open {
            return false;
        }
        if let Some(m) = self.listen.add.model.take() {
            m.clear_covers();
        }
        let gen = self.listen.add.gen + 1;
        self.listen.add = AddUi { gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_la_add_open(false);
            w.set_la_add_results(ModelRc::default());
            w.set_la_add_added(ModelRc::default());
        }
        true
    }

    pub fn listen_kick(&mut self, user_id: &str, name: &str) {
        if self.listen_controls().manage_people && !user_id.is_empty() {
            self.listen_confirm_kick(user_id, name);
        }
    }

    pub fn listen_cohost(&mut self, user_id: &str, on: bool) {
        if !self.listen_controls().manage_people || user_id.is_empty() {
            return;
        }
        let cmd = if on { Command::PromoteCoHost(user_id.to_owned()) } else { Command::DemoteCoHost(user_id.to_owned()) };
        self.listen_send(cmd, "Couldn't change co-host");
    }

    pub fn listen_copy_invite(&mut self) {
        let code = self.listen.room.as_ref().map(|r| r.invite_code.clone()).unwrap_or_default();
        if code.is_empty() {
            return;
        }
        match nk_app::platform::copy_text(&code) {
            Ok(()) => self.show_notice("Invite code copied"),
            Err(_) => self.show_notice("Couldn't copy the code"),
        }
    }

    pub fn listen_settings_open(&mut self) {
        if !self.listen_controls().settings {
            return;
        }
        let s = self.listen.room.as_ref().map(|r| r.settings.clone()).unwrap_or_default();
        if let Some(w) = self.ui() {
            w.set_la_set_public(s.public);
            w.set_la_set_add(s.listeners_add);
            w.set_la_set_control(s.listeners_control);
            w.set_la_set_max_known(s.max_listeners > 0);
            w.set_la_set_max(s.max_listeners.min(i32::MAX as u32) as i32);
            w.set_la_settings_open(true);
        }
    }

    pub fn listen_settings_save(&mut self) {
        let Some(w) = self.ui() else { return };
        if !self.listen_controls().settings {
            self.listen_settings_close();
            return;
        }
        let mut s = self.listen.room.as_ref().map(|r| r.settings.clone()).unwrap_or_default();
        s.public = w.get_la_set_public();
        s.listeners_add = w.get_la_set_add();
        s.listeners_control = w.get_la_set_control();
        if s.max_listeners > 0 {
            s.max_listeners = w.get_la_set_max().max(1) as u32;
        }
        if self.listen_send(Command::UpdateRoomSettings(s), "Couldn't save settings") {
            self.listen_settings_close();
        }
    }

    /// Close "Room settings"; false when it wasn't open.
    pub(crate) fn listen_settings_close(&mut self) -> bool {
        let Some(w) = self.ui() else { return false };
        if !w.get_la_settings_open() {
            return false;
        }
        w.set_la_settings_open(false);
        true
    }

    pub fn listen_close_room(&mut self) {
        if self.listen_controls().close {
            self.listen_confirm_close_room();
        }
    }
}
