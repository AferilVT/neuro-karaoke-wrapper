//! The radio chat's message list, pending sends and line layout (no Slint types).
use nk_core::chat::{ChatEvent, ChatMessage, Identity, Run};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};

pub const MAX_MESSAGES: usize = 200;
pub const PENDING_TIMEOUT_SECS: u64 = 5;
/// While the reader is scrolled up, old rows are kept (so the view doesn't slide) up to this.
pub const HELD_MAX: usize = 400;

#[derive(Default)]
pub struct ChatLog {
    messages: VecDeque<ChatMessage>,
    hold: bool,
}

/// What `apply` did, so the UI model can follow without a full rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Reset,
    /// `added` new messages at the end, after dropping `dropped_front` from the start.
    Appended { dropped_front: usize, added: usize },
    Updated(usize),
    None,
}

impl ChatLog {
    pub fn apply(&mut self, e: &ChatEvent) -> Change {
        match e {
            // A reconnect while the reader is scrolled up: add only what's new, so the view
            // doesn't jump to the bottom.
            ChatEvent::History(v) if self.hold && !self.messages.is_empty() => {
                let known: HashSet<&str> = self.messages.iter().map(|m| m.id.as_str()).collect();
                let new: Vec<ChatMessage> = v.iter().filter(|m| !known.contains(m.id.as_str())).cloned().collect();
                let added = new.len();
                self.messages.extend(new);
                Change::Appended { dropped_front: self.trim(HELD_MAX), added }
            }
            ChatEvent::History(v) => {
                let skip = v.len().saturating_sub(MAX_MESSAGES);
                self.messages = v[skip..].iter().cloned().collect();
                Change::Reset
            }
            ChatEvent::Message(m) => {
                self.messages.push_back(m.clone());
                let cap = if self.hold { HELD_MAX } else { MAX_MESSAGES };
                Change::Appended { dropped_front: self.trim(cap), added: 1 }
            }
            ChatEvent::Deleted(id) => match self.messages.iter().position(|m| m.id == *id) {
                Some(i) => {
                    self.messages[i].is_deleted = true;
                    Change::Updated(i)
                }
                None => Change::None,
            },
            ChatEvent::Purged => {
                self.messages.clear();
                Change::Reset
            }
            _ => Change::None,
        }
    }

    /// Drops the oldest rows past `cap`; returns how many went.
    fn trim(&mut self, cap: usize) -> usize {
        let extra = self.messages.len().saturating_sub(cap);
        self.messages.drain(..extra);
        extra
    }

    pub fn messages(&self) -> &VecDeque<ChatMessage> {
        &self.messages
    }

    /// Hold old rows while the reader is scrolled up. Releasing trims back to the cap and
    /// returns how many rows went from the front.
    pub fn set_hold(&mut self, hold: bool) -> usize {
        self.hold = hold;
        if hold {
            return 0;
        }
        let extra = self.messages.len().saturating_sub(MAX_MESSAGES);
        self.messages.drain(..extra);
        extra
    }

    pub fn clear(&mut self) {
        self.messages = VecDeque::new();
    }
}

/// A line we sent and haven't seen come back yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub content: String,
    pub sent_at: u64,
    /// Our user id when signed in; `None` for a guest.
    pub user_id: Option<String>,
}

/// Our own message came back: the send went through.
pub fn confirm_pending(p: &mut Option<Pending>, incoming: &ChatMessage) -> bool {
    let ours = |p: &Pending| match &p.user_id {
        Some(id) => incoming.user_id == *id,
        None => incoming.is_guest,
    };
    if p.as_ref().is_some_and(|p| p.content == incoming.content && ours(p)) {
        *p = None;
        return true;
    }
    false
}

pub fn pending_failed(p: &Option<Pending>, now: u64) -> bool {
    p.as_ref().is_some_and(|p| now.saturating_sub(p.sent_at) >= PENDING_TIMEOUT_SECS)
}

