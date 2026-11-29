//! Listen Along (join only): public room list, room WebSocket, synced playback through the main
//! player, listeners list, room chat (history, emotes, system notices, sending), and UI binding.
use crate::app::{artist_line, post, song_row, with_app, App};
use crate::images::{to_slint, PINNED};
use crate::models::SongsModel;
use crate::screens::chat::{avatar_color, resolve_avatar_url, short};
use crate::screens::Screen;
use crate::{ChatEmoteCell, ChatLine, ChatRow, ChatRun, ListenListenerRow, ListenRoomCard};
use nk_app::chat_state::{
    chat_time, confirm_pending, is_current, layout_runs, name_kind, pending_failed, AnimBudget, Change, ChatLog, Pending,
};
use nk_app::image_queue::JobQueue;
use nk_app::listen_host::{Advance, ReportGate, Role};
use nk_app::listen_state::{decide, estimate_ms, on_loaded, Local, SyncAction, MAX_DRIFT_MS};
use nk_app::state::{listeners_label, LoadState};
use nk_core::chat::emotes::{decode_emote, load_emote_list, EmoteFrames};
use nk_core::chat::{
    initials, is_guest_line, split_emotes, within_limit, ChatEvent, ChatMessage, Emote, EmoteSet, Identity, Run,
};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::listen::conn::{ListenConfig, ListenConnEvent, ListenStatus, RoomConnection};
use nk_core::listen::{self, ListenEvent, Listener, Playback, RepeatMode, Room, RoomSong, Target, LISTEN_WS};
use nk_core::models::Song;
use nk_core::{paths, NkError};
use slint::{Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PING_EVERY_MS: u64 = 10_000;
const SYNC_TICK: Duration = Duration::from_secs(1);
const ROOMS_POLL_EVERY: Duration = Duration::from_secs(30);
const SEEK_GUARD_FOR: Duration = Duration::from_secs(1);
const CODE_LEN: usize = 6;

// Room chat layout & emote budget (320px sidebar - 24px padding - 12px row padding - 32px avatar - 10px gap).
const ROOM_CHAT_ANIM_BUDGET: usize = 1024 * 1024;
const ROOM_CHAT_ANIMATED_ROWS: usize = 25;
const ROOM_CHAT_PICKER_MAX: usize = 98;
const ROOM_CHAT_EMOTE_PX: u32 = 24;
const ROOM_CHAT_LINE_PX: u32 = 230;
const ROOM_CHAT_CHAR_PX: u32 = 8;
const ROOM_CHAT_FRAME_TICK: Duration = Duration::from_millis(33);

fn debug_log(msg: impl std::fmt::Display) {
    if std::env::var_os("NK_LISTEN_DEBUG").is_some() {
        eprintln!("[listen] {msg}");
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn normalize_code(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .take(CODE_LEN)
        .collect()
}

struct RoomEmoteSlot {
    frames: Vec<(Image, u32)>,
    at: usize,
    due: Option<Instant>,
    url: String,
    /// Holds only its first frame; fetched again with frames if it shows in a new message.
    still: bool,
}

#[derive(Default)]
struct RoomChatState {
    img_gen: u64,
    log: ChatLog,
    rows: Option<Rc<VecModel<ChatRow>>>,
    emotes: Option<Arc<EmoteSet>>,
    emotes_loading: bool,
    slots: Vec<RoomEmoteSlot>,
    slot_of: HashMap<String, usize>,
    frames: Option<Rc<VecModel<Image>>>,
    img_jobs: Option<Arc<JobQueue<Option<(usize, String, bool)>>>>,
    budget: Option<Arc<AnimBudget>>,
    avatars: HashMap<String, Image>,
    avatar_requested: HashSet<String>,
    active: HashSet<usize>,
    anim: Option<Timer>,
    pending: Option<Pending>,
    reply_to: Option<String>,
    at_bottom: bool,
    offset: i32,
    draft: String,
    picker: bool,
}

#[derive(Default)]
pub struct ListenState {
    gen: u64,
    pub(crate) conn: Option<RoomConnection>,
    target: Option<Target>,
    identity: Option<Identity>,
    /// Token refused (401/403) by the listen-along server; not retried until session changes.
    refused: Option<String>,
    pub(crate) joined: bool,
    pub(crate) viewing_room: bool,
    pub(crate) status: String,
    pub(crate) room: Option<Room>,
    pub(crate) queue: Vec<RoomSong>,
    listeners: Vec<Listener>,
    listeners_model: Option<Rc<VecModel<ListenListenerRow>>>,
    listeners_avatar_gen: u64,
    chat: RoomChatState,
    last_sync: Option<(Playback, Instant)>,
    /// `(queue_item_id, position_ms, received)` of the previous sync for stale-restart guard.
    prev_sync: Option<(String, u64, Instant)>,
    pub(crate) loaded_item: Option<String>,
    current_song: Option<Song>,
    pub(crate) loading: bool,
    pub(crate) ended: bool,
    paused_by_user: bool,
    /// Seek target applied once the engine reports ready for a new load.
    pending_seek: Option<u64>,
    /// Initial seek queued right after `engine.load`, so we don't seek twice unless drifted.
    initial_seek: Option<u64>,
    sync_timer: Option<Timer>,
    // Public room list + 30 s refresh timer while screen is shown
    pub(crate) rooms: Vec<Room>,
    rooms_gen: u64,
    rooms_loading: bool,
    pub(crate) rooms_error: Option<String>,
    rooms_model: Option<Rc<VecModel<ListenRoomCard>>>,
    rooms_avatar_gen: u64,
    poll_timer: Timer,
    // Room view UI caches (dropped on leave)
    cover_url: Option<String>,
    cover_gen: u64,
    host_avatar_url: Option<String>,
    host_avatar_gen: u64,
    queue_key: Vec<String>,
    queue_gen: u64,
    queue_model: Option<Rc<SongsModel>>,
    // Hosting
    pub(crate) role: Role,
    pub(crate) repeat: RepeatMode,
    pub(crate) report: ReportGate,
    pub(crate) report_at: Option<Instant>,
    pub(crate) advance: Advance,
    /// We were this room's host; losing that after a reconnect means the room has ended.
    pub(crate) hosting: bool,
    /// Frames for the next connect only (a create's starting playlist).
    pub(crate) pending_on_open: Vec<String>,
    /// What to do after the host confirms "Leave anyway".
    pub(crate) after_leave: Option<Box<dyn FnOnce(&mut App)>>,
    /// The "Create a room" dialog.
    pub(crate) create: crate::screens::listen_host::CreateUi,
    /// The "Add a song" dialog.
    pub(crate) add: crate::screens::listen_host::AddUi,
}

impl ListenState {
    /// Forget hosting state (join, leave, end).
    fn reset_hosting(&mut self) {
        self.role = Role::Listener;
        self.repeat = RepeatMode::Off;
        self.report = ReportGate::default();
        self.report_at = None;
        self.advance = Advance::default();
        self.hosting = false;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.conn.is_some() || self.joined
    }
}

impl App {
    // ---- screen lifecycle ----------------------------------------------------------------------

    pub(crate) fn listen_enter(&mut self) {
        if !self.listen.poll_timer.running() {
            self.listen
                .poll_timer
                .start(TimerMode::Repeated, ROOMS_POLL_EVERY, || with_app(|a| a.listen_refresh_rooms()));
        }
        self.listen_refresh_rooms();
        self.listen_render();
        if self.listen.viewing_room {
            self.listen_chat_ensure_anim();
            if self.listen.chat.at_bottom {
                self.listen_chat_scroll_bottom();
            }
        }
    }

    pub(crate) fn listen_leave_screen(&mut self) {
        self.listen.poll_timer.stop();
        self.listen.chat.anim = None;
        self.listen_clear_ui_media();
    }

    /// Release decoded images held by the Listen Along screen (called on screen leave).
    fn listen_clear_ui_media(&mut self) {
        self.listen.cover_gen += 1;
        self.listen.cover_url = None;
        self.listen.host_avatar_gen += 1;
        self.listen.host_avatar_url = None;
        self.listen.rooms_avatar_gen += 1;
        self.listen.rooms_model = None;
        self.listen.listeners_avatar_gen += 1;
        self.listen.listeners_model = None;
        self.listen.queue_gen += 1;
        self.listen.queue_key.clear();
        if let Some(m) = self.listen.queue_model.take() {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_la_rooms(ModelRc::default());
            w.set_la_listener_rows(ModelRc::default());
            w.set_la_now_cover(Image::default());
            w.set_la_host_avatar(Image::default());
            w.set_la_queue(ModelRc::default());
        }
    }

    pub fn listen_back_to_list(&mut self) {
        if !self.listen.viewing_room {
            return;
        }
        self.listen.viewing_room = false;
        self.listen.chat.anim = None;
        self.listen.cover_gen += 1;
        self.listen.cover_url = None;
        self.listen.host_avatar_gen += 1;
        self.listen.host_avatar_url = None;
        self.listen.listeners_avatar_gen += 1;
        self.listen.listeners_model = None;
        self.listen.queue_gen += 1;
        self.listen.queue_key.clear();
        if let Some(m) = self.listen.queue_model.take() {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_la_now_cover(Image::default());
            w.set_la_host_avatar(Image::default());
            w.set_la_listener_rows(ModelRc::default());
            w.set_la_queue(ModelRc::default());
        }
        self.listen_render();
    }

    pub fn listen_show_room(&mut self) {
        if self.listen.joined {
            self.listen.viewing_room = true;
            self.listen_render();
            self.listen_chat_ensure_anim();
            if self.listen.chat.at_bottom {
                self.listen_chat_scroll_bottom();
            }
        }
    }

    pub fn listen_code_edited(&mut self, raw: &str) {
        let code = normalize_code(raw);
        if let Some(w) = self.ui() {
            if w.get_la_code().as_str() != code {
                w.set_la_code(code.as_str().into());
            }
            w.set_la_can_join_code(code.len() == CODE_LEN);
        }
    }

    pub fn listen_join_by_id(&mut self, id: &str) {
        if self.listen_guard_needed() {
            let id = id.to_owned();
            self.listen_confirm_leave(move |a| a.listen_join_by_id(&id));
            return;
        }
        let id = id.trim();
        if !id.is_empty() {
            self.listen_join(Target::Room(id.to_owned()));
        }
    }

    pub fn listen_join_by_code(&mut self, raw: &str) {
        if self.listen_guard_needed() {
            let raw = raw.to_owned();
            self.listen_confirm_leave(move |a| a.listen_join_by_code(&raw));
            return;
        }
        let code = normalize_code(raw);
        if code.len() != CODE_LEN {
            return;
        }
        if let Some(w) = self.ui() {
            w.set_la_code("".into());
            w.set_la_can_join_code(false);
        }
        self.listen_join(Target::Code(code));
    }

    // ---- identity & resolution -----------------------------------------------------------------

    fn listen_who(&mut self) -> Identity {
        let refused = self.listen.refused.clone();
        self.identity_for(refused.as_deref())
    }

    fn listen_signed_in(&self) -> bool {
        matches!(self.listen.identity, Some(Identity::Token(_)))
    }

    fn resolve_room_song(&self, rs: &RoomSong) -> Song {
        let mut song = if !rs.song_id.is_empty() {
            if let LoadState::Ready(c) = &self.state.catalog {
                c.song_by_server_id(&rs.song_id).cloned().unwrap_or_else(|| rs.to_song())
            } else {
                rs.to_song()
            }
        } else {
            rs.to_song()
        };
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

    // ---- connection & playback -----------------------------------------------------------------

    fn listen_connect_as(&mut self, target: Target, identity: Identity) {
        self.listen.gen += 1;
        self.listen.conn = None;
        self.listen.chat.pending = None;
        let signed_in = matches!(identity, Identity::Token(_));
        let cfg = ListenConfig {
            base: LISTEN_WS.to_owned(),
            target: target.clone(),
            identity: identity.clone(),
            gen: self.listen.gen,
            delay_unit_ms: 1000,
            ping_every_ms: PING_EVERY_MS,
            connect_timeout_ms: 10_000,
            profile: self.listen_ws_profile(),
            on_open: std::mem::take(&mut self.listen.pending_on_open),
        };
        self.listen.target = Some(target);
        self.listen.identity = Some(identity);
        self.listen.status = "Connecting…".into();
        self.listen.conn = Some(RoomConnection::start(cfg, |gen, e| {
            post(move |a| a.listen_event(gen, e))
        }));
        if let Some(w) = self.ui() {
            w.set_la_chat_signed_in(signed_in);
        }
    }

    fn listen_start_timer(&mut self) {
        let t = Timer::default();
        t.start(TimerMode::Repeated, SYNC_TICK, || {
            with_app(|a| a.listen_tick());
        });
        self.listen.sync_timer = Some(t);
    }

    fn listen_tick(&mut self) {
        if !self.listen.joined || !self.state.is_room() {
            return;
        }
        self.listen_apply_sync();
        self.listen_host_tick();
        if pending_failed(&self.listen.chat.pending, now_secs()) {
            self.listen.chat.pending = None;
            self.listen_chat_notice("Not sent");
        }
        if self.screen == Screen::Listen && self.listen.viewing_room {
            self.listen_update_progress();
        }
    }

    /// Join a listen-along room by id or invite code.
    pub fn listen_join(&mut self, target: Target) {
        if self.state.is_radio() {
            self.radio_pause();
            self.state.stop_radio();
            self.radio_update_polling();
        }
        self.listen_chat_teardown();
        self.listen.conn = None;
        self.listen.sync_timer = None;
        self.listen.room = None;
        self.listen.queue.clear();
        self.listen.listeners.clear();
        self.listen.listeners_model = None;
        self.listen.listeners_avatar_gen += 1;
        self.listen.queue_key.clear();
        if let Some(m) = self.listen.queue_model.take() {
            m.clear_covers();
        }
        self.listen.last_sync = None;
        self.listen.prev_sync = None;
        self.listen.loaded_item = None;
        self.listen.current_song = None;
        self.listen.loading = false;
        self.listen.ended = false;
        self.listen.paused_by_user = false;
        self.listen.pending_seek = None;
        self.listen.initial_seek = None;
        self.listen.reset_hosting();
        self.listen.joined = true;
        self.listen.viewing_room = true;

        self.listen_chat_init();

        self.state.detach();
        self.engine.stop();
        self.state.enter_room();
        self.has_track = false;
        self.position_ms = 0;
        self.set_playing(false);
        self.refresh_playing_marker();
        self.refresh_heart();
        self.queue_refresh();

        let who = self.listen_who();
        self.listen_connect_as(target, who);
        self.listen_start_timer();
        self.listen_render();
    }

    /// Close the room socket and drop room state without touching whatever new playback took over.
    pub(crate) fn listen_disconnect(&mut self) {
        self.listen_chat_teardown();
        self.listen.gen += 1;
        self.listen.conn = None;
        self.listen.sync_timer = None;
        self.listen.target = None;
        self.listen.identity = None;
        self.listen.joined = false;
        self.listen.viewing_room = false;
        self.listen.status.clear();
        self.listen.room = None;
        self.listen.queue.clear();
        self.listen.listeners.clear();
        self.listen.listeners_model = None;
        self.listen.listeners_avatar_gen += 1;
        self.listen.queue_key.clear();
        if let Some(m) = self.listen.queue_model.take() {
            m.clear_covers();
        }
        self.listen.last_sync = None;
        self.listen.prev_sync = None;
        self.listen.loaded_item = None;
        self.listen.current_song = None;
        self.listen.loading = false;
        self.listen.ended = false;
        self.listen.paused_by_user = false;
        self.listen.pending_seek = None;
        self.listen.initial_seek = None;
        self.listen.reset_hosting();
        self.listen.pending_on_open.clear();
        self.listen_bar_controls();
        if self.screen == Screen::Listen {
            self.listen_render();
        }
    }

    /// Stop room playback and restore the player bar to the user's queue song, paused.
    fn listen_restore_queue(&mut self) {
        self.state.detach();
        self.engine.stop();
        self.state.leave_room();
        self.has_track = false;
        self.position_ms = 0;
        self.seek_guard = None;
        self.set_playing(false);
        let song = self.state.queue.current().cloned();
        if let Some(s) = &song {
            self.singer = s.singer;
            self.apply_theme();
        }
        self.show_now_playing(song.as_ref());
        self.refresh_playing_marker();
        self.refresh_heart();
        // The room overrode the bar's repeat; show the queue's own again.
        let repeat = match self.state.queue.repeat() {
            nk_audio::queue::RepeatMode::Off => 0,
            nk_audio::queue::RepeatMode::One => 1,
            nk_audio::queue::RepeatMode::All => 2,
        };
        if let Some(w) = self.ui() {
            w.set_repeat(repeat);
        }
        self.now_playing_song_changed();
        self.queue_refresh();
    }

    /// Leave the room explicitly and return the player to the user's own queue.
    pub fn listen_leave(&mut self) {
        let was_room = self.state.is_room();
        self.listen_disconnect();
        if was_room {
            self.listen_restore_queue();
        }
        if self.screen == Screen::Listen {
            self.listen_render();
        }
    }

    /// End the room session because of an unrecoverable status (kicked / closed / join failed),
    /// keeping `status` visible in the Listen Along screen.
    fn listen_end_with_status(&mut self, status: &str) {
        let was_room = self.state.is_room();
        self.listen_chat_teardown();
        self.listen.gen += 1;
        self.listen.conn = None;
        self.listen.sync_timer = None;
        self.listen.target = None;
        self.listen.identity = None;
        self.listen.joined = false;
        self.listen.last_sync = None;
        self.listen.prev_sync = None;
        self.listen.loaded_item = None;
        self.listen.current_song = None;
        self.listen.loading = false;
        self.listen.ended = false;
        self.listen.paused_by_user = false;
        self.listen.pending_seek = None;
        self.listen.initial_seek = None;
        self.listen.status = status.to_owned();
        self.listen.reset_hosting();
        self.listen.pending_on_open.clear();
        self.listen_bar_controls();
        if was_room {
            self.listen_restore_queue();
        }
        if self.screen == Screen::Listen {
            self.listen_render();
        }
    }

    /// Sign-in or sign-out while joined to a room: reconnect under the new identity.
    pub(crate) fn listen_identity_changed(&mut self) {
        if !self.listen.joined || self.listen.conn.is_none() {
            return;
        }
        let Some(target) = self.listen.target.clone() else { return };
        let who = self.listen_who();
        if self.listen.identity.as_ref() != Some(&who) {
            self.listen.chat.draft.clear();
            if let Some(w) = self.ui() {
                w.set_la_chat_draft(SharedString::new());
                w.set_la_chat_draft_runs(ModelRc::default());
            }
            self.listen_connect_as(target, who);
            if self.screen == Screen::Listen {
                self.listen_render();
            }
        }
    }

    pub(crate) fn listen_event(&mut self, gen: u64, e: ListenConnEvent) {
        if !is_current(gen, self.listen.gen) || !self.listen.joined {
            return;
        }
        match e {
            ListenConnEvent::Status(s) => {
                debug_log(format!("status={s:?}"));
                match s {
                    ListenStatus::Connecting => self.listen.status = "Connecting…".into(),
                    ListenStatus::Connected => self.listen.status.clear(),
                    ListenStatus::Reconnecting { .. } => self.listen.status = "Reconnecting…".into(),
                    ListenStatus::AuthRefused if matches!(self.listen.target, Some(Target::Create(_))) => {
                        self.listen_end_with_status("Sign in again to host");
                        return;
                    }
                    ListenStatus::AuthRefused => {
                        if let Some(Identity::Token(t)) = &self.listen.identity {
                            self.listen.refused = Some(t.clone());
                        }
                        if let Some(target) = self.listen.target.clone() {
                            let guest = self.listen_who();
                            self.listen_connect_as(target, guest);
                        }
                    }
                    ListenStatus::JoinFailed => {
                        self.listen_end_with_status("Couldn't join the room");
                        return;
                    }
                    ListenStatus::Kicked => {
                        self.listen_end_with_status("You were removed from the room");
                        return;
                    }
                    ListenStatus::Closed => {
                        self.listen_end_with_status("Room closed");
                        return;
                    }
                }
            }
            ListenConnEvent::Event(ev) => match ev {
                ListenEvent::State { room, queue, listeners, playback, repeat } => {
                    // A (re)join: any song-end run from before is stale.
                    self.listen.advance.on_load();
                    debug_log(format!(
                        "RoomState room={} listeners={} queue={}",
                        room.name, room.listener_count, queue.len()
                    ));
                    self.listen.status.clear();
                    if matches!(self.listen.target, Some(Target::Create(_))) {
                        self.listen.target = Some(Target::Room(room.id.clone()));
                    }
                    self.listen.room = Some(room);
                    self.listen.queue = queue;
                    self.listen.listeners = listeners;
                    self.listen.repeat = repeat;
                    if !self.listen_refresh_role() {
                        self.listen_end_with_status("The room has ended");
                        return;
                    }
                    self.listen_record_sync(playback);
                    self.listen_apply_sync();
                }
                ListenEvent::Sync(playback) => {
                    self.listen_record_sync(playback);
                    self.listen_apply_sync();
                }
                ListenEvent::Queue(queue) => {
                    self.listen.queue = queue;
                }
                ListenEvent::Listeners(n) => {
                    if let Some(r) = self.listen.room.as_mut() {
                        r.listener_count = n;
                    }
                }
                ListenEvent::ListenerJoined(l) => {
                    if let Some(existing) = self.listen.listeners.iter_mut().find(|x| x.user_id == l.user_id) {
                        *existing = l;
                    } else {
                        self.listen.listeners.push(l);
                    }
                    if self.screen == Screen::Listen && self.listen.viewing_room {
                        self.listen_render_listeners();
                    }
                    return;
                }
                ListenEvent::ListenerLeft(uid) => {
                    self.listen.listeners.retain(|x| x.user_id != uid);
                    if self.screen == Screen::Listen && self.listen.viewing_room {
                        self.listen_render_listeners();
                    }
                    return;
                }
                ListenEvent::ChatHistory(msgs) => {
                    self.listen_chat_apply(ChatEvent::History(msgs));
                    return;
                }
                ListenEvent::ChatMessage(m) => {
                    self.listen_chat_apply(ChatEvent::Message(m));
                    return;
                }
                ListenEvent::MessageDeleted(id) => {
                    self.listen_chat_apply(ChatEvent::Deleted(id));
                    return;
                }
                ListenEvent::MessagesPurged => {
                    self.listen_chat_apply(ChatEvent::Purged);
                    return;
                }
                ListenEvent::Kicked | ListenEvent::Closed => {}
                ListenEvent::CoHosts(ids) => {
                    if let Some(r) = self.listen.room.as_mut() {
                        r.co_hosts = ids;
                    }
                    let co: Vec<String> = self.listen.room.as_ref().map(|r| r.co_hosts.clone()).unwrap_or_default();
                    for l in self.listen.listeners.iter_mut() {
                        l.is_co_host = co.contains(&l.user_id);
                    }
                    self.listen_refresh_role();
                }
                ListenEvent::Settings(s) => {
                    if let Some(r) = self.listen.room.as_mut() {
                        r.settings = s;
                    }
                    self.listen_bar_controls();
                }
                ListenEvent::Repeat(m) => {
                    self.listen.repeat = m;
                    self.listen_bar_controls();
                }
                ListenEvent::Error(msg) => {
                    self.show_notice(&msg);
                    return;
                }
            },
        }
        if self.screen == Screen::Listen {
            self.listen_render();
        }
    }

    fn listen_record_sync(&mut self, playback: Playback) {
        let now = Instant::now();
        self.listen.advance.on_sync(playback.song.as_ref().map(|s| s.queue_item_id.as_str()));
        if let Some((prev, prev_at)) = &self.listen.last_sync {
            if let (Some(prev_song), Some(new_song)) = (&prev.song, &playback.song) {
                if prev_song.queue_item_id == new_song.queue_item_id {
                    self.listen.prev_sync = Some((prev_song.queue_item_id.clone(), prev.position_ms, *prev_at));
                } else {
                    self.listen.prev_sync = None;
                }
            } else {
                self.listen.prev_sync = None;
            }
        }
        if self.listen.loading {
            if let Some(song) = &playback.song {
                if self.listen.loaded_item.as_deref() == Some(song.queue_item_id.as_str()) {
                    self.listen.pending_seek = Some(playback.position_ms);
                }
            }
        }
        self.listen.last_sync = Some((playback, now));
    }

    fn listen_live_estimate(&self) -> Option<u64> {
        let (sync, received) = self.listen.last_sync.as_ref()?;
        sync.song.as_ref()?;
        let elapsed_ms = received.elapsed().as_millis().min(u64::MAX as u128) as u64;
        Some(estimate_ms(sync, elapsed_ms))
    }

    pub(crate) fn listen_apply_sync(&mut self) {
        if !self.listen.joined || !self.state.is_room() {
            return;
        }
        let Some((sync, received)) = self.listen.last_sync.clone() else { return };
        let elapsed_ms = received.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let prev_sync = self.listen.prev_sync.as_ref().and_then(|(id, pos, at)| {
            sync.song
                .as_ref()
                .filter(|s| s.queue_item_id == *id)
                .map(|_| (*pos, at.elapsed().as_millis().min(u64::MAX as u128) as u64))
        });
        let local = Local {
            item: self.listen.loaded_item.clone(),
            position_ms: self.position_ms.max(0) as u64,
            playing: self.playing,
            loading: self.listen.loading,
            ended: self.listen.ended,
            paused_by_user: self.listen.paused_by_user,
            prev_sync,
            leader: self.listen_is_leader(),
        };
        let action = decide(&sync, elapsed_ms, &local);
        if std::env::var_os("NK_LISTEN_DEBUG").is_some() {
            let est = estimate_ms(&sync, elapsed_ms);
            let drift = est as i64 - local.position_ms as i64;
            debug_log(format!(
                "est={est}ms local={}ms drift={drift:+}ms playing={} loading={} ended={} -> {action:?}",
                local.position_ms, local.playing, local.loading, local.ended
            ));
        }
        match action {
            SyncAction::Nothing => {}
            SyncAction::Stop => {
                if self.has_track || self.listen.loaded_item.is_some() {
                    self.state.detach();
                    self.engine.stop();
                    self.has_track = false;
                    self.position_ms = 0;
                    self.seek_guard = None;
                    self.listen.loaded_item = None;
                    self.listen.current_song = None;
                    self.listen.loading = false;
                    self.listen.ended = false;
                    self.listen.pending_seek = None;
                    self.listen.initial_seek = None;
                    self.set_playing(false);
                    self.show_now_playing(None);
                }
            }
            SyncAction::Load { url, at_ms, play } => {
                let Some(rs) = sync.song.as_ref() else { return };
                self.listen.advance.on_load();
                self.state.enter_room();
                self.listen.loaded_item = Some(rs.queue_item_id.clone());
                self.listen.current_song = Some(self.resolve_room_song(rs));
                self.listen.loading = true;
                self.listen.ended = false;
                self.listen.pending_seek = (at_ms > 0).then_some(at_ms);
                self.listen.initial_seek = (at_ms > 0).then_some(at_ms);

                self.loaded_url = Some(url.clone());
                let id = self.engine.load(url);
                if at_ms > 0 {
                    self.engine.seek(at_ms);
                }
                self.begin_track_with(id, play);
                if !play {
                    self.engine.pause();
                    self.set_playing(false);
                }
                if at_ms > 0 {
                    let pos = at_ms.min(i32::MAX as u64) as i32;
                    self.position_ms = pos;
                    self.seek_guard = Some((pos, Instant::now() + SEEK_GUARD_FOR));
                    if let Some(w) = self.ui() {
                        w.set_position_ms(pos);
                    }
                }
            }
            SyncAction::Seek(ms) => {
                self.listen_seek(ms);
                if sync.playing && !self.playing && !self.listen.paused_by_user {
                    self.engine.play();
                    self.set_playing(true);
                }
            }
            SyncAction::Play => {
                self.engine.play();
                self.set_playing(true);
            }
            SyncAction::Pause => {
                self.engine.pause();
                self.set_playing(false);
            }
        }
    }

    pub(crate) fn listen_seek(&mut self, ms: u64) {
        let pos = ms.min(i32::MAX as u64) as i32;
        self.engine.seek(ms);
        self.position_ms = pos;
        self.seek_guard = Some((pos, Instant::now() + SEEK_GUARD_FOR));
        if let Some(w) = self.ui() {
            w.set_position_ms(pos);
        }
    }

    pub(crate) fn listen_on_engine_ready(&mut self, pos_ms: Option<u64>) -> bool {
        if !self.listen.loading && self.listen.pending_seek.is_none() {
            return false;
        }
        match pos_ms {
            None => {
                if let Some(target) = self.listen.pending_seek {
                    let want = self.listen_live_estimate().unwrap_or(target);
                    let init = self.listen.initial_seek.unwrap_or(0);
                    if want.abs_diff(init) > MAX_DRIFT_MS {
                        if on_loaded(&mut self.listen.pending_seek).is_some() {
                            self.listen.loading = false;
                            self.listen.initial_seek = None;
                            self.listen_seek(want);
                            return true;
                        }
                    }
                } else {
                    self.listen.loading = false;
                }
                false
            }
            Some(ms) => {
                self.listen.loading = false;
                self.listen.initial_seek = None;
                if let Some(target) = on_loaded(&mut self.listen.pending_seek) {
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

    pub(crate) fn listen_on_ended(&mut self) {
        self.listen.loading = false;
        self.listen.ended = true;
        self.listen.pending_seek = None;
        self.listen.initial_seek = None;
        self.set_playing(false);
        self.listen_host_on_ended();
    }

    pub(crate) fn listen_on_error(&mut self, message: &str) {
        self.listen.loading = false;
        self.listen.ended = true;
        self.listen.pending_seek = None;
        self.listen.initial_seek = None;
        self.set_playing(false);
        self.show_notice(&format!("Room audio error: {message}"));
    }

    /// Local play/pause while in a room: pausing mutes you; resuming jumps to live.
    pub(crate) fn listen_toggle_pause(&mut self) {
        if self.listen_is_leader() {
            self.listen_leader_toggle();
            return;
        }
        if !self.listen.paused_by_user && self.playing {
            self.listen.paused_by_user = true;
            self.engine.pause();
            self.set_playing(false);
            return;
        }
        self.listen.paused_by_user = false;
        let Some((sync, received)) = self.listen.last_sync.clone() else { return };
        if sync.song.is_none() || !sync.playing {
            return;
        }
        let estimate = estimate_ms(&sync, received.elapsed().as_millis().min(u64::MAX as u128) as u64);
        if self.has_track && !self.listen.ended {
            if self.listen.loading {
                self.listen.pending_seek = Some(estimate);
                self.engine.play();
                self.set_playing(true);
            } else {
                self.listen_seek(estimate);
                self.engine.play();
                self.set_playing(true);
            }
        } else {
            self.listen_apply_sync();
        }
    }

    pub(crate) fn listen_current_song(&self) -> Option<Song> {
        self.listen.current_song.clone()
    }

    pub(crate) fn listen_show_bar(&mut self) {
        if let Some(w) = self.ui() {
            w.set_live_label("Listening along".into());
        }
        let song = self.listen.current_song.clone();
        if let Some(s) = &song {
            self.singer = s.singer;
            self.apply_theme();
        }
        self.show_now_playing(song.as_ref());
    }

    // ---- room chat -----------------------------------------------------------------------------

    fn listen_chat_init(&mut self) {
        self.listen.chat.offset = nk_app::platform::local_utc_offset_secs();
        self.listen.chat.at_bottom = true;
        let rows = Rc::new(VecModel::<ChatRow>::default());
        let frames = Rc::new(VecModel::from(vec![Image::default()]));
        self.listen.chat.slots = vec![RoomEmoteSlot { frames: Vec::new(), at: 0, due: None, url: String::new(), still: false }];
        if let Some(w) = self.ui() {
            w.set_la_chat_rows(ModelRc::from(rows.clone()));
            w.set_la_chat_frames(ModelRc::from(frames.clone()));
            w.set_la_chat_picker(ModelRc::default());
            w.set_la_chat_picker_open(false);
            w.set_la_chat_draft(SharedString::new());
            w.set_la_chat_draft_runs(ModelRc::default());
            w.set_la_chat_reply_name(SharedString::new());
            w.set_la_chat_notice(SharedString::new());
            w.set_la_chat_new_below(false);
        }
        self.listen.chat.rows = Some(rows);
        self.listen.chat.frames = Some(frames);
        if self.listen.chat.emotes.is_none() {
            if let Some(set) = &self.chat.emotes {
                self.listen.chat.emotes = Some(set.clone());
            } else if !self.listen.chat.emotes_loading {
                self.listen.chat.emotes_loading = true;
                let client = self.client.clone();
                let img_gen = self.listen.chat.img_gen;
                std::thread::spawn(move || {
                    let r = load_emote_list(&client, paths::chat_emotes_cache_file().as_deref(), now_secs());
                    post(move |a| a.on_listen_chat_emotes(img_gen, r));
                });
            }
        }
    }

    fn listen_chat_teardown(&mut self) {
        let img_gen = self.listen.chat.img_gen + 1;
        if let Some(q) = &self.listen.chat.img_jobs {
            q.retire_below(u64::MAX);
            q.push(None, u64::MAX);
        }
        self.listen.chat = RoomChatState { img_gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_la_chat_rows(ModelRc::default());
            w.set_la_chat_frames(ModelRc::default());
            w.set_la_chat_picker(ModelRc::default());
            w.set_la_chat_picker_open(false);
            w.set_la_chat_draft(SharedString::new());
            w.set_la_chat_draft_runs(ModelRc::default());
            w.set_la_chat_reply_name(SharedString::new());
            w.set_la_chat_notice(SharedString::new());
            w.set_la_chat_new_below(false);
        }
    }

    fn on_listen_chat_emotes(&mut self, img_gen: u64, r: Result<EmoteSet, NkError>) {
        if img_gen != self.listen.chat.img_gen {
            return;
        }
        self.listen.chat.emotes_loading = false;
        if let Ok(set) = r {
            self.listen.chat.emotes = Some(Arc::new(set));
            self.listen_chat_rebuild_rows();
            self.listen_chat_render_draft();
        }
    }

    fn listen_chat_emote_set(&self) -> Arc<EmoteSet> {
        self.listen.chat.emotes.clone().unwrap_or_default()
    }

    fn listen_chat_apply(&mut self, ev: ChatEvent) {
        if let ChatEvent::Message(m) = &ev {
            if confirm_pending(&mut self.listen.chat.pending, m) {
                self.listen_chat_notice("");
            }
        }
        let change = self.listen.chat.log.apply(&ev);
        match change {
            Change::Reset => self.listen_chat_rebuild_rows(),
            Change::Appended { dropped_front, added } => {
                let msgs = self.listen.chat.log.messages();
                let new: Vec<ChatMessage> = msgs.iter().skip(msgs.len().saturating_sub(added)).cloned().collect();
                let new_rows: Vec<ChatRow> = new.iter().map(|m| self.listen_chat_row(m)).collect();
                if let Some(rows) = self.listen.chat.rows.clone() {
                    for _ in 0..dropped_front.min(rows.row_count()) {
                        rows.remove(0);
                    }
                    for row in new_rows {
                        rows.push(row);
                    }
                }
                self.listen_chat_refresh_active();
                self.listen_chat_after_new_rows();
            }
            Change::Updated(i) => {
                let Some(m) = self.listen.chat.log.messages().get(i).cloned() else { return };
                let row = self.listen_chat_row(&m);
                if let Some(rows) = &self.listen.chat.rows {
                    if i < rows.row_count() {
                        rows.set_row_data(i, row);
                    }
                }
            }
            Change::None => {}
        }
    }

    fn listen_chat_rebuild_rows(&mut self) {
        let msgs: Vec<ChatMessage> = self.listen.chat.log.messages().iter().cloned().collect();
        let rows: Vec<ChatRow> = msgs.iter().map(|m| self.listen_chat_row(m)).collect();
        if let Some(model) = &self.listen.chat.rows {
            model.set_vec(rows);
        }
        self.listen_chat_refresh_active();
        self.listen.chat.at_bottom = true;
        if let Some(w) = self.ui() {
            w.set_la_chat_new_below(false);
        }
        self.listen_chat_scroll_bottom();
    }

    fn listen_chat_after_new_rows(&mut self) {
        if self.listen.chat.at_bottom {
            self.listen_chat_scroll_bottom();
        } else if let Some(w) = self.ui() {
            w.set_la_chat_new_below(true);
        }
    }

    fn listen_chat_scroll_bottom(&self) {
        for ms in [30, 250] {
            Timer::single_shot(Duration::from_millis(ms), || {
                with_app(|a| {
                    if a.screen == Screen::Listen && a.listen.viewing_room && a.listen.chat.at_bottom {
                        if let Some(w) = a.ui() {
                            w.set_la_chat_scroll_tick(w.get_la_chat_scroll_tick().wrapping_add(1));
                        }
                    }
                })
            });
        }
    }

    fn listen_chat_runs(&mut self, runs: &[Run]) -> Vec<ChatRun> {
        runs.iter()
            .map(|r| match r {
                Run::Text(t) => ChatRun { emote: false, text: t.as_str().into(), slot: 0 },
                Run::Emote(e) => {
                    ChatRun { emote: true, text: SharedString::new(), slot: self.listen_chat_slot(e, true) as i32 }
                }
                Run::Sticker => ChatRun { emote: false, text: "[sticker]".into(), slot: 0 },
            })
            .collect()
    }

    fn listen_chat_row(&mut self, m: &ChatMessage) -> ChatRow {
        if m.is_system {
            return ChatRow {
                id: m.id.as_str().into(),
                system: true,
                system_text: m.content.as_str().into(),
                ..Default::default()
            };
        }
        let set = self.listen_chat_emote_set();
        let lines: Vec<ChatLine> = if m.is_deleted {
            Vec::new()
        } else {
            let runs = split_emotes(&m.content, &set);
            layout_runs(&runs, ROOM_CHAT_LINE_PX, ROOM_CHAT_CHAR_PX, ROOM_CHAT_EMOTE_PX)
                .iter()
                .map(|l| ChatLine { runs: ModelRc::new(VecModel::from(self.listen_chat_runs(l))) })
                .collect()
        };
        let name = if !m.display_name.trim().is_empty() {
            m.display_name.clone()
        } else {
            m.bot_name.clone().unwrap_or_else(|| "Guest".to_owned())
        };
        let key = if m.user_id.is_empty() { &name } else { &m.user_id };
        let (reply_name, reply_text) = match &m.reply_to {
            Some(r) => (r.display_name.clone(), short(&r.content, 50)),
            None => (String::new(), String::new()),
        };
        let avatar = self.listen_chat_avatar(&m.avatar_url);
        ChatRow {
            id: m.id.as_str().into(),
            avatar,
            initials: initials(&name).into(),
            color: avatar_color(key),
            name: name.as_str().into(),
            kind: name_kind(m),
            level: m.user_level.min(i32::MAX as u32) as i32,
            time: chat_time(&m.timestamp, self.listen.chat.offset).into(),
            deleted: m.is_deleted,
            system: false,
            system_text: SharedString::new(),
            reply_name: reply_name.into(),
            reply_text: reply_text.into(),
            lines: ModelRc::new(VecModel::from(lines)),
        }
    }

    fn listen_chat_avatar(&mut self, raw: &str) -> Image {
        let Some(url) = resolve_avatar_url(raw) else { return Image::default() };
        if let Some(img) = self.listen.chat.avatars.get(&url) {
            return img.clone();
        }
        if self.listen.chat.avatar_requested.insert(url.clone()) {
            let gen = self.listen.chat.img_gen;
            let px = ((32.0 * self.scale.max(1.0)).round() as u32).max(32);
            let key = url.clone();
            self.loader
                .request(url, px, PINNED, move |rgba| post(move |a| a.on_listen_chat_avatar(gen, key, rgba)));
        }
        Image::default()
    }

    fn on_listen_chat_avatar(&mut self, gen: u64, url: String, rgba: Rgba) {
        if gen != self.listen.chat.img_gen {
            return;
        }
        let img = to_slint(&rgba);
        self.listen.chat.avatars.insert(url.clone(), img.clone());
        let Some(rows) = &self.listen.chat.rows else { return };
        for (i, m) in self.listen.chat.log.messages().iter().enumerate() {
            if i >= rows.row_count() {
                break;
            }
            if !m.is_system && resolve_avatar_url(&m.avatar_url).as_deref() == Some(url.as_str()) {
                if let Some(mut row) = rows.row_data(i) {
                    row.avatar = img.clone();
                    rows.set_row_data(i, row);
                }
            }
        }
    }

    fn listen_chat_slot(&mut self, e: &Emote, animate: bool) -> usize {
        if let Some(&s) = self.listen.chat.slot_of.get(&e.id) {
            return s;
        }
        let Some(frames) = &self.listen.chat.frames else { return 0 };
        let slot = self.listen.chat.slots.len();
        self.listen.chat.slots.push(RoomEmoteSlot { frames: Vec::new(), at: 0, due: None, url: e.url.clone(), still: !animate });
        frames.push(Image::default());
        self.listen.chat.slot_of.insert(e.id.clone(), slot);
        if self.listen.chat.img_jobs.is_none() {
            let budget = Arc::new(AnimBudget::new(ROOM_CHAT_ANIM_BUDGET));
            self.listen.chat.img_jobs = Some(self.listen_chat_image_worker(budget.clone()));
            self.listen.chat.budget = Some(budget);
        }
        if let Some(q) = &self.listen.chat.img_jobs {
            q.push(Some((slot, e.url.clone(), animate)), 0);
        }
        slot
    }

    fn listen_chat_image_worker(&self, budget: Arc<AnimBudget>) -> Arc<JobQueue<Option<(usize, String, bool)>>> {
        let jobs: Arc<JobQueue<Option<(usize, String, bool)>>> = Arc::new(JobQueue::new());
        let rx = jobs.clone();
        let gen = self.listen.chat.img_gen;
        let client = self.client.clone();
        let height = ((ROOM_CHAT_EMOTE_PX as f32) * self.scale.max(1.0)).round() as u32;
        let _ = std::thread::Builder::new().name("nk-room-img".into()).spawn(move || {
            while let Some((slot, url, animate)) = rx.pop_blocking() {
                let left = if animate { budget.left() } else { 0 };
                let Ok(frames) = client.get_bytes(&url).and_then(|b| decode_emote(&b, height, left)) else { continue };
                let first = frames.frames.first().map_or(0, |f| f.0.pixels.len());
                let extra = frames.bytes().saturating_sub(first);
                budget.spend(extra);
                post(move |a| a.on_listen_chat_emote(gen, slot, frames));
            }
        });
        jobs
    }

    fn on_listen_chat_emote(&mut self, gen: u64, slot: usize, f: EmoteFrames) {
        if gen != self.listen.chat.img_gen {
            return;
        }
        let (Some(frames), Some(s)) = (self.listen.chat.frames.clone(), self.listen.chat.slots.get_mut(slot)) else {
            return;
        };
        s.frames = f.frames.iter().map(|(img, d)| (to_slint(img), *d)).collect();
        s.at = 0;
        if s.frames.len() > 1 && !self.listen.chat.active.contains(&slot) {
            if let Some(b) = &self.listen.chat.budget {
                b.give_back(crate::screens::chat::extra_frame_bytes(&s.frames));
            }
            s.frames.truncate(1);
            s.still = true;
        }
        s.due = (s.frames.len() > 1).then(|| Instant::now() + Duration::from_millis(s.frames[0].1 as u64));
        if let Some((img, _)) = s.frames.first() {
            if slot < frames.row_count() {
                frames.set_row_data(slot, img.clone());
            }
        }
        self.listen_chat_ensure_anim();
    }

    fn listen_chat_refresh_active(&mut self) {
        let set = self.listen_chat_emote_set();
        let msgs = self.listen.chat.log.messages();
        let mut active = HashSet::new();
        for m in msgs.iter().rev().take(ROOM_CHAT_ANIMATED_ROWS).filter(|m| !m.is_deleted && !m.is_system) {
            for r in split_emotes(&m.content, &set) {
                if let Run::Emote(e) = r {
                    if let Some(&s) = self.listen.chat.slot_of.get(&e.id) {
                        active.insert(s);
                    }
                }
            }
        }
        // Same as the radio chat: stopped emotes give their frames back, restarted ones refetch.
        let frames = self.listen.chat.frames.clone();
        for &i in self.listen.chat.active.difference(&active) {
            let Some(s) = self.listen.chat.slots.get_mut(i) else { continue };
            if s.frames.len() > 1 {
                if let Some(b) = &self.listen.chat.budget {
                    b.give_back(crate::screens::chat::extra_frame_bytes(&s.frames));
                }
                s.frames.truncate(1);
                (s.at, s.due, s.still) = (0, None, true);
                if let (Some(m), Some((img, _))) = (&frames, s.frames.first()) {
                    if i < m.row_count() {
                        m.set_row_data(i, img.clone());
                    }
                }
            }
        }
        for &i in active.difference(&self.listen.chat.active) {
            let Some(s) = self.listen.chat.slots.get_mut(i) else { continue };
            if s.still {
                s.still = false;
                if let Some(q) = &self.listen.chat.img_jobs {
                    q.push(Some((i, s.url.clone(), true)), 0);
                }
            }
        }
        self.listen.chat.active = active;
        self.listen_chat_ensure_anim();
    }

    fn listen_chat_ensure_anim(&mut self) {
        let visible = self.screen == Screen::Listen && self.listen.viewing_room;
        let any = visible
            && self
                .listen
                .chat
                .active
                .iter()
                .any(|&s| self.listen.chat.slots.get(s).is_some_and(|s| s.frames.len() > 1));
        match (any, self.listen.chat.anim.is_some()) {
            (true, false) => {
                let t = Timer::default();
                t.start(TimerMode::Repeated, ROOM_CHAT_FRAME_TICK, || with_app(|a| a.listen_chat_animate()));
                self.listen.chat.anim = Some(t);
            }
            (false, true) => self.listen.chat.anim = None,
            _ => {}
        }
    }

    fn listen_chat_animate(&mut self) {
        let Some(frames) = self.listen.chat.frames.clone() else { return };
        if self.screen != Screen::Listen || !self.listen.viewing_room {
            self.listen.chat.anim = None;
            return;
        }
        let now = Instant::now();
        let mut any = false;
        for &i in &self.listen.chat.active {
            let Some(s) = self.listen.chat.slots.get_mut(i) else { continue };
            if s.frames.len() < 2 {
                continue;
            }
            any = true;
            if s.due.is_some_and(|d| now >= d) {
                s.at = (s.at + 1) % s.frames.len();
                s.due = Some(now + Duration::from_millis(s.frames[s.at].1.max(20) as u64));
                if i < frames.row_count() {
                    frames.set_row_data(i, s.frames[s.at].0.clone());
                }
            }
        }
        if !any {
            self.listen.chat.anim = None;
        }
    }

    fn listen_chat_notice(&self, text: &str) {
        if let Some(w) = self.ui() {
            w.set_la_chat_notice(text.into());
        }
    }

    pub fn listen_chat_scrolled(&mut self, at_bottom: bool) {
        self.listen.chat.at_bottom = at_bottom;
        let dropped = self.listen.chat.log.set_hold(!at_bottom);
        if let Some(rows) = &self.listen.chat.rows {
            for _ in 0..dropped.min(rows.row_count()) {
                rows.remove(0);
            }
        }
        if at_bottom {
            if let Some(w) = self.ui() {
                w.set_la_chat_new_below(false);
            }
        }
    }

    pub fn listen_chat_jump_bottom(&mut self) {
        self.listen.chat.at_bottom = true;
        let dropped = self.listen.chat.log.set_hold(false);
        if let Some(rows) = &self.listen.chat.rows {
            for _ in 0..dropped.min(rows.row_count()) {
                rows.remove(0);
            }
        }
        if let Some(w) = self.ui() {
            w.set_la_chat_new_below(false);
        }
        self.listen_chat_scroll_bottom();
    }

    pub fn listen_chat_reply(&mut self, id: &str) {
        let Some(m) = self.listen.chat.log.messages().iter().find(|m| m.id == id && !m.is_system) else {
            return;
        };
        let name = if m.display_name.is_empty() { "Guest".to_owned() } else { m.display_name.clone() };
        self.listen.chat.reply_to = Some(id.to_owned());
        if let Some(w) = self.ui() {
            w.set_la_chat_reply_name(name.into());
        }
    }

    pub fn listen_chat_cancel_reply(&mut self) {
        self.listen.chat.reply_to = None;
        if let Some(w) = self.ui() {
            w.set_la_chat_reply_name(SharedString::new());
        }
    }

    fn listen_chat_render_draft(&mut self) {
        if self.listen_signed_in() {
            return;
        }
        let runs = split_emotes(&self.listen.chat.draft, &self.listen_chat_emote_set());
        let runs: Vec<Run> = runs.into_iter().filter(|r| !matches!(r, Run::Text(t) if t.trim().is_empty())).collect();
        let runs = self.listen_chat_runs(&runs);
        if let Some(w) = self.ui() {
            w.set_la_chat_draft_runs(ModelRc::new(VecModel::from(runs)));
        }
    }

    pub fn listen_chat_pick_emote(&mut self, name: &str) {
        if self.listen_signed_in() {
            let Some(w) = self.ui() else { return };
            let mut d = w.get_la_chat_draft().to_string();
            if !d.is_empty() && !d.ends_with(' ') {
                d.push(' ');
            }
            d.push_str(&format!(":{name}: "));
            w.set_la_chat_draft(d.into());
        } else {
            let next = format!("{}:{name}: ", self.listen.chat.draft);
            if within_limit(next.trim_end()) {
                self.listen.chat.draft = next;
            }
            self.listen_chat_render_draft();
        }
    }

    pub fn listen_chat_backspace_emote(&mut self) {
        let d = self.listen.chat.draft.trim_end();
        self.listen.chat.draft = match d.rfind(' ') {
            Some(i) => d[..=i].to_owned(),
            None => String::new(),
        };
        self.listen_chat_render_draft();
    }

    pub fn listen_chat_toggle_picker(&mut self) {
        self.listen.chat.picker = !self.listen.chat.picker;
        if let Some(w) = self.ui() {
            w.set_la_chat_picker_open(self.listen.chat.picker);
        }
        if self.listen.chat.picker {
            self.listen_chat_picker_search("");
        } else if let Some(w) = self.ui() {
            w.set_la_chat_picker(ModelRc::default());
        }
    }

    pub fn listen_chat_picker_search(&mut self, q: &str) {
        let set = self.listen_chat_emote_set();
        let hits: Vec<Emote> = set.search(q, ROOM_CHAT_PICKER_MAX).into_iter().cloned().collect();
        let cells: Vec<ChatEmoteCell> = hits
            .iter()
            .map(|e| ChatEmoteCell { name: e.name.as_str().into(), slot: self.listen_chat_slot(e, false) as i32 })
            .collect();
        if let Some(w) = self.ui() {
            w.set_la_chat_picker(ModelRc::new(VecModel::from(cells)));
        }
    }

    pub fn listen_chat_send(&mut self) {
        let content = if self.listen_signed_in() {
            self.ui().map(|w| w.get_la_chat_draft().to_string()).unwrap_or_default()
        } else {
            self.listen.chat.draft.clone()
        };
        let content = content.trim().to_owned();
        if content.is_empty() {
            return;
        }
        if !within_limit(&content) {
            self.listen_chat_notice("Messages can be up to 300 characters");
            return;
        }
        if !self.listen_signed_in() && !is_guest_line(&content, &self.listen_chat_emote_set()) {
            self.listen_chat_notice("Guests can send emotes only");
            return;
        }
        let Some(conn) = &self.listen.conn else { return };
        match conn.send_chat(&content, self.listen.chat.reply_to.as_deref()) {
            Ok(()) => {
                self.listen.chat.pending = Some(Pending { content, sent_at: now_secs(), user_id: self.own_user_id() });
                self.listen.chat.draft.clear();
                self.listen_chat_notice("");
                self.listen_chat_cancel_reply();
                if let Some(w) = self.ui() {
                    w.set_la_chat_draft(SharedString::new());
                    w.set_la_chat_draft_runs(ModelRc::default());
                }
                self.listen_chat_jump_bottom();
            }
            Err(_) => self.listen_chat_notice("Not connected"),
        }
    }

    // ---- public room list ----------------------------------------------------------------------

    pub fn listen_refresh_rooms(&mut self) {
        if self.listen.rooms_loading {
            return;
        }
        self.listen.rooms_loading = true;
        self.listen.rooms_gen += 1;
        if self.screen == Screen::Listen {
            if let Some(w) = self.ui() {
                w.set_la_rooms_loading(true);
            }
        }
        let gen = self.listen.rooms_gen;
        let client = self.client.clone();
        std::thread::spawn(move || {
            let res = listen::fetch_public_rooms(&client);
            post(move |a| a.on_listen_rooms(gen, res));
        });
    }

    fn on_listen_rooms(&mut self, gen: u64, res: Result<Vec<Room>, NkError>) {
        if gen != self.listen.rooms_gen {
            return;
        }
        self.listen.rooms_loading = false;
        match res {
            Ok(rooms) => {
                self.listen.rooms = rooms;
                self.listen.rooms_error = None;
            }
            Err(e) => {
                self.listen.rooms_error = Some(format!("Couldn't load rooms: {e}"));
            }
        }
        if self.screen == Screen::Listen {
            self.listen_render();
        }
    }

    // ---- UI rendering --------------------------------------------------------------------------

    pub(crate) fn listen_render(&mut self) {
        if self.screen != Screen::Listen {
            return;
        }
        let Some(w) = self.ui() else { return };
        w.set_la_joined(self.listen.joined);
        w.set_la_viewing_room(self.listen.viewing_room);
        w.set_la_status(self.listen.status.as_str().into());
        w.set_la_rooms_loading(self.listen.rooms_loading);
        w.set_la_rooms_error(self.listen.rooms_error.clone().unwrap_or_default().into());
        w.set_la_can_host(matches!(self.library.st.session, nk_app::state::Session::SignedIn { .. }));
        self.listen_host_render();
        let Some(w) = self.ui() else { return };

        if let Some(r) = &self.listen.room {
            w.set_la_room_name(r.name.as_str().into());
            w.set_la_host(r.host_name.as_str().into());
            w.set_la_host_initials(initials(&r.host_name).into());
            w.set_la_listeners(listeners_label(r.listener_count).into());
            w.set_la_listener_count(r.listener_count.min(i32::MAX as u32) as i32);
        } else {
            w.set_la_room_name("".into());
            w.set_la_host("".into());
            w.set_la_host_initials("".into());
            w.set_la_listeners("".into());
            w.set_la_listener_count(0);
        }

        if self.listen.viewing_room {
            w.set_la_chat_signed_in(self.listen_signed_in());
            let host_avatar = self.listen.room.as_ref().and_then(|r| r.host_avatar.clone());
            self.listen_host_avatar(host_avatar);

            let current_song = self.listen.current_song.clone();
            match &current_song {
                Some(s) => {
                    w.set_la_now_title(s.title.as_str().into());
                    w.set_la_now_artist(artist_line(s).into());
                }
                None => {
                    w.set_la_now_title("".into());
                    w.set_la_now_artist("".into());
                }
            }
            self.listen_hero_cover(current_song.and_then(|s| s.cover_url));
            self.listen_update_progress();
            self.listen_render_queue();
            self.listen_render_listeners();
        } else {
            self.listen_render_rooms();
        }
    }

    fn listen_render_listeners(&mut self) {
        let mut named: Vec<&Listener> = Vec::new();
        let mut guests = 0usize;
        for l in &self.listen.listeners {
            if l.user_id.starts_with("guest_") && !l.is_host && !l.is_co_host {
                guests += 1;
            } else {
                named.push(l);
            }
        }
        named.sort_by(|a, b| {
            b.is_host
                .cmp(&a.is_host)
                .then(b.is_co_host.cmp(&a.is_co_host))
                .then(a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
        });

        let my_ids = self.listen_my_ids();
        let mut rows: Vec<ListenListenerRow> = Vec::with_capacity(named.len() + usize::from(guests > 0));
        let mut urls: Vec<Option<String>> = Vec::with_capacity(named.len());
        for l in &named {
            let name = if l.display_name.is_empty() { "Listener" } else { l.display_name.as_str() };
            rows.push(ListenListenerRow {
                name: name.into(),
                initials: initials(name).into(),
                avatar: Image::default(),
                is_host: l.is_host,
                is_co_host: l.is_co_host,
                is_guest: false,
                user_id: l.user_id.as_str().into(),
                is_me: my_ids.iter().any(|m| m.eq_ignore_ascii_case(&l.user_id)),
            });
            urls.push(l.avatar_url.clone());
        }
        if guests > 0 {
            let label = if guests == 1 { "1 Guest".to_owned() } else { format!("{guests} Guests") };
            rows.push(ListenListenerRow {
                name: label.into(),
                initials: "".into(),
                avatar: Image::default(),
                is_host: false,
                is_co_host: false,
                is_guest: true,
                user_id: "".into(),
                is_me: false,
            });
        }

        let count = self
            .listen
            .room
            .as_ref()
            .map(|r| r.listener_count)
            .unwrap_or(self.listen.listeners.len() as u32)
            .max(self.listen.listeners.len() as u32);
        self.listen.listeners_avatar_gen += 1;
        let gen = self.listen.listeners_avatar_gen;
        let model = Rc::new(VecModel::from(rows));
        self.listen.listeners_model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_la_listener_count(count.min(i32::MAX as u32) as i32);
            w.set_la_listener_rows(ModelRc::from(model));
        }
        let width = ThumbSize::List.decode_width(self.scale);
        let img_gen = self.image_gen.get();
        for (i, url) in urls.into_iter().enumerate() {
            let Some(url) = url else { continue };
            self.loader.request(url, width, img_gen, move |rgba| {
                post(move |a| a.on_listen_listener_avatar(gen, i, rgba));
            });
        }
    }

    fn on_listen_listener_avatar(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen != self.listen.listeners_avatar_gen || self.screen != Screen::Listen || !self.listen.viewing_room {
            return;
        }
        if let Some(m) = &self.listen.listeners_model {
            if let Some(mut row) = m.row_data(index) {
                row.avatar = to_slint(&rgba);
                m.set_row_data(index, row);
            }
        }
    }

    fn listen_update_progress(&self) {
        let Some(w) = self.ui() else { return };
        let (pos, dur) = match self.listen.last_sync.as_ref() {
            Some((sync, received)) if sync.song.is_some() => {
                let dur = sync
                    .song
                    .as_ref()
                    .map(|s| s.duration_ms)
                    .filter(|&d| d > 0)
                    .or_else(|| self.listen.current_song.as_ref().map(|s| s.duration_ms))
                    .unwrap_or(0);
                let est = estimate_ms(sync, received.elapsed().as_millis().min(u64::MAX as u128) as u64);
                let pos = if dur > 0 { est.min(dur) } else { est };
                (pos.min(i32::MAX as u64) as i32, dur.min(i32::MAX as u64) as i32)
            }
            _ => (0, 0),
        };
        w.set_la_position_ms(pos);
        w.set_la_duration_ms(dur);
    }

    fn listen_render_rooms(&mut self) {
        let cards: Vec<ListenRoomCard> = self
            .listen
            .rooms
            .iter()
            .map(|r| ListenRoomCard {
                id: r.id.as_str().into(),
                name: r.name.as_str().into(),
                host: r.host_name.as_str().into(),
                host_initials: initials(&r.host_name).into(),
                host_avatar: Image::default(),
                listeners: listeners_label(r.listener_count).into(),
                now_title: r.now_title.clone().unwrap_or_default().into(),
            })
            .collect();
        let urls: Vec<Option<String>> = self.listen.rooms.iter().map(|r| r.host_avatar.clone()).collect();
        self.listen.rooms_avatar_gen += 1;
        let gen = self.listen.rooms_avatar_gen;
        let model = Rc::new(VecModel::from(cards));
        self.listen.rooms_model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_la_rooms(ModelRc::from(model));
        }
        let width = ThumbSize::List.decode_width(self.scale);
        let img_gen = self.image_gen.get();
        for (i, url) in urls.into_iter().enumerate() {
            let Some(url) = url else { continue };
            self.loader.request(url, width, img_gen, move |rgba| {
                post(move |a| a.on_listen_room_avatar(gen, i, rgba));
            });
        }
    }

    fn on_listen_room_avatar(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen != self.listen.rooms_avatar_gen || self.screen != Screen::Listen || self.listen.viewing_room {
            return;
        }
        if let Some(m) = &self.listen.rooms_model {
            if let Some(mut row) = m.row_data(index) {
                row.host_avatar = to_slint(&rgba);
                m.set_row_data(index, row);
            }
        }
    }

    fn listen_host_avatar(&mut self, url: Option<String>) {
        if url == self.listen.host_avatar_url {
            return;
        }
        self.listen.host_avatar_url = url.clone();
        self.listen.host_avatar_gen += 1;
        if let Some(w) = self.ui() {
            w.set_la_host_avatar(Image::default());
        }
        let Some(url) = url else { return };
        let gen = self.listen.host_avatar_gen;
        let width = ThumbSize::List.decode_width(self.scale);
        self.loader.request(url, width, self.image_gen.get(), move |rgba| {
            post(move |a| a.on_listen_host_avatar(gen, rgba));
        });
    }

    fn on_listen_host_avatar(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.listen.host_avatar_gen && self.screen == Screen::Listen && self.listen.viewing_room {
            if let Some(w) = self.ui() {
                w.set_la_host_avatar(to_slint(&rgba));
            }
        }
    }

    fn listen_hero_cover(&mut self, url: Option<String>) {
        if url == self.listen.cover_url {
            return;
        }
        self.listen.cover_url = url.clone();
        self.listen.cover_gen += 1;
        if let Some(w) = self.ui() {
            w.set_la_now_cover(Image::default());
        }
        let Some(url) = url else { return };
        let gen = self.listen.cover_gen;
        let width = ThumbSize::Hero.decode_width(self.scale);
        self.loader.request(url, width, self.image_gen.get(), move |rgba| {
            post(move |a| a.on_listen_hero_cover(gen, rgba));
        });
    }

    fn on_listen_hero_cover(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.listen.cover_gen && self.screen == Screen::Listen && self.listen.viewing_room {
            if let Some(w) = self.ui() {
                w.set_la_now_cover(to_slint(&rgba));
            }
        }
    }

    fn listen_render_queue(&mut self) {
        let current_item = self
            .listen
            .last_sync
            .as_ref()
            .and_then(|(p, _)| p.song.as_ref())
            .map(|s| s.queue_item_id.as_str());
        let current_idx = current_item
            .and_then(|id| self.listen.queue.iter().position(|q| q.queue_item_id == id));

        let key: Vec<String> = self
            .listen
            .queue
            .iter()
            .map(|s| format!("{}|{}", s.queue_item_id, s.title))
            .collect();
        if key != self.listen.queue_key || self.listen.queue_model.is_none() {
            self.listen.queue_key = key;
            self.listen.queue_gen += 1;
            let gen = self.listen.queue_gen;
            let songs: Vec<Song> = self.listen.queue.iter().map(|rs| self.resolve_room_song(rs)).collect();
            let rows = songs.iter().map(song_row).collect();
            let urls = songs.iter().map(|s| s.cover_url.clone()).collect();
            let model = Rc::new(SongsModel::new(
                rows,
                urls,
                self.requester(ThumbSize::List, move |i, rgba| {
                    post(move |app| app.on_listen_queue_cover(gen, i, rgba))
                }),
            ));
            if let Some(old) = self.listen.queue_model.replace(model.clone()) {
                old.clear_covers();
            }
            if let Some(w) = self.ui() {
                w.set_la_queue(ModelRc::from(model));
            }
        }
        if let Some(m) = &self.listen.queue_model {
            m.set_playing(current_idx);
        }
        if let Some(w) = self.ui() {
            w.set_la_current_index(current_idx.map_or(-1, |i| i as i32));
        }
    }

    fn on_listen_queue_cover(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.listen.queue_gen && self.screen == Screen::Listen && self.listen.viewing_room {
            if let Some(m) = &self.listen.queue_model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }
}
