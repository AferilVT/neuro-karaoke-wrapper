//! The radio chat drawer (the site's radio chat): EN/JP/CN rooms, live messages with emotes,
//! the radio's now-playing, and sending (emotes as a guest, text when signed in). Everything
//! (socket, messages, emote frames, timers) lives only while the drawer is open, plus a short
//! grace after closing so flipping to the queue and back doesn't reconnect.
use crate::app::{post, with_app, App};
use crate::images::{to_slint, PINNED};
use crate::{ChatEmoteCell, ChatLine, ChatRow, ChatRun};
use nk_app::chat_state::{
    chat_identity, chat_time, confirm_pending, is_current, layout_runs, name_kind, pending_failed, AnimBudget, Change, ChatLog,
    Pending,
};
use nk_app::state::Session;
use nk_core::api::bandle;
use nk_core::chat::conn::{ConnConfig, ConnEvent, ConnStatus, Connection};
use nk_core::chat::emotes::{decode_emote, load_emote_list, EmoteFrames};
use nk_core::chat::{
    initials, is_guest_line, split_emotes, within_limit, ChatEvent, ChatMessage, Emote, EmoteSet, Identity, Lang, Run,
    CHAT_WS,
};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::{paths, NkError};
use slint::{Color, Image, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use nk_app::image_queue::JobQueue;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_secs(10);
/// Total decoded frames (beyond each emote's first) across animated emotes.
const ANIM_BUDGET: usize = 2 * 1024 * 1024;
/// Only emotes in the newest messages animate (a cheap stand-in for "on screen").
const ANIMATED_ROWS: usize = 30;
const PICKER_MAX: usize = 120;
const EMOTE_PX: u32 = 24;
// The message column: 380 panel - 32 padding - 12 row padding - 32 avatar - 10 gap.
const LINE_PX: u32 = 290;
const CHAR_PX: u32 = 8;
const FRAME_TICK: Duration = Duration::from_millis(33);

/// One emote's decoded frames; slot 0 is the empty image.
struct Slot {
    frames: Vec<(Image, u32)>,
    at: usize,
    due: Option<Instant>,
    url: String,
    /// Holds only its first frame (fetched for the picker, or trimmed when it stopped
    /// animating); fetched again with frames if it shows in a new message.
    still: bool,
}

/// Bytes of the frames after the first.
pub(crate) fn extra_frame_bytes(frames: &[(Image, u32)]) -> usize {
    frames.iter().skip(1).map(|(img, _)| { let s = img.size(); s.width as usize * s.height as usize * 4 }).sum()
}

#[derive(Default)]
pub struct ChatState {
    pub(crate) open: bool,
    /// Bumped per connection; events from an older one are dropped.
    gen: u64,
    /// Bumped per teardown; emote images for an older drawer are dropped.
    img_gen: u64,
    conn: Option<Connection>,
    identity: Option<Identity>,
    log: ChatLog,
    rows: Option<Rc<VecModel<ChatRow>>>,
    pub(crate) emotes: Option<Arc<EmoteSet>>,
    emotes_loading: bool,
    slots: Vec<Slot>,
    slot_of: HashMap<String, usize>,
    frames: Option<Rc<VecModel<Image>>>,
    /// The emote downloader's jobs: (slot, url, animate); `None` stops it.
    img_jobs: Option<Arc<JobQueue<Option<(usize, String, bool)>>>>,
    /// Shared with the downloader: spent on animation frames, given back when they're dropped.
    budget: Option<Arc<AnimBudget>>,
    /// Decoded small user/bot avatars keyed by resolved URL; cleared on teardown.
    avatars: HashMap<String, Image>,
    avatar_requested: HashSet<String>,
    /// A token the chat server refused; not tried again until the session's token changes.
    refused: Option<String>,
    active: HashSet<usize>,
    anim: Option<Timer>,
    tick: Option<Timer>,
    grace: Option<Timer>,
    pending: Option<Pending>,
    timed_out_until: u64,
    reply_to: Option<String>,
    at_bottom: bool,
    offset: i32,
    np_gen: u64,
    draft: String,
    picker: bool,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) fn avatar_color(key: &str) -> Color {
    const COLORS: [(u8, u8, u8); 6] = [(0x5C, 0x6B, 0xC0), (0x26, 0xA6, 0x9A), (0xEF, 0x6C, 0x00), (0xAB, 0x47, 0xBC), (0x42, 0x8B, 0xCA), (0xD8, 0x4C, 0x6F)];
    let h = key.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let (r, g, b) = COLORS[(h % COLORS.len() as u32) as usize];
    Color::from_rgb_u8(r, g, b)
}

pub(crate) fn short(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { s.chars().take(n).collect::<String>() + "…" }
}

/// Resolves a chat/listener avatar URL, handling relative site paths like `/img/gymbag.webp`.
pub(crate) fn resolve_avatar_url(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s == "null" {
        return None;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        Some(s.to_owned())
    } else if s.starts_with('/') {
        Some(format!("https://neurokaraoke.com{s}"))
    } else {
        None
    }
}

impl App {
    pub fn chat_toggle(&mut self) {
        if self.chat.open { self.chat_close() } else { self.chat_open() }
    }

    fn chat_open(&mut self) {
        if self.ui().is_some_and(|w| w.get_queue_open()) {
            self.queue_toggle();
        }
        self.chat.open = true;
        self.chat.grace = None;
        if self.chat.conn.is_none() {
            self.chat.offset = nk_app::platform::local_utc_offset_secs();
            self.chat.at_bottom = true;
            let rows = Rc::new(VecModel::<ChatRow>::default());
            let frames = Rc::new(VecModel::from(vec![Image::default()]));
            self.chat.slots = vec![Slot { frames: Vec::new(), at: 0, due: None, url: String::new(), still: false }];
            if let Some(w) = self.ui() {
                w.set_chat_rows(ModelRc::from(rows.clone()));
                w.set_chat_frames(ModelRc::from(frames.clone()));
                w.set_chat_lang(Lang::ALL.iter().position(|l| *l == self.chat_lang()).unwrap_or(0) as i32);
            }
            self.chat.rows = Some(rows);
            self.chat.frames = Some(frames);
            self.chat_connect();
            self.chat_load_emotes();
            self.chat.tick = Some(Timer::default());
            if let Some(t) = &self.chat.tick {
                t.start(TimerMode::Repeated, Duration::from_secs(1), || with_app(|a| a.chat_tick()));
            }
        }
        if let Some(w) = self.ui() {
            w.set_chat_open(true);
        }
        self.chat_scroll_bottom();
    }

    pub(crate) fn chat_close(&mut self) {
        if !self.chat.open {
            return;
        }
        self.chat.open = false;
        self.chat.picker = false;
        if let Some(w) = self.ui() {
            w.set_chat_open(false);
            w.set_chat_picker_open(false);
        }
        let t = Timer::default();
        t.start(TimerMode::SingleShot, GRACE, || {
            with_app(|a| {
                if !a.chat.open {
                    a.chat_teardown();
                }
            })
        });
        self.chat.grace = Some(t);
    }

    /// Frees everything the drawer held.
    fn chat_teardown(&mut self) {
        let img_gen = self.chat.img_gen + 1;
        let gen = self.chat.gen + 1;
        let np_gen = self.chat.np_gen + 1;
        if let Some(q) = &self.chat.img_jobs {
            q.retire_below(u64::MAX);
            q.push(None, u64::MAX);
        }
        let refused = self.chat.refused.take();
        self.chat = ChatState { img_gen, gen, np_gen, refused, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_chat_rows(ModelRc::default());
            w.set_chat_frames(ModelRc::default());
            w.set_chat_picker(ModelRc::default());
            w.set_chat_draft_runs(ModelRc::default());
            w.set_chat_draft(SharedString::new());
            w.set_chat_np_title(SharedString::new());
            w.set_chat_np_artist(SharedString::new());
            w.set_chat_np_next(SharedString::new());
            w.set_chat_np_art(Image::default());
            w.set_chat_status(SharedString::new());
            w.set_chat_notice(SharedString::new());
            w.set_chat_reply_name(SharedString::new());
            w.set_chat_new_below(false);
            w.set_chat_count(0);
        }
    }

    fn chat_lang(&self) -> Lang {
        Lang::from_code(&self.settings.chat_lang)
    }

    pub(crate) fn identity_for(&mut self, refused: Option<&str>) -> Identity {
        if self.settings.bandle_guest_id.is_empty() {
            self.settings.bandle_guest_id = bandle::new_guest_id();
            self.save_settings();
        }
        chat_identity(self.library.st.token(), &self.settings.bandle_guest_id, refused)
    }

    fn chat_who(&mut self) -> Identity {
        let refused = self.chat.refused.clone();
        self.identity_for(refused.as_deref())
    }

    fn chat_connect_as(&mut self, identity: Identity) {
        self.chat.gen += 1;
        self.chat.conn = None;
        self.chat.pending = None;
        let signed_in = matches!(identity, Identity::Token(_));
        let cfg = ConnConfig {
            base: CHAT_WS.to_owned(),
            lang: self.chat_lang(),
            identity: identity.clone(),
            gen: self.chat.gen,
            delay_unit_ms: 1000,
            ping_every_ms: 30_000,
            connect_timeout_ms: 10_000,
        };
        self.chat.identity = Some(identity);
        self.chat.conn = Some(Connection::start(cfg, |gen, e| post(move |a| a.on_chat_event(gen, e))));
        if let Some(w) = self.ui() {
            w.set_chat_signed_in(signed_in);
            w.set_chat_status("Connecting…".into());
        }
    }

    fn chat_connect(&mut self) {
        let who = self.chat_who();
        self.chat_connect_as(who);
    }

    /// Sign-in or sign-out while the drawer holds a connection: reconnect as the new identity.
    pub(crate) fn chat_identity_changed(&mut self) {
        if self.chat.conn.is_none() {
            return;
        }
        let who = self.chat_who();
        if self.chat.identity.as_ref() != Some(&who) {
            self.chat.draft.clear();
            if let Some(w) = self.ui() {
                w.set_chat_draft(SharedString::new());
                w.set_chat_draft_runs(ModelRc::default());
            }
            self.chat_connect_as(who);
        }
    }

    pub fn chat_pick_lang(&mut self, i: i32) {
        let Some(&lang) = Lang::ALL.get(i.max(0) as usize) else { return };
        if lang == self.chat_lang() {
            return;
        }
        self.settings.chat_lang = lang.code().to_owned();
        self.save_settings();
        self.chat.log.clear();
        self.chat.reply_to = None;
        if let Some(rows) = &self.chat.rows {
            rows.set_vec(Vec::new());
        }
        if let Some(w) = self.ui() {
            w.set_chat_lang(i);
            w.set_chat_reply_name(SharedString::new());
            w.set_chat_new_below(false);
        }
        self.chat.at_bottom = true;
        if self.chat.conn.is_some() {
            self.chat_connect();
        }
    }

    fn chat_load_emotes(&mut self) {
        if self.chat.emotes.is_some() || self.chat.emotes_loading {
            return;
        }
        self.chat.emotes_loading = true;
        let client = self.client.clone();
        let img_gen = self.chat.img_gen;
        std::thread::spawn(move || {
            let r = load_emote_list(&client, paths::chat_emotes_cache_file().as_deref(), now());
            post(move |a| a.on_chat_emotes(img_gen, r));
        });
    }

    fn on_chat_emotes(&mut self, img_gen: u64, r: Result<EmoteSet, NkError>) {
        if img_gen != self.chat.img_gen {
            return;
        }
        self.chat.emotes_loading = false;
        if let Ok(set) = r {
            self.chat.emotes = Some(Arc::new(set));
            self.chat_rebuild_rows();
            self.chat_render_draft();
        }
    }

    pub(crate) fn on_chat_event(&mut self, gen: u64, e: ConnEvent) {
        if !is_current(gen, self.chat.gen) || self.chat.conn.is_none() {
            return;
        }
        match e {
            ConnEvent::Status(s) => {
                let text = match s {
                    ConnStatus::Connecting => "Connecting…",
                    ConnStatus::Connected => "",
                    ConnStatus::Reconnecting { attempt } if attempt >= 3 => "Chat is unavailable right now",
                    ConnStatus::Reconnecting { .. } => "Reconnecting…",
                    ConnStatus::AuthRefused => {
                        if let Some(Identity::Token(t)) = &self.chat.identity {
                            self.chat.refused = Some(t.clone());
                        }
                        let guest = self.chat_who();
                        self.chat_connect_as(guest);
                        self.chat_notice("Signed out of chat");
                        return;
                    }
                };
                if let Some(w) = self.ui() {
                    w.set_chat_status(text.into());
                }
            }
            ConnEvent::Event(ev) => self.on_chat_message_event(ev),
        }
    }

    fn on_chat_message_event(&mut self, ev: ChatEvent) {
        match &ev {
            ChatEvent::NowPlaying(np) => {
                if let Some(w) = self.ui() {
                    w.set_chat_np_title(np.title.as_str().into());
                    w.set_chat_np_artist(np.artist.as_str().into());
                    w.set_chat_np_next(np.next_title.clone().unwrap_or_default().into());
                    w.set_chat_np_art(Image::default());
                }
                self.chat.np_gen += 1;
                if let Some(url) = &np.art {
                    let gen = self.chat.np_gen;
                    let width = ThumbSize::List.decode_width(self.scale);
                    self.loader.request(url.clone(), width, PINNED, move |rgba| {
                        post(move |a| {
                            if a.chat.np_gen == gen && a.chat.conn.is_some() {
                                if let Some(w) = a.ui() {
                                    w.set_chat_np_art(to_slint(&rgba));
                                }
                            }
                        })
                    });
                }
                return;
            }
            ChatEvent::UserCount(n) => {
                if let Some(w) = self.ui() {
                    w.set_chat_count(*n as i32);
                }
                return;
            }
            ChatEvent::TimedOut { user_id, remaining_secs } => {
                let mine = match &self.library.st.session {
                    Session::SignedIn { claims, .. } => claims.user_id == *user_id,
                    _ => false,
                };
                if mine {
                    self.chat.timed_out_until = now() + remaining_secs.unwrap_or(300);
                    self.chat_notice("You are timed out");
                }
                return;
            }
            ChatEvent::Message(m) => {
                if confirm_pending(&mut self.chat.pending, m) {
                    self.chat_notice("");
                }
            }
            _ => {}
        }
        let change = self.chat.log.apply(&ev);
        match change {
            Change::Reset => self.chat_rebuild_rows(),
            Change::Appended { dropped_front, added } => {
                let msgs = self.chat.log.messages();
                let new: Vec<ChatMessage> = msgs.iter().skip(msgs.len().saturating_sub(added)).cloned().collect();
                let new_rows: Vec<ChatRow> = new.iter().map(|m| self.chat_row(m)).collect();
                if let Some(rows) = self.chat.rows.clone() {
                    for _ in 0..dropped_front.min(rows.row_count()) {
                        rows.remove(0);
                    }
                    for row in new_rows {
                        rows.push(row);
                    }
                }
                self.chat_refresh_active();
                self.chat_after_new_rows();
            }
            Change::Updated(i) => {
                let Some(m) = self.chat.log.messages().get(i).cloned() else { return };
                let row = self.chat_row(&m);
                if let Some(rows) = &self.chat.rows {
                    if i < rows.row_count() {
                        rows.set_row_data(i, row);
                    }
                }
            }
            Change::None => {}
        }
    }

    fn chat_rebuild_rows(&mut self) {
        let msgs: Vec<ChatMessage> = self.chat.log.messages().iter().cloned().collect();
        let rows: Vec<ChatRow> = msgs.iter().map(|m| self.chat_row(m)).collect();
        if let Some(model) = &self.chat.rows {
            model.set_vec(rows);
        }
        self.chat_refresh_active();
        self.chat.at_bottom = true;
        if let Some(w) = self.ui() {
            w.set_chat_new_below(false);
        }
        self.chat_scroll_bottom();
    }

    fn chat_after_new_rows(&mut self) {
        if self.chat.at_bottom {
            self.chat_scroll_bottom();
        } else if let Some(w) = self.ui() {
            w.set_chat_new_below(true);
        }
    }

    /// Scrolls after the list has laid out the new rows (twice: row heights settle late).
    fn chat_scroll_bottom(&self) {
        for ms in [30, 250] {
            Timer::single_shot(Duration::from_millis(ms), || {
                with_app(|a| {
                    if a.chat.open && a.chat.at_bottom {
                        if let Some(w) = a.ui() {
                            w.set_chat_scroll_tick(w.get_chat_scroll_tick().wrapping_add(1));
                        }
                    }
                })
            });
        }
    }

    pub fn chat_scrolled(&mut self, at_bottom: bool) {
        self.chat.at_bottom = at_bottom;
        self.chat_hold(!at_bottom);
        if at_bottom {
            if let Some(w) = self.ui() {
                w.set_chat_new_below(false);
            }
        }
    }

    /// Scrolled up: keep old rows so the view doesn't slide; back at the bottom: trim them.
    fn chat_hold(&mut self, hold: bool) {
        let dropped = self.chat.log.set_hold(hold);
        if let Some(rows) = &self.chat.rows {
            for _ in 0..dropped.min(rows.row_count()) {
                rows.remove(0);
            }
        }
    }

    pub fn chat_jump_bottom(&mut self) {
        self.chat.at_bottom = true;
        self.chat_hold(false);
        if let Some(w) = self.ui() {
            w.set_chat_new_below(false);
        }
        self.chat_scroll_bottom();
    }

    fn emote_set(&self) -> Arc<EmoteSet> {
        self.chat.emotes.clone().unwrap_or_default()
    }

    fn chat_runs(&mut self, runs: &[Run]) -> Vec<ChatRun> {
        runs.iter()
            .map(|r| match r {
                Run::Text(t) => ChatRun { emote: false, text: t.as_str().into(), slot: 0 },
                Run::Emote(e) => ChatRun { emote: true, text: SharedString::new(), slot: self.chat_slot(e, true) as i32 },
                Run::Sticker => ChatRun { emote: false, text: "[sticker]".into(), slot: 0 },
            })
            .collect()
    }

    fn chat_row(&mut self, m: &ChatMessage) -> ChatRow {
        let set = self.emote_set();
        let lines: Vec<ChatLine> = if m.is_deleted {
            Vec::new()
        } else {
            let runs = split_emotes(&m.content, &set);
            layout_runs(&runs, LINE_PX, CHAR_PX, EMOTE_PX)
                .iter()
                .map(|l| ChatLine { runs: ModelRc::new(VecModel::from(self.chat_runs(l))) })
                .collect()
        };
        let name = if !m.display_name.trim().is_empty() {
            m.display_name.clone()
        } else {
            m.bot_name.clone().unwrap_or_else(|| "Guest".to_owned())
        };
        let key = if m.user_id.is_empty() { &name } else { &m.user_id };
        let (reply_name, reply_text) = match &m.reply_to {
            Some(r) => (r.display_name.clone(), short(&r.content, 60)),
            None => (String::new(), String::new()),
        };
        let avatar = self.chat_avatar(&m.avatar_url);
        ChatRow {
            id: m.id.as_str().into(),
            avatar,
            initials: initials(&name).into(),
            color: avatar_color(key),
            name: name.as_str().into(),
            kind: name_kind(m),
            level: m.user_level.min(i32::MAX as u32) as i32,
            time: chat_time(&m.timestamp, self.chat.offset).into(),
            deleted: m.is_deleted,
            system: m.is_system,
            system_text: if m.is_system { m.content.as_str().into() } else { SharedString::new() },
            reply_name: reply_name.into(),
            reply_text: reply_text.into(),
            lines: ModelRc::new(VecModel::from(lines)),
        }
    }

    fn chat_avatar(&mut self, raw: &str) -> Image {
        let Some(url) = resolve_avatar_url(raw) else { return Image::default() };
        if let Some(img) = self.chat.avatars.get(&url) {
            return img.clone();
        }
        if self.chat.avatar_requested.insert(url.clone()) {
            let gen = self.chat.img_gen;
            let px = ((32.0 * self.scale.max(1.0)).round() as u32).max(32);
            let key = url.clone();
            self.loader.request(url, px, PINNED, move |rgba| post(move |a| a.on_chat_avatar(gen, key, rgba)));
        }
        Image::default()
    }

    fn on_chat_avatar(&mut self, gen: u64, url: String, rgba: Rgba) {
        if gen != self.chat.img_gen {
            return;
        }
        let img = to_slint(&rgba);
        self.chat.avatars.insert(url.clone(), img.clone());
        let Some(rows) = &self.chat.rows else { return };
        for (i, m) in self.chat.log.messages().iter().enumerate() {
            if i >= rows.row_count() {
                break;
            }
            if resolve_avatar_url(&m.avatar_url).as_deref() == Some(url.as_str()) {
                if let Some(mut row) = rows.row_data(i) {
                    row.avatar = img.clone();
                    rows.set_row_data(i, row);
                }
            }
        }
    }

    /// The frame slot for an emote, fetching it the first time.
    fn chat_slot(&mut self, e: &Emote, animate: bool) -> usize {
        if let Some(&s) = self.chat.slot_of.get(&e.id) {
            return s;
        }
        let Some(frames) = &self.chat.frames else { return 0 };
        let slot = self.chat.slots.len();
        self.chat.slots.push(Slot { frames: Vec::new(), at: 0, due: None, url: e.url.clone(), still: !animate });
        frames.push(Image::default());
        self.chat.slot_of.insert(e.id.clone(), slot);
        if self.chat.img_jobs.is_none() {
            let budget = Arc::new(AnimBudget::new(ANIM_BUDGET));
            self.chat.img_jobs = Some(self.chat_image_worker(budget.clone()));
            self.chat.budget = Some(budget);
        }
        if let Some(q) = &self.chat.img_jobs {
            q.push(Some((slot, e.url.clone(), animate)), 0);
        }
        slot
    }

    /// One thread fetching and decoding emotes in order; it ends when the drawer is torn down.
    fn chat_image_worker(&self, budget: Arc<AnimBudget>) -> Arc<JobQueue<Option<(usize, String, bool)>>> {
        let jobs: Arc<JobQueue<Option<(usize, String, bool)>>> = Arc::new(JobQueue::new());
        let rx = jobs.clone();
        let gen = self.chat.img_gen;
        let client = self.client.clone();
        let height = ((EMOTE_PX as f32) * self.scale.max(1.0)).round() as u32;
        let _ = std::thread::Builder::new().name("nk-chat-img".into()).spawn(move || {
            // Teardown drops the queued jobs and pushes `None`, so this ends at once.
            while let Some((slot, url, animate)) = rx.pop_blocking() {
                let left = if animate { budget.left() } else { 0 };
                let Ok(frames) = client.get_bytes(&url).and_then(|b| decode_emote(&b, height, left)) else { continue };
                let first = frames.frames.first().map_or(0, |f| f.0.pixels.len());
                let extra = frames.bytes().saturating_sub(first);
                budget.spend(extra);
                post(move |a| a.on_chat_emote(gen, slot, frames));
            }
        });
        jobs
    }

    fn on_chat_emote(&mut self, gen: u64, slot: usize, f: EmoteFrames) {
        if gen != self.chat.img_gen {
            return;
        }
        let (Some(frames), Some(s)) = (self.chat.frames.clone(), self.chat.slots.get_mut(slot)) else { return };
        s.frames = f.frames.iter().map(|(img, d)| (to_slint(img), *d)).collect();
        s.at = 0;
        // Scrolled out of the animated rows while it was downloading: keep one frame.
        if s.frames.len() > 1 && !self.chat.active.contains(&slot) {
            if let Some(b) = &self.chat.budget {
                b.give_back(extra_frame_bytes(&s.frames));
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
        self.chat_ensure_anim();
    }

    /// Which slots animate: the emotes in the newest messages.
    fn chat_refresh_active(&mut self) {
        let set = self.emote_set();
        let msgs = self.chat.log.messages();
        let mut active = HashSet::new();
        for m in msgs.iter().rev().take(ANIMATED_ROWS).filter(|m| !m.is_deleted) {
            for r in split_emotes(&m.content, &set) {
                if let Run::Emote(e) = r {
                    if let Some(&s) = self.chat.slot_of.get(&e.id) {
                        active.insert(s);
                    }
                }
            }
        }
        // Emotes that stopped animating keep one frame and give the rest back to the budget;
        // ones animating again (or first used in a message after the picker) are fetched anew.
        let frames = self.chat.frames.clone();
        for &i in self.chat.active.difference(&active) {
            let Some(s) = self.chat.slots.get_mut(i) else { continue };
            if s.frames.len() > 1 {
                if let Some(b) = &self.chat.budget {
                    b.give_back(extra_frame_bytes(&s.frames));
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
        for &i in active.difference(&self.chat.active) {
            let Some(s) = self.chat.slots.get_mut(i) else { continue };
            if s.still {
                s.still = false;
                if let Some(q) = &self.chat.img_jobs {
                    q.push(Some((i, s.url.clone(), true)), 0);
                }
            }
        }
        self.chat.active = active;
        self.chat_ensure_anim();
    }

    fn chat_ensure_anim(&mut self) {
        let any = self.chat.open && self.chat.active.iter().any(|&s| self.chat.slots.get(s).is_some_and(|s| s.frames.len() > 1));
        match (any, self.chat.anim.is_some()) {
            (true, false) => {
                let t = Timer::default();
                t.start(TimerMode::Repeated, FRAME_TICK, || with_app(|a| a.chat_animate()));
                self.chat.anim = Some(t);
            }
            (false, true) => self.chat.anim = None,
            _ => {}
        }
    }

    fn chat_animate(&mut self) {
        let Some(frames) = self.chat.frames.clone() else { return };
        if !self.chat.open {
            self.chat.anim = None;
            return;
        }
        let now = Instant::now();
        let mut any = false;
        for &i in &self.chat.active {
            let Some(s) = self.chat.slots.get_mut(i) else { continue };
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
            self.chat.anim = None;
        }
    }

    fn chat_notice(&self, text: &str) {
        if let Some(w) = self.ui() {
            w.set_chat_notice(text.into());
        }
    }

    fn chat_tick(&mut self) {
        let now = now();
        if pending_failed(&self.chat.pending, now) {
            self.chat.pending = None;
            self.chat_notice("Not sent");
        }
        if self.chat.timed_out_until != 0 && now >= self.chat.timed_out_until {
            self.chat.timed_out_until = 0;
            self.chat_notice("");
        }
    }

    pub fn chat_reply(&mut self, id: &str) {
        let Some(m) = self.chat.log.messages().iter().find(|m| m.id == id) else { return };
        let name = if m.display_name.is_empty() { "Guest".to_owned() } else { m.display_name.clone() };
        self.chat.reply_to = Some(id.to_owned());
        if let Some(w) = self.ui() {
            w.set_chat_reply_name(name.into());
        }
    }

    pub fn chat_cancel_reply(&mut self) {
        self.chat.reply_to = None;
        if let Some(w) = self.ui() {
            w.set_chat_reply_name(SharedString::new());
        }
    }

    fn signed_in(&self) -> bool {
        matches!(self.chat.identity, Some(Identity::Token(_)))
    }

    /// The signed-in user's id (from the token's claims), to recognise our own echo.
    pub(crate) fn own_user_id(&self) -> Option<String> {
        match &self.library.st.session {
            Session::SignedIn { claims, .. } => Some(claims.user_id.clone()),
            _ => None,
        }
    }

    fn chat_render_draft(&mut self) {
        if self.signed_in() {
            return;
        }
        let runs = split_emotes(&self.chat.draft, &self.emote_set());
        let runs: Vec<Run> = runs.into_iter().filter(|r| !matches!(r, Run::Text(t) if t.trim().is_empty())).collect();
        let runs = self.chat_runs(&runs);
        if let Some(w) = self.ui() {
            w.set_chat_draft_runs(ModelRc::new(VecModel::from(runs)));
        }
    }

    pub fn chat_pick_emote(&mut self, name: &str) {
        if self.signed_in() {
            let Some(w) = self.ui() else { return };
            let mut d = w.get_chat_draft().to_string();
            if !d.is_empty() && !d.ends_with(' ') {
                d.push(' ');
            }
            d.push_str(&format!(":{name}: "));
            w.set_chat_draft(d.into());
        } else {
            let next = format!("{}:{name}: ", self.chat.draft);
            if within_limit(next.trim_end()) {
                self.chat.draft = next;
            }
            self.chat_render_draft();
        }
    }

    pub fn chat_backspace_emote(&mut self) {
        let d = self.chat.draft.trim_end();
        self.chat.draft = match d.rfind(' ') {
            Some(i) => d[..=i].to_owned(),
            None => String::new(),
        };
        self.chat_render_draft();
    }

    pub fn chat_send(&mut self) {
        let content = if self.signed_in() {
            self.ui().map(|w| w.get_chat_draft().to_string()).unwrap_or_default()
        } else {
            self.chat.draft.clone()
        };
        let content = content.trim().to_owned();
        if content.is_empty() {
            return;
        }
        if self.chat.timed_out_until > now() {
            self.chat_notice("You are timed out");
            return;
        }
        if !within_limit(&content) {
            self.chat_notice("Messages can be up to 300 characters");
            return;
        }
        if !self.signed_in() && !is_guest_line(&content, &self.emote_set()) {
            self.chat_notice("Guests can send emotes only");
            return;
        }
        let Some(conn) = &self.chat.conn else { return };
        match conn.send(&content, self.chat.reply_to.as_deref()) {
            Ok(()) => {
                self.chat.pending = Some(Pending { content, sent_at: now(), user_id: self.own_user_id() });
                self.chat.draft.clear();
                self.chat_notice("");
                self.chat_cancel_reply();
                if let Some(w) = self.ui() {
                    w.set_chat_draft(SharedString::new());
                    w.set_chat_draft_runs(ModelRc::default());
                }
                self.chat_jump_bottom();
            }
            Err(_) => self.chat_notice("Not connected"),
        }
    }

    pub fn chat_toggle_picker(&mut self) {
        self.chat.picker = !self.chat.picker;
        if let Some(w) = self.ui() {
            w.set_chat_picker_open(self.chat.picker);
        }
        if self.chat.picker {
            self.chat_picker_search("");
        } else if let Some(w) = self.ui() {
            w.set_chat_picker(ModelRc::default());
        }
    }

    pub fn chat_picker_search(&mut self, q: &str) {
        let set = self.emote_set();
        let hits: Vec<Emote> = set.search(q, PICKER_MAX).into_iter().cloned().collect();
        let cells: Vec<ChatEmoteCell> =
            hits.iter().map(|e| ChatEmoteCell { name: e.name.as_str().into(), slot: self.chat_slot(e, false) as i32 }).collect();
        if let Some(w) = self.ui() {
            w.set_chat_picker(ModelRc::new(VecModel::from(cells)));
        }
    }
}