/// "2026-11-25T12:04:59Z" (UTC) → local "HH:MM"; "" when it doesn't parse.
pub fn chat_time(timestamp: &str, offset_secs: i32) -> String {
    let b = timestamp.as_bytes();
    let digits = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = timestamp.get(r)?;
        s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten()
    };
    if b.len() < 16 || b[10] != b'T' || b[13] != b':' {
        return String::new();
    }
    let (Some(h), Some(m)) = (digits(11..13), digits(14..16)) else { return String::new() };
    if h > 23 || m > 59 {
        return String::new();
    }
    let mins = (h * 60 + m + offset_secs as i64 / 60).rem_euclid(24 * 60);
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

fn push(line: &mut Vec<Run>, run: Run) {
    if let (Run::Text(t), Some(Run::Text(last))) = (&run, line.last_mut()) {
        last.push_str(t);
        return;
    }
    line.push(run);
}

/// Greedy line breaking: words (with their trailing space) and emotes, left to right. A word
/// wider than a line gets a line of its own (the text wraps it there).
pub fn layout_runs(runs: &[Run], max_px: u32, char_px: u32, emote_px: u32) -> Vec<Vec<Run>> {
    let mut lines = Vec::new();
    let mut line: Vec<Run> = Vec::new();
    let mut width = 0u32;
    let mut place = |piece: Run, cost: u32, line: &mut Vec<Run>, width: &mut u32| {
        if !line.is_empty() && width.saturating_add(cost) > max_px {
            lines.push(std::mem::take(line));
            *width = 0;
        }
        *width = width.saturating_add(cost);
        push(line, piece);
    };
    for run in runs {
        match run {
            Run::Text(t) => {
                for word in t.split_inclusive(' ') {
                    let units: u32 = word.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum();
                    let cost = units.saturating_mul(char_px);
                    place(Run::Text(word.to_owned()), cost, &mut line, &mut width);
                }
            }
            Run::Emote(_) => place(run.clone(), emote_px + 2, &mut line, &mut width),
            Run::Sticker => place(Run::Sticker, 9 * char_px, &mut line, &mut width),
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Characters drawn about twice as wide as a Latin letter: CJK, kana, Hangul, full-width
/// forms and emoji.
fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD)
}

/// Bytes of animation frames (beyond each emote's first) still allowed. Shared by the decode
/// thread, which spends it, and the UI, which gives it back when an emote stops animating.
pub struct AnimBudget {
    total: usize,
    left: AtomicUsize,
}

impl AnimBudget {
    pub fn new(total: usize) -> Self {
        Self { total, left: AtomicUsize::new(total) }
    }

    pub fn left(&self) -> usize {
        self.left.load(Ordering::SeqCst)
    }

    pub fn spend(&self, bytes: usize) {
        let _ = self.left.try_update(Ordering::SeqCst, Ordering::SeqCst, |l| Some(l.saturating_sub(bytes)));
    }

    pub fn give_back(&self, bytes: usize) {
        let total = self.total;
        let _ = self.left.try_update(Ordering::SeqCst, Ordering::SeqCst, |l| Some(l.saturating_add(bytes).min(total)));
    }
}

/// 0 user, 1 admin, 2 Neuro bot, 3 Evil bot.
pub fn name_kind(m: &ChatMessage) -> i32 {
    if m.is_bot {
        let n = m.bot_name.as_deref().unwrap_or(&m.display_name).to_lowercase();
        if n.contains("evil") {
            return 3;
        }
        if n.contains("neuro") {
            return 2;
        }
    }
    if m.is_admin { 1 } else { 0 }
}

/// Who to chat as: the session's token, unless the chat server already refused that token.
pub fn chat_identity(token: Option<&str>, guest_id: &str, refused: Option<&str>) -> Identity {
    match token {
        Some(t) if refused != Some(t) => Identity::Token(t.to_owned()),
        _ => Identity::Guest(guest_id.to_owned()),
    }
}

/// Events carry their connection's generation; only the current one's count.
pub fn is_current(gen_of_event: u64, current: u64) -> bool {
    gen_of_event == current
}
