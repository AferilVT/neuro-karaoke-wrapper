//! Listen Along: joining and leaving rooms, following the room's playback, and hosting. The sync
//! and hosting rules live in `nk_logic::listen_state` / `nk_logic::listen_host` (shared with the
//! Slint app); this file connects them to the GPUI player.
use crate::app::NeuroApp;
use crate::phase2_state::{ListenControls, P2Msg, PendingLocalPlay};
use nk_core::chat::Identity;
use nk_core::listen::conn::{ListenConfig, ListenConnEvent, ListenStatus, RoomConnection};
use nk_core::listen::{
    self, Command, CreateRoom, ListenEvent, Playback, QueueItem, RoomSettings, RoomSong, Target, LISTEN_WS,
};
use nk_core::models::Song;
use nk_logic::listen_host::{
    controls, guard_needed, in_queue, is_leader, merge_playlists, move_targets, next_repeat, queue_items, role,
    room_name_ok, Advance,
    ReportGate, Role, ROOM_NAME_MAX,
};
use nk_logic::listen_state::{decide, estimate_ms, on_loaded, Local, SyncAction, MAX_DRIFT_MS};
use std::time::{Duration, Instant};

const PING_EVERY_MS: u64 = 10_000;
/// How often the room's playback is checked against ours.
const SYNC_TICK: Duration = Duration::from_secs(1);
/// How often a leader checks whether to send `ReportPosition` (site: 5 s).
const REPORT_EVERY: Duration = Duration::from_secs(5);
const SEEK_GUARD_FOR: Duration = Duration::from_secs(1);
pub const CODE_LEN: usize = 6;

/// Invite codes: letters and digits only, upper case, at most 6.
pub fn normalize_code(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).take(CODE_LEN).collect()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn elapsed_ms(t: &Instant) -> u64 {
    t.elapsed().as_millis().min(u64::MAX as u128) as u64
}

/// A playlist chosen in "Create a room" or "Add playlists".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickSrc {
    Favourites,
    Setlist(usize),
    Mine { id: String, title: String },
}

/// What the chosen playlists are for.
pub enum PickThen {
    /// Replace the room's queue.
    Room,
    /// Create a room starting with them.
    Create { name: String, settings: RoomSettings },
}

/// The chosen playlists, loaded (`failed`: titles that didn't load).
pub struct Picked {
    pub gen: u64,
    pub then: PickThen,
    pub lists: Vec<Vec<Song>>,
    pub failed: Vec<String>,
}

/// A question the room asks before acting.
pub enum RoomConfirm {
    /// The host is leaving (which ends the room); then plays or joins what they picked, if any.
    Leave(Option<PendingLocalPlay>),
    Kick { user_id: String, name: String },
    Close,
}

impl RoomConfirm {
    pub fn texts(&self) -> (String, String, &'static str) {
        match self {
            RoomConfirm::Leave(_) => (
                "Leave the room?".into(),
                "You're the host. Leaving ends the room for everyone.".into(),
                "Leave anyway",
            ),
            RoomConfirm::Kick { name, .. } => {
                ("Remove from the room?".into(), format!("{name} will be removed from the room."), "Remove")
            }
            RoomConfirm::Close => ("Close the room?".into(), "Everyone will be disconnected.".into(), "Close room"),
        }
    }
}

/// Our side of the room: what's loaded, the last sync, and hosting state.
#[derive(Default)]
pub struct RoomSync {
    /// In a room (connected or reconnecting).
    pub joined: bool,
    target: Option<Target>,
    identity: Option<Identity>,
    /// Token refused (401/403) by the listen-along server; not retried until the session changes.
    refused: Option<String>,
    last_sync: Option<(Playback, Instant)>,
    /// `(queue_item_id, position_ms, received)` of the previous sync, for the stale-restart guard.
    prev_sync: Option<(String, u64, Instant)>,
    loaded_item: Option<String>,
    loading: bool,
    ended: bool,
    paused_by_user: bool,
    /// Seek target applied once the engine reports ready for a new load.
    pending_seek: Option<u64>,
    /// Initial seek queued right after the load, so we don't seek twice unless drifted.
    initial_seek: Option<u64>,
    pub role: Role,
    report: ReportGate,
    report_at: Option<Instant>,
    advance: Advance,
    /// We were this room's host; losing that after a reconnect means the room has ended.
    hosting: bool,
    /// Frames for the next connect only (a create's starting playlist).
    pending_on_open: Vec<String>,
    last_tick: Option<Instant>,
}

impl RoomSync {
    fn reset_playback(&mut self) {
        self.last_sync = None;
        self.prev_sync = None;
        self.loaded_item = None;
        self.loading = false;
        self.ended = false;
        self.paused_by_user = false;
        self.pending_seek = None;
        self.initial_seek = None;
    }

    fn reset_hosting(&mut self) {
        self.role = Role::Listener;
        self.report = ReportGate::default();
        self.report_at = None;
        self.advance = Advance::default();
        self.hosting = false;
    }
}

impl NeuroApp {
    // ---- rooms list ----------------------------------------------------------------------------

