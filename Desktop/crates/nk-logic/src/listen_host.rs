//! Pure Listen Along hosting rules: roles, which controls a role gets, when the host reports its
//! position, and the song-end auto-advance retry. No Slint or audio types.
use nk_core::listen::{QueueItem, RepeatMode, Room, RoomSettings, RoomSong};
use nk_core::models::Song;

/// Report when the position moved more than this since the last report (site: 6 s).
pub const REPORT_JUMP_MS: u64 = 6_000;
/// Resend `AutoAdvance` after this long without a song change.
pub const ADVANCE_RETRY_MS: u64 = 2_000;
/// At most this many `AutoAdvance` sends per song end.
pub const ADVANCE_MAX_SENDS: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    Host,
    CoHost,
    #[default]
    Listener,
}

/// Host if `host_user_id` is one of our ids, co-host if one of them is in `co_hosts`
/// (ids compared ignoring ASCII case: the APIs don't agree on it).
pub fn role(room: &Room, my_ids: &[&str]) -> Role {
    let mine = |id: &str| !id.is_empty() && my_ids.iter().any(|m| !m.is_empty() && m.eq_ignore_ascii_case(id));
    if mine(&room.host_user_id) {
        Role::Host
    } else if room.co_hosts.iter().any(|c| mine(c)) {
        Role::CoHost
    } else {
        Role::Listener
    }
}

/// Host and co-hosts lead playback (their player is the room's clock).
pub fn is_leader(role: Role) -> bool {
    matches!(role, Role::Host | Role::CoHost)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controls {
    pub transport: bool,
    pub edit_queue: bool,
    pub add: bool,
    pub play_now: bool,
    pub skip: bool,
    pub manage_people: bool,
    pub settings: bool,
    pub close: bool,
}

pub fn controls(role: Role, s: &RoomSettings) -> Controls {
    match role {
        Role::Host => Controls {
            transport: true,
            edit_queue: true,
            add: true,
            play_now: true,
            skip: true,
            manage_people: true,
            settings: true,
            close: true,
        },
        Role::CoHost => Controls { transport: true, edit_queue: true, add: true, play_now: true, skip: true, ..Default::default() },
        Role::Listener => Controls {
            add: s.listeners_add,
            play_now: s.listeners_control,
            skip: s.listeners_control,
            ..Default::default()
        },
    }
}

/// Decides when a leader sends `ReportPosition`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReportGate {
    last: Option<(u64, bool)>,
}

impl ReportGate {
    /// True (and remembered) on the first call, a play-state change, or a jump past 6 s.
    pub fn due(&mut self, pos_ms: u64, playing: bool) -> bool {
        let due = match self.last {
            None => true,
            Some((p, was)) => was != playing || p.abs_diff(pos_ms) > REPORT_JUMP_MS,
        };
        if due {
            self.last = Some((pos_ms, playing));
        }
        due
    }

    /// Make the next `due` true (after a local play/pause/seek).
    pub fn force(&mut self) {
        self.last = None;
    }
}

/// Song-end `AutoAdvance` with retries until the room changes song.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Advance {
    item: Option<String>,
    sent: u32,
    last_ms: u64,
}

impl Advance {
    /// The loaded `item` ended at `now_ms`: true means send now. A repeat for the same item
    /// while its run is active sends nothing.
    pub fn on_end(&mut self, item: &str, now_ms: u64) -> bool {
        if self.item.as_deref() == Some(item) {
            return false;
        }
        self.item = Some(item.to_owned());
        self.sent = 1;
        self.last_ms = now_ms;
        true
    }

    /// True when a resend is due.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        if self.item.is_none() || self.sent >= ADVANCE_MAX_SENDS {
            return false;
        }
        if now_ms.saturating_sub(self.last_ms) < ADVANCE_RETRY_MS {
            return false;
        }
        self.sent += 1;
        self.last_ms = now_ms;
        true
    }

    /// The room (re)loaded a song, possibly the same item (repeat One): the run is over.
    pub fn on_load(&mut self) {
        *self = Advance::default();
    }

    /// The last send never left (not connected): don't count it.
    pub fn send_failed(&mut self) {
        self.sent = self.sent.saturating_sub(1);
    }

    /// A sync arrived: a different item (or none) ends the run.
    pub fn on_sync(&mut self, item: Option<&str>) {
        if self.item.is_some() && self.item.as_deref() != item {
            *self = Advance::default();
        }
    }
}

pub fn in_queue(queue: &[RoomSong], song_id: &str) -> bool {
    !song_id.is_empty() && queue.iter().any(|s| s.song_id.eq_ignore_ascii_case(song_id))
}

pub fn next_repeat(m: RepeatMode) -> RepeatMode {
    match m {
        RepeatMode::Off => RepeatMode::All,
        RepeatMode::All => RepeatMode::One,
        RepeatMode::One => RepeatMode::Off,
    }
}

/// Items for a `SetPlaylist`, in order; songs without a server id are skipped.
pub fn queue_items(songs: &[Song]) -> Vec<QueueItem> {
    songs
        .iter()
        .filter_map(|s| QueueItem::from_song(s, 0))
        .enumerate()
        .map(|(i, mut item)| {
            item.order = i as u32;
            item
        })
        .collect()
}

/// Only a joined host is asked before leaving: leaving ends the room for everyone.
pub fn guard_needed(role: Role, joined: bool) -> bool {
    joined && role == Role::Host
}

/// Longest room name, in characters.
pub const ROOM_NAME_MAX: usize = 50;

pub fn room_name_ok(name: &str) -> bool {
    let n = name.trim().chars().count();
    n > 0 && n <= ROOM_NAME_MAX
}

/// Songs of several playlists in order, each song once (by server id); songs without an id
/// are dropped (the room addresses songs by id).
pub fn merge_playlists(lists: Vec<Vec<Song>>) -> Vec<Song> {
    let mut seen = std::collections::HashSet::new();
    lists
        .into_iter()
        .flatten()
        .filter(|s| s.server_id.as_ref().is_some_and(|id| !id.is_empty() && seen.insert(id.to_ascii_lowercase())))
        .collect()
}

/// `newOrder` for moving queue row `i` up and down (the site sends `order - 1` / `order + 1`);
/// None at the ends.
pub fn move_targets(queue: &[RoomSong], i: usize) -> (Option<i64>, Option<i64>) {
    let Some(item) = queue.get(i) else { return (None, None) };
    let order = i64::from(item.order);
    let up = (i > 0).then(|| order - 1);
    let down = (i + 1 < queue.len()).then(|| order + 1);
    (up, down)
}

/// The player bar's repeat index for a room repeat mode (0 off, 1 one, 2 all).
pub fn repeat_index(m: RepeatMode) -> i32 {
    match m {
        RepeatMode::Off => 0,
        RepeatMode::One => 1,
        RepeatMode::All => 2,
    }
}