    pub fn fetch_listen_rooms(&mut self) {
        self.p2.listen_loading = true;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-rooms".into()).spawn(move || {
            let res = listen::fetch_public_rooms(&client).map_err(|e| format!("Couldn't load rooms: {e}"));
            let _ = tx.send(P2Msg::ListenRooms(res));
        });
    }

    // ---- role & permissions --------------------------------------------------------------------

    /// Our ids as the room may know them: the token's id, then the profile's if different.
    fn listen_my_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        if let Some(c) = self.p2.claims() {
            if !c.user_id.is_empty() {
                ids.push(c.user_id.clone());
            }
        }
        if let Some(p) = self.p2.profile.as_ref() {
            if !p.user_id.is_empty() && !ids.contains(&p.user_id) {
                ids.push(p.user_id.clone());
            }
        }
        ids
    }

    pub fn listen_is_leader(&self) -> bool {
        self.p2.room.joined && is_leader(self.p2.room.role)
    }

    pub fn listen_controls(&self) -> ListenControls {
        if !self.p2.room.joined || self.p2.listen_room.is_none() {
            return ListenControls::default();
        }
        let settings = self.p2.listen_room.as_ref().map(|r| r.settings.clone()).unwrap_or_default();
        let r = self.p2.room.role;
        let c = controls(r, &settings);
        ListenControls {
            is_host: r == Role::Host,
            is_leader: is_leader(r),
            can_add: c.add,
            can_play_now: c.play_now,
            can_edit_queue: c.edit_queue,
            can_manage_people: c.manage_people,
            can_settings: c.settings,
            can_close: c.close,
        }
    }

    /// Recompute our role after `RoomState` / `CoHostsUpdated`. False when a room we hosted no
    /// longer names us host (the room has ended).
    fn listen_refresh_role(&mut self) -> bool {
        let ids = self.listen_my_ids();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let new_role = self.p2.listen_room.as_ref().map_or(Role::Listener, |r| role(r, &refs));
        let rs = &mut self.p2.room;
        if rs.hosting && new_role != Role::Host {
            return false;
        }
        if new_role == Role::Host {
            rs.hosting = true;
        }
        if new_role != rs.role {
            rs.role = new_role;
            rs.report.force();
        }
        let c = self.listen_controls();
        if !c.can_settings {
            self.p2.listen_settings_open = false;
        }
        if !c.can_add {
            self.p2.listen_add_song_open = false;
        }
        if !c.can_edit_queue {
            self.p2.listen_add_pl_open = false;
        }
        true
    }

    /// Only a joined host is asked before leaving: leaving ends the room for everyone.
    pub fn listen_guard_needed(&self) -> bool {
        guard_needed(self.p2.room.role, self.p2.room.joined)
    }

    /// Send one room command; a failure shows `fail`.
    fn listen_send(&mut self, cmd: Command, fail: &str) -> bool {
        let sent = self.p2.listen_conn.as_ref().is_some_and(|c| c.send(&cmd).is_ok());
        if !sent {
            self.show_toast(fail.to_owned());
        }
        sent
    }

    // ---- joining & leaving ---------------------------------------------------------------------

    fn listen_who(&self) -> Identity {
        match self.p2.token() {
            Some(t) if self.p2.room.refused.as_deref() != Some(t.as_str()) => Identity::Token(t),
            _ => Identity::Guest(self.p2.guest_id.clone()),
        }
    }

    fn listen_connect_as(&mut self, target: Target, identity: Identity) {
        if let Some(old) = self.p2.listen_conn.take() {
            old.close();
        }
        self.p2.listen_gen += 1;
        let cfg = ListenConfig {
            base: LISTEN_WS.to_owned(),
            target: target.clone(),
            identity: identity.clone(),
            gen: self.p2.listen_gen,
            delay_unit_ms: 1000,
            ping_every_ms: PING_EVERY_MS,
            connect_timeout_ms: 10_000,
            profile: self.p2.ws_profile(),
            on_open: std::mem::take(&mut self.p2.room.pending_on_open),
        };
        self.p2.room.target = Some(target);
        self.p2.room.identity = Some(identity);
        self.p2.listen_status = "Connecting…".into();
        let tx = self.p2.tx.clone();
        self.p2.listen_conn = Some(RoomConnection::start(cfg, move |g, ev| {
            let _ = tx.send(P2Msg::Listen { gen: g, ev });
        }));
    }

    /// Join a room by id or invite code (or create one). A host is asked first.
    pub fn join_listen_target(&mut self, target: Target) {
        if self.listen_guard_needed() {
            self.p2.listen_confirm = Some(RoomConfirm::Leave(Some(PendingLocalPlay::Join(target))));
            return;
        }
        self.load_chat_emotes();
        if self.state.is_radio() {
            self.engine.stop();
            self.state.stop_radio();
            self.radio_retry_at = None;
        }
        self.p2.listen_room = None;
        self.p2.listen_queue.clear();
        self.p2.listen_listeners.clear();
        self.p2.listen_chat.clear();
        self.p2.listen_error = None;
        self.p2.room.reset_playback();
        self.p2.room.reset_hosting();
        self.p2.room.joined = true;
        self.p2.listen_viewing_room = true;

        self.state.detach();
        self.engine.stop();
        self.state.enter_room();
        self.external_song = None;
        self.has_track = false;
        self.position_ms = 0;
        self.playing = false;
        self.buffering = false;

        let who = self.listen_who();
        self.listen_connect_as(target, who);
        self.refresh_tray();
        self.sync_tap();
    }

    pub fn listen_join_code(&mut self) {
        let code = normalize_code(&self.p2.listen_invite_input);
        if code.len() != CODE_LEN {
            return;
        }
        self.p2.listen_invite_input.clear();
        self.join_listen_target(Target::Code(code));
    }

    /// "Create": the name, who may do what, and the playlists picked to start with.
    pub fn create_listen_room(&mut self) {
        let name = self.p2.listen_create_name.trim().to_owned();
        if name.is_empty() || self.p2.listen_pick_busy {
            return;
        }
        if !room_name_ok(&name) {
            self.p2.listen_error = Some(format!("Room names can be up to {ROOM_NAME_MAX} characters."));
            return;
        }
        if !self.p2.signed_in() {
            self.p2.listen_error = Some("Sign in from Library to host a room.".into());
            return;
        }
        let settings = RoomSettings {
            public: self.p2.listen_create_public,
            listeners_add: self.p2.listen_create_add,
            listeners_control: self.p2.listen_create_control,
            ..RoomSettings::default()
        };
        self.p2.listen_error = None;
        if self.p2.listen_pick.is_empty() || self.p2.listen_pick_for_room {
            self.p2.listen_create_name.clear();
            self.listen_create(name, settings, Vec::new());
        } else {
            self.listen_load_picked(PickThen::Create { name, settings });
        }
    }

    /// Connect with `action=create`, then send the starting playlist.
    fn listen_create(&mut self, name: String, settings: RoomSettings, songs: Vec<Song>) {
        let items = queue_items(&songs);
        let skipped = songs.len() - items.len();
        self.p2.room.pending_on_open =
            if items.is_empty() { Vec::new() } else { vec![Command::SetPlaylist(items).to_frame()] };
        self.join_listen_target(Target::Create(CreateRoom { name, settings }));
        if skipped > 0 {
            self.show_toast(format!("{skipped} songs couldn't be added"));
        }
    }

    // ---- picking playlists ---------------------------------------------------------------------

    /// Opens the picker: for the room's queue (`for_room`) or for a new room's start.
    pub fn listen_pick_open(&mut self, for_room: bool) {
        if for_room && !self.listen_controls().can_edit_queue {
            return;
        }
        if self.p2.listen_pick_for_room != for_room {
            self.p2.listen_pick.clear();
        }
        self.p2.listen_pick_for_room = for_room;
        self.p2.listen_add_pl_open = true;
        if self.p2.signed_in() && self.p2.lib_playlists.is_empty() {
            self.refresh_library();
        }
    }

    pub fn listen_pick_toggle(&mut self, src: PickSrc) {
        if self.p2.listen_pick_busy {
            return;
        }
        if let Some(i) = self.p2.listen_pick.iter().position(|p| *p == src) {
            self.p2.listen_pick.remove(i);
        } else {
            self.p2.listen_pick.push(src);
        }
    }

    pub fn listen_pick_close(&mut self) {
        self.p2.listen_add_pl_open = false;
        if self.p2.listen_pick_for_room {
            self.p2.listen_pick.clear();
        }
        // A late load for a closed dialog is dropped.
        self.p2.listen_pick_gen += 1;
        self.p2.listen_pick_busy = false;
    }

    /// "Add playlists": the chosen playlists replace the room's queue.
    pub fn listen_pick_submit(&mut self) {
        if !self.p2.listen_pick_for_room {
            self.p2.listen_add_pl_open = false;
            return;
        }
        if self.p2.listen_pick.is_empty() || self.p2.listen_pick_busy {
            return;
        }
        self.listen_load_picked(PickThen::Room);
    }

    /// Loads the chosen playlists (your own ones from the server) in the order picked.
    fn listen_load_picked(&mut self, then: PickThen) {
        enum Part {
            Ready(Vec<Song>),
            Fetch(String, String),
        }
        let parts: Vec<Part> = self
            .p2
            .listen_pick
            .iter()
            .map(|p| match p {
                PickSrc::Favourites => Part::Ready(self.p2.lib.favorites.clone()),
                PickSrc::Setlist(i) => Part::Ready(self.catalog.setlists.get(*i).map(|s| s.songs.clone()).unwrap_or_default()),
                PickSrc::Mine { id, title } => Part::Fetch(id.clone(), title.clone()),
            })
            .collect();
        let token = self.p2.token();
        self.p2.listen_pick_busy = true;
        self.p2.listen_pick_gen += 1;
        let gen = self.p2.listen_pick_gen;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-lapick".into()).spawn(move || {
            let mut lists = Vec::new();
            let mut failed = Vec::new();
            for part in parts {
                match part {
                    Part::Ready(songs) => lists.push(songs),
                    Part::Fetch(id, title) => {
                        match token.as_deref().map(|t| nk_core::api::library::fetch_playlist(&client, t, &id)) {
                            Some(Ok(p)) => lists.push(p.songs),
                            _ => failed.push(title),
                        }
                    }
                }
            }
            let _ = tx.send(P2Msg::ListenPicked(Picked { gen, then, lists, failed }));
        });
    }

    pub fn on_listen_picked(&mut self, picked: Picked) {
        if picked.gen != self.p2.listen_pick_gen || !self.p2.listen_pick_busy {
            return; // cancelled while loading
        }
        self.p2.listen_pick_busy = false;
        self.p2.listen_add_pl_open = false;
        self.p2.listen_pick.clear();
        let songs = merge_playlists(picked.lists);
        match picked.then {
            PickThen::Room => {
                let items = queue_items(&songs);
                if items.is_empty() {
                    self.show_toast("Those playlists have no songs to add");
                } else {
                    self.listen_send(Command::SetPlaylist(items), "Couldn't set the queue");
                }
            }
            PickThen::Create { name, settings } => {
                self.p2.listen_create_name.clear();
                self.listen_create(name, settings, songs);
            }
        }
        match picked.failed.as_slice() {
            [] => {}
            [one] => self.show_toast(format!("Couldn't load {one}")),
            many => self.show_toast(format!("Couldn't load {} playlists", many.len())),
        }
    }

    /// Close the room socket and drop room state without touching whatever playback took over.
    pub fn listen_disconnect(&mut self) {
        if let Some(conn) = self.p2.listen_conn.take() {
            conn.close();
        }
        self.p2.listen_gen += 1;
        self.p2.room.target = None;
        self.p2.room.identity = None;
        self.p2.room.joined = false;
        self.p2.room.reset_playback();
        self.p2.room.reset_hosting();
        self.p2.room.pending_on_open.clear();
        self.p2.listen_room = None;
        self.p2.listen_queue.clear();
        self.p2.listen_listeners.clear();
        self.p2.listen_chat.clear();
        self.p2.listen_status.clear();
        self.p2.listen_add_song_open = false;
        self.p2.listen_add_pl_open = false;
        self.p2.listen_settings_open = false;
        self.p2.listen_viewing_room = false;
        self.p2.listen_confirm = None;
        self.p2.room_picker_open = false;
    }

    /// Stop room playback; the player goes back to the user's queue, paused.
    fn listen_restore_queue(&mut self) {
        self.state.detach();
        self.engine.stop();
        self.state.leave_room();
        self.external_song = None;
        self.has_track = false;
        self.position_ms = 0;
        self.seek_guard = None;
        self.playing = false;
        self.buffering = false;
        self.refresh_tray();
        self.sync_tap();
    }

    /// Leave the room and return the player to the user's own queue.
    pub fn leave_listen_room(&mut self) {
        let was_room = self.state.is_room();
        self.listen_disconnect();
        if was_room {
            self.listen_restore_queue();
        }
    }

    /// The Leave button: a host is asked first.
    pub fn listen_leave_ask(&mut self) {
        if self.listen_guard_needed() {
            self.p2.listen_confirm = Some(RoomConfirm::Leave(None));
        } else {
            self.leave_listen_room();
        }
    }

    /// The room ended for us (kicked, closed, join failed): the reason shows on the rooms list.
    fn listen_end_with_status(&mut self, status: &str) {
        self.leave_listen_room();
        self.p2.listen_error = Some(status.to_owned());
    }

    /// Before local playback starts: a listener just leaves the room; a host is asked first
    /// (false: wait for the answer).
    pub fn listen_before_local_play(&mut self, pending: PendingLocalPlay) -> bool {
        if !self.p2.room.joined {
            return true;
        }
        if self.listen_guard_needed() {
            self.p2.listen_confirm = Some(RoomConfirm::Leave(Some(pending)));
            return false;
        }
        self.listen_disconnect();
        self.state.leave_room();
        true
    }

    /// "Yes" on one of the room's questions.
    pub fn listen_confirm_yes(&mut self) {
        match self.p2.listen_confirm.take() {
            Some(RoomConfirm::Leave(then)) => {
                self.leave_listen_room();
                match then {
                    Some(PendingLocalPlay::List(songs, start)) => self.play_list(songs, start),
                    Some(PendingLocalPlay::Radio) => self.play_radio(),
                    Some(PendingLocalPlay::Join(target)) => self.join_listen_target(target),
                    None => {}
                }
            }
            Some(RoomConfirm::Kick { user_id, .. }) => {
                self.listen_send(Command::KickUser(user_id), "Couldn't remove them");
            }
            Some(RoomConfirm::Close) => {
                self.listen_send(Command::CloseRoom, "Couldn't close the room");
            }
            None => {}
        }
    }

    /// Sign-in or sign-out while in a room: reconnect under the new identity.
    pub fn listen_identity_changed(&mut self) {
        if !self.p2.room.joined || self.p2.listen_conn.is_none() {
            return;
        }
        let Some(target) = self.p2.room.target.clone() else { return };
        let who = self.listen_who();
        if self.p2.room.identity.as_ref() != Some(&who) {
            self.p2.listen_chat_draft.clear();
            self.listen_connect_as(target, who);
        }
    }

    // ---- room events ---------------------------------------------------------------------------

    pub fn on_listen_event(&mut self, gen: u64, ev: ListenConnEvent) {
        if gen != self.p2.listen_gen || !self.p2.room.joined {
            return;
        }
        match ev {
            ListenConnEvent::Status(s) => match s {
                ListenStatus::Connecting => self.p2.listen_status = "Connecting…".into(),
                ListenStatus::Connected => self.p2.listen_status.clear(),
                ListenStatus::Reconnecting { .. } => self.p2.listen_status = "Reconnecting…".into(),
                ListenStatus::AuthRefused if matches!(self.p2.room.target, Some(Target::Create(_))) => {
                    self.listen_end_with_status("Sign in again to host");
                }
                ListenStatus::AuthRefused => {
                    if let Some(Identity::Token(t)) = &self.p2.room.identity {
                        self.p2.room.refused = Some(t.clone());
                    }
                    if let Some(target) = self.p2.room.target.clone() {
                        let guest = self.listen_who();
                        self.listen_connect_as(target, guest);
                    }
                }
                ListenStatus::JoinFailed => self.listen_end_with_status("Couldn't join the room"),
                ListenStatus::Kicked => self.listen_end_with_status("You were removed from the room"),
                ListenStatus::Closed => self.listen_end_with_status("Room closed"),
            },
            ListenConnEvent::Event(ev) => match ev {
                ListenEvent::State { room, queue, listeners, playback, repeat } => {
                    // A (re)join: any song-end run from before is stale.
                    self.p2.room.advance.on_load();
                    self.p2.listen_status.clear();
                    if matches!(self.p2.room.target, Some(Target::Create(_))) {
                        self.p2.room.target = Some(Target::Room(room.id.clone()));
                    }
                    self.p2.listen_room = Some(room);
                    self.p2.listen_queue = queue;
                    self.p2.listen_listeners = listeners;
                    self.p2.listen_repeat = repeat;
                    if !self.listen_refresh_role() {
                        self.listen_end_with_status("The room has ended");
                        return;
                    }
                    self.listen_record_sync(playback);
                    self.listen_apply_sync();
                    self.refresh_tray();
                }
                ListenEvent::Sync(pb) => {
                    self.listen_record_sync(pb);
                    self.listen_apply_sync();
                }
                ListenEvent::Queue(q) => self.p2.listen_queue = q,
                ListenEvent::Listeners(n) => {
                    if let Some(r) = self.p2.listen_room.as_mut() {
                        r.listener_count = n;
                    }
                }
                ListenEvent::ListenerJoined(l) => {
                    if let Some(existing) = self.p2.listen_listeners.iter_mut().find(|x| x.user_id == l.user_id) {
                        *existing = l;
                    } else {
                        self.p2.listen_listeners.push(l);
                    }
                }
                ListenEvent::ListenerLeft(uid) => self.p2.listen_listeners.retain(|x| x.user_id != uid),
                ListenEvent::ChatHistory(msgs) => {
                    self.p2.listen_chat = msgs;
                    self.room_chat_vscroll.scroll_to_bottom();
                }
                ListenEvent::ChatMessage(m) => {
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
                ListenEvent::MessageDeleted(id) => {
                    if let Some(m) = self.p2.listen_chat.iter_mut().find(|m| m.id == id) {
                        m.is_deleted = true;
                    }
                }
                ListenEvent::MessagesPurged => self.p2.listen_chat.clear(),
                ListenEvent::Kicked | ListenEvent::Closed => {}
                ListenEvent::CoHosts(ids) => {
                    for l in &mut self.p2.listen_listeners {
                        l.is_co_host = ids.iter().any(|id| id.eq_ignore_ascii_case(&l.user_id));
                    }
                    if let Some(r) = self.p2.listen_room.as_mut() {
                        r.co_hosts = ids;
                    }
                    if !self.listen_refresh_role() {
                        self.listen_end_with_status("The room has ended");
                    }
                }
                ListenEvent::Settings(s) => {
                    if let Some(r) = self.p2.listen_room.as_mut() {
                        r.settings = s;
                    }
                    self.listen_refresh_role();
                }
                ListenEvent::Repeat(m) => self.p2.listen_repeat = m,
                ListenEvent::Error(msg) => self.show_toast(msg),
            },
        }
    }

    // ---- following the room's playback ---------------------------------------------------------

    fn listen_record_sync(&mut self, playback: Playback) {
        let now = Instant::now();
        let rs = &mut self.p2.room;
        rs.advance.on_sync(playback.song.as_ref().map(|s| s.queue_item_id.as_str()));
        if let Some((prev, prev_at)) = &rs.last_sync {
            rs.prev_sync = match (&prev.song, &playback.song) {
                (Some(a), Some(b)) if a.queue_item_id == b.queue_item_id => {
                    Some((a.queue_item_id.clone(), prev.position_ms, *prev_at))
                }
                _ => None,
            };
        }
        if rs.loading {
            if let Some(song) = &playback.song {
                if rs.loaded_item.as_deref() == Some(song.queue_item_id.as_str()) {
                    rs.pending_seek = Some(playback.position_ms);
                }
            }
        }
        rs.last_sync = Some((playback, now));
    }

    fn listen_live_estimate(&self) -> Option<u64> {
        let (sync, received) = self.p2.room.last_sync.as_ref()?;
        sync.song.as_ref()?;
        Some(estimate_ms(sync, elapsed_ms(received)))
    }

    /// The room's song as the app knows it (catalog credits and art), playing the room's audio.
    fn resolve_room_song(&self, rs: &RoomSong) -> Song {
        let mut song = (!rs.song_id.is_empty())
            .then(|| self.catalog.song_by_server_id(&rs.song_id).cloned())
            .flatten()
            .unwrap_or_else(|| rs.to_song());
        if !rs.audio_url.is_empty() {
            song.audio_url = rs.audio_url.clone();
        }
        if song.cover_url.is_none() {
            song.cover_url = rs.cover_url.clone();
        }
        if song.duration_ms == 0 {
            song.duration_ms = rs.duration_ms;
        }
        song
    }

    fn listen_apply_sync(&mut self) {
        if !self.p2.room.joined || !self.state.is_room() {
            return;
        }
        let Some((sync, received)) = self.p2.room.last_sync.clone() else { return };
        let elapsed = elapsed_ms(&received);
        let rs = &self.p2.room;
        let prev_sync = rs.prev_sync.as_ref().and_then(|(id, pos, at)| {
            sync.song.as_ref().filter(|s| s.queue_item_id == *id).map(|_| (*pos, elapsed_ms(at)))
        });
        let local = Local {
            item: rs.loaded_item.clone(),
            position_ms: self.position_ms,
            playing: self.playing,
            loading: rs.loading,
            ended: rs.ended,
            paused_by_user: rs.paused_by_user,
            prev_sync,
            leader: self.listen_is_leader(),
        };
        match decide(&sync, elapsed, &local) {
            SyncAction::Nothing => {}
            SyncAction::Stop => {
                if self.has_track || self.p2.room.loaded_item.is_some() {
                    self.state.detach();
                    self.engine.stop();
                    self.has_track = false;
                    self.position_ms = 0;
                    self.seek_guard = None;
                    self.p2.room.reset_playback_keep_sync();
                    self.external_song = None;
                    self.playing = false;
                    self.buffering = false;
                    self.refresh_tray();
                }
            }
            SyncAction::Load { at_ms, play, .. } => {
                let Some(song) = sync.song.as_ref() else { return };
                let resolved = self.resolve_room_song(song);
                let rs = &mut self.p2.room;
                rs.advance.on_load();
                rs.loaded_item = Some(song.queue_item_id.clone());
                rs.loading = true;
                rs.ended = false;
                rs.pending_seek = (at_ms > 0).then_some(at_ms);
                rs.initial_seek = (at_ms > 0).then_some(at_ms);
                self.state.enter_room();
                self.radio_retry_at = None;
                self.external_song = Some(resolved);
                self.load_current_track_with(false, play);
                if at_ms > 0 {
                    self.engine.seek(at_ms);
                    self.position_ms = at_ms;
                    self.seek_guard = Some((at_ms, Instant::now() + SEEK_GUARD_FOR));
                }
            }
            SyncAction::Seek(ms) => {
                self.listen_seek(ms);
                if sync.playing && !self.playing && !self.p2.room.paused_by_user {
                    self.engine.play();
                    self.playing = true;
                }
            }
            SyncAction::Play => {
                self.engine.play();
                self.playing = true;
            }
            SyncAction::Pause => {
                self.engine.pause();
                self.playing = false;
                self.buffering = false;
            }
        }
    }

    fn listen_seek(&mut self, ms: u64) {
        self.engine.seek(ms);
        self.position_ms = ms;
        self.seek_guard = Some((ms, Instant::now() + SEEK_GUARD_FOR));
    }

    /// The engine started playing (`None`) or reported a position (`Some`): applies a seek that
    /// was waiting for the load. True when it seeked (the position event is stale).
    pub fn listen_on_engine_ready(&mut self, pos_ms: Option<u64>) -> bool {
        let rs = &self.p2.room;
        if !rs.loading && rs.pending_seek.is_none() {
            return false;
        }
        match pos_ms {
            None => {
                if let Some(target) = self.p2.room.pending_seek {
                    let want = self.listen_live_estimate().unwrap_or(target);
                    let init = self.p2.room.initial_seek.unwrap_or(0);
                    if want.abs_diff(init) > MAX_DRIFT_MS && on_loaded(&mut self.p2.room.pending_seek).is_some() {
                        self.p2.room.loading = false;
                        self.p2.room.initial_seek = None;
                        self.listen_seek(want);
                        return true;
                    }
                } else {
                    self.p2.room.loading = false;
                }
                false
            }
            Some(ms) => {
                self.p2.room.loading = false;
                self.p2.room.initial_seek = None;
                if let Some(target) = on_loaded(&mut self.p2.room.pending_seek) {
                    let want = self.listen_live_estimate().unwrap_or(target);
                    if ms.abs_diff(want) > MAX_DRIFT_MS {
                        self.listen_seek(want);
                        return true;
                    }
                }
                false
            }
        }
    }

    pub fn listen_on_ended(&mut self) {
        let rs = &mut self.p2.room;
        rs.loading = false;
        rs.ended = true;
        rs.pending_seek = None;
        rs.initial_seek = None;
        self.playing = false;
        self.buffering = false;
        // A leader asks the room to move on.
        if !self.listen_is_leader() {
            return;
        }
        let Some(item) = self.p2.room.loaded_item.clone() else { return };
        if self.p2.room.advance.on_end(&item, now_ms())
            && !self.listen_send(Command::AutoAdvance, "Couldn't move to the next song")
        {
            self.p2.room.advance.send_failed();
        }
    }

    pub fn listen_on_error(&mut self, message: &str) {
        let rs = &mut self.p2.room;
        rs.loading = false;
        rs.ended = true;
        rs.pending_seek = None;
        rs.initial_seek = None;
        self.playing = false;
        self.buffering = false;
        self.show_toast(format!("Room audio error: {message}"));
    }

    /// Called from the poll loop: keeps up with the room once a second, sends a leader's
    /// position reports and song-end retries.
    pub fn listen_tick(&mut self) {
        if !self.p2.room.joined || !self.state.is_room() {
            return;
        }
        if self.p2.room.last_tick.is_some_and(|t| t.elapsed() < SYNC_TICK) {
            return;
        }
        self.p2.room.last_tick = Some(Instant::now());
        self.listen_apply_sync();
        if !self.listen_is_leader() {
            return;
        }
        if self.p2.room.advance.tick(now_ms()) && !self.listen_send(Command::AutoAdvance, "Couldn't move to the next song")
        {
            self.p2.room.advance.send_failed();
        }
        let rs = &self.p2.room;
        let due_check = rs.report_at.is_none_or(|t| t.elapsed() >= REPORT_EVERY);
        if due_check && self.has_track && !rs.loading && !rs.ended {
            self.p2.room.report_at = Some(Instant::now());
            let pos = self.position_ms;
            let playing = self.playing;
            if self.p2.room.report.due(pos, playing) {
                let cmd = Command::ReportPosition { position_secs: pos as f64 / 1000.0, playing };
                if self.p2.listen_conn.as_ref().is_some_and(|c| c.send(&cmd).is_err()) {
                    self.p2.room.report.force();
                }
            }
        }
    }

    // ---- the player bar in a room --------------------------------------------------------------

    /// Play/pause in a room. A leader drives the room; a listener's pause only mutes them, and
    /// resuming jumps to live.
    pub fn listen_toggle_pause(&mut self) {
        if self.listen_is_leader() {
            if self.playing {
                if self.listen_send(Command::Pause, "Couldn't change playback") {
                    self.engine.pause();
                    self.playing = false;
                }
            } else if self.listen_send(Command::Play, "Couldn't change playback") && self.has_track && !self.p2.room.ended {
                self.engine.play();
                self.playing = true;
            }
            self.p2.room.report.force();
            return;
        }
        if !self.p2.room.paused_by_user && self.playing {
            self.p2.room.paused_by_user = true;
            self.engine.pause();
            self.playing = false;
            return;
        }
        self.p2.room.paused_by_user = false;
        let Some((sync, received)) = self.p2.room.last_sync.clone() else { return };
        if sync.song.is_none() || !sync.playing {
            return;
        }
        let estimate = estimate_ms(&sync, elapsed_ms(&received));
        if self.has_track && !self.p2.room.ended {
            if self.p2.room.loading {
                self.p2.room.pending_seek = Some(estimate);
            } else {
                self.listen_seek(estimate);
            }
            self.engine.play();
            self.playing = true;
        } else {
            self.listen_apply_sync();
        }
    }

    /// A leader seeks here, then tells the room. Listeners can't seek.
    pub fn listen_leader_seek(&mut self, ms: u64) {
        if !self.listen_is_leader() || !self.has_track {
            return;
        }
        if self.listen_send(Command::Seek(ms as f64 / 1000.0), "Couldn't seek") {
            self.listen_seek(ms);
            self.p2.room.report.force();
        }
    }

    pub fn listen_skip_next(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::SkipNext, "Couldn't skip");
        } else if self.listen_controls().can_play_now {
            self.listen_send(Command::ListenerSkipNext, "Couldn't skip");
        }
    }

    pub fn listen_skip_prev(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::SkipPrevious, "Couldn't skip");
        }
    }

    pub fn listen_shuffle(&mut self) {
        if self.listen_is_leader() {
            self.listen_send(Command::ShuffleQueue, "Couldn't shuffle");
        }
    }

    pub fn listen_cycle_repeat(&mut self) {
        if self.listen_is_leader() {
            let next = next_repeat(self.p2.listen_repeat);
            self.listen_send(Command::SetRepeatMode(next), "Couldn't change repeat");
        }
    }

    pub fn listen_play_pause(&mut self) {
        self.listen_toggle_pause();
    }

    // ---- the queue -----------------------------------------------------------------------------

    fn listen_queue_song_id(&self, i: usize) -> Option<String> {
        self.p2.listen_queue.get(i).map(|s| s.song_id.clone()).filter(|id| !id.is_empty())
    }

    pub fn listen_play_song_at(&mut self, i: usize) {
        let Some(id) = self.listen_queue_song_id(i) else { return };
        if self.listen_is_leader() {
            self.listen_send(Command::PlaySongAt(id), "Couldn't play that song");
        } else if self.listen_controls().can_play_now {
            self.listen_send(Command::ListenerPlaySongAt(id), "Couldn't play that song");
        }
    }

    pub fn listen_prioritize_song(&mut self, i: usize) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        self.listen_send(Command::PrioritizeSong(id), "Couldn't move that song");
    }

    pub fn listen_remove_song(&mut self, i: usize) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        self.listen_send(Command::RemoveSong(id), "Couldn't remove that song");
    }

    pub fn listen_move_song(&mut self, i: usize, up: bool) {
        if !self.listen_controls().can_edit_queue {
            return;
        }
        let Some(id) = self.listen_queue_song_id(i) else { return };
        let (to_up, to_down) = move_targets(&self.p2.listen_queue, i);
        let Some(new_order) = (if up { to_up } else { to_down }) else { return };
        self.listen_send(Command::ReorderQueue { song_id: id, new_order }, "Couldn't reorder");
    }

    pub fn listen_song_in_queue(&self, song: &Song) -> bool {
        song.server_id.as_deref().is_some_and(|id| in_queue(&self.p2.listen_queue, id))
    }

    pub fn listen_add_song(&mut self, song: &Song) {
        if !self.listen_controls().can_add {
            return;
        }
        if self.listen_song_in_queue(song) {
            self.show_toast("Already in the queue");
            return;
        }
        let Some(item) = QueueItem::from_song(song, self.p2.listen_queue.len() as u32) else {
            self.show_toast("Couldn't add that song");
            return;
        };
        let cmd = if self.listen_is_leader() { Command::AddSong(item) } else { Command::ListenerAddSong(item) };
        if self.listen_send(cmd, "Couldn't add that song") {
            self.show_toast("Added");
        }
    }

    // ---- people, settings, closing -------------------------------------------------------------

    pub fn listen_kick_user(&mut self, user_id: String, name: &str) {
        if self.listen_controls().can_manage_people && !user_id.is_empty() {
            self.p2.listen_confirm = Some(RoomConfirm::Kick { user_id, name: name.to_owned() });
        }
    }

    pub fn listen_toggle_cohost(&mut self, user_id: String, make_cohost: bool, _name: &str) {
        if !self.listen_controls().can_manage_people || user_id.is_empty() {
            return;
        }
        let cmd = if make_cohost { Command::PromoteCoHost(user_id) } else { Command::DemoteCoHost(user_id) };
        self.listen_send(cmd, "Couldn't change co-host");
    }

    pub fn listen_open_settings(&mut self) {
        if !self.listen_controls().can_settings {
            return;
        }
        if let Some(room) = self.p2.listen_room.as_ref() {
            self.p2.listen_settings_draft = room.settings.clone();
            self.p2.listen_settings_open = true;
        }
    }

    pub fn listen_save_settings(&mut self) {
        if !self.listen_controls().can_settings {
            self.p2.listen_settings_open = false;
            return;
        }
        let s = self.p2.listen_settings_draft.clone();
        if self.listen_send(Command::UpdateRoomSettings(s), "Couldn't save settings") {
            self.p2.listen_settings_open = false;
        }
    }

    pub fn listen_close_room(&mut self) {
        if self.listen_controls().can_close {
            self.p2.listen_confirm = Some(RoomConfirm::Close);
        }
    }

}

impl RoomSync {
    /// The room stopped playing: forget what was loaded but keep the last sync.
    fn reset_playback_keep_sync(&mut self) {
        self.loaded_item = None;
        self.loading = false;
        self.ended = false;
        self.pending_seek = None;
        self.initial_seek = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_codes_are_cleaned_up() {
        assert_eq!(normalize_code(" ab-12 c3 "), "AB12C3");
        assert_eq!(normalize_code("abcdefgh"), "ABCDEF");
        assert_eq!(normalize_code("é!?"), "");
    }

    #[test]
    fn host_confirmations_use_the_slint_wording() {
        let (title, _, label) = RoomConfirm::Leave(None).texts();
        assert_eq!((title.as_str(), label), ("Leave the room?", "Leave anyway"));
        let (_, text, label) = RoomConfirm::Kick { user_id: "u1".into(), name: "Sam".into() }.texts();
        assert_eq!((text.as_str(), label), ("Sam will be removed from the room.", "Remove"));
    }
}
