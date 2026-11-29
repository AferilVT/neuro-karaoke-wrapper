//! The radio chat (`radio-chat.neurokaraoke.com`): wire types, parsing and emote text.
//! Pure: no network here. The socket lives in `conn`.
pub mod conn;
pub mod emotes;

use serde_json::{json, Value};
use std::collections::HashMap;

pub const CHAT_WS: &str = "wss://radio-chat.neurokaraoke.com/ws";
pub const EMOTES_URL: &str = "https://api.neurokaraoke.com/api/chat/emotes";
pub const MAX_CHARS: usize = 300;
pub const PING_FRAME: &str = r#"{"type":"Ping"}"#;
const GUEST_AVATAR: &str = "%2Fimg%2Fgymbag.webp";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Ja,
    Zh,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::Ja, Lang::Zh];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
            Lang::Zh => "zh",
        }
    }

    /// Unknown codes fall back to English.
    pub fn from_code(s: &str) -> Lang {
        match s.trim() {
            "ja" => Lang::Ja,
            "zh" => Lang::Zh,
            _ => Lang::En,
        }
    }

    /// The tab label, as on the site.
    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Ja => "JP",
            Lang::Zh => "CN",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum Identity {
    Guest(String),
    Token(String),
}

impl std::fmt::Debug for Identity {
    // Never print the token.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Identity::Guest(id) => f.debug_tuple("Guest").field(id).finish(),
            Identity::Token(_) => f.write_str("Token(..)"),
        }
    }
}

fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn ws_url(base: &str, lang: Lang, id: &Identity) -> String {
    let who = match id {
        Identity::Guest(g) => format!("guestId={}", percent(g)),
        Identity::Token(t) => format!("token={}", percent(t)),
    };
    format!("{base}?lang={}&level=0&{who}&avatarUrl={GUEST_AVATAR}", lang.code())
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct ReplyTo {
    pub id: String,
    pub display_name: String,
    pub content: String,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct ChatMessage {
    pub id: String,
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: String,
    pub user_level: u32,
    pub is_admin: bool,
    pub is_guest: bool,
    pub is_bot: bool,
    pub bot_name: Option<String>,
    pub content: String,
    pub timestamp: String,
    pub is_deleted: bool,
    pub is_system: bool,
    pub reply_to: Option<ReplyTo>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub art: Option<String>,
    pub next_title: Option<String>,
    pub next_artist: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ChatEvent {
    History(Vec<ChatMessage>),
    Message(ChatMessage),
    Deleted(String),
    Purged,
    NowPlaying(NowPlaying),
    UserCount(u32),
    TimedOut { user_id: String, remaining_secs: Option<u64> },
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn opt(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned)
}

fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

pub(crate) fn parse_message(v: &Value) -> Option<ChatMessage> {
    if !v.is_object() {
        return None;
    }
    let reply_to = opt(v, "replyToId").map(|id| ReplyTo { id, display_name: s(v, "replyToDisplayName"), content: s(v, "replyToContent") });
    Some(ChatMessage {
        id: s(v, "id"),
        user_id: s(v, "userId"),
        display_name: s(v, "displayName"),
        avatar_url: s(v, "avatarUrl"),
        user_level: v.get("userLevel").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32,
        is_admin: b(v, "isAdmin"),
        is_guest: b(v, "isGuest"),
        is_bot: b(v, "isBot"),
        bot_name: opt(v, "botName"),
        content: s(v, "content"),
        timestamp: s(v, "timestamp"),
        is_deleted: b(v, "isDeleted"),
        is_system: b(v, "isSystem"),
        reply_to,
    })
}

fn count(v: &Value) -> Option<u32> {
    v.as_u64().or_else(|| v.get("count").and_then(Value::as_u64)).map(|n| n.min(u32::MAX as u64) as u32)
}

/// One incoming frame. `None` for pongs, types this app ignores, and anything malformed.
pub fn parse_event(text: &str) -> Option<ChatEvent> {
    let v: Value = serde_json::from_str(text).ok()?;
    let p = v.get("payload").unwrap_or(&Value::Null);
    match v.get("type")?.as_str()? {
        "ReceiveMessageHistory" => Some(ChatEvent::History(p.get("messages")?.as_array()?.iter().filter_map(parse_message).collect())),
        "ReceiveMessage" => parse_message(p).map(ChatEvent::Message),
        "MessageDeleted" => {
            let id = p.as_str().map(str::to_owned).or_else(|| opt(p, "id")).or_else(|| opt(p, "messageId"))?;
            Some(ChatEvent::Deleted(id))
        }
        "MessagesPurged" => Some(ChatEvent::Purged),
        "NowPlayingChanged" => {
            let now = p.get("nowPlaying")?;
            let next = p.get("playingNext").filter(|n| n.is_object());
            Some(ChatEvent::NowPlaying(NowPlaying {
                title: s(now, "title"),
                artist: s(now, "artist"),
                art: opt(now, "art"),
                next_title: next.and_then(|n| opt(n, "title")),
                next_artist: next.and_then(|n| opt(n, "artist")),
            }))
        }
        "UserCount" | "UserCountUpdated" => count(p).map(ChatEvent::UserCount),
        "UserTimedOut" => Some(ChatEvent::TimedOut {
            user_id: s(p, "userId"),
            remaining_secs: p.get("remainingSeconds").and_then(Value::as_u64),
        }),
        _ => None,
    }
}

pub fn send_frame(content: &str, reply_to: Option<&str>) -> String {
    json!({"type": "SendMessage", "payload": {"content": content, "replyToId": reply_to}}).to_string()
}

#[derive(Clone, PartialEq, Debug)]
pub struct Emote {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(Default, Clone, Debug)]
pub struct EmoteSet {
    list: Vec<Emote>,
    by_name: HashMap<String, usize>,
}

impl EmoteSet {
    /// The `/api/chat/emotes` array. Entries without an id or name are skipped; the first of
    /// two with the same name wins.
    pub fn parse(json: &Value) -> EmoteSet {
        let mut set = EmoteSet::default();
        for e in json.as_array().into_iter().flatten() {
            let (Some(id), Some(name)) = (opt(e, "id"), opt(e, "name")) else { continue };
            if set.by_name.contains_key(&name) {
                continue;
            }
            let url = opt(e, "url").unwrap_or_else(|| format!("https://images.neurokaraoke.com/emote/{id}/1x.webp"));
            set.by_name.insert(name.clone(), set.list.len());
            set.list.push(Emote { id, name, url });
        }
        set
    }

    pub fn get(&self, name: &str) -> Option<&Emote> {
        self.by_name.get(name).map(|&i| &self.list[i])
    }

    pub fn all(&self) -> &[Emote] {
        &self.list
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Case-insensitive substring match, in list order.
    pub fn search(&self, q: &str, limit: usize) -> Vec<&Emote> {
        let q = q.trim().to_lowercase();
        self.list.iter().filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q)).take(limit).collect()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Run {
    Text(String),
    Emote(Emote),
    Sticker,
}

fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'~' | b'-')
}

/// The length of a `:name:` / `:sticker:id:` token starting at `i` (on a ':'), and what it is.
fn token_at(text: &str, i: usize, set: &EmoteSet) -> Option<(usize, Run)> {
    let bytes = text.as_bytes();
    let rest = &text[i..];
    if let Some(after) = rest.strip_prefix(":sticker:") {
        let n = after.bytes().take_while(|&c| c.is_ascii_alphanumeric() || c == b'-').count();
        if n > 0 && after.as_bytes().get(n) == Some(&b':') {
            return Some((":sticker:".len() + n + 1, Run::Sticker));
        }
    }
    let n = bytes[i + 1..].iter().take_while(|&&c| name_char(c)).count();
    if n == 0 || bytes.get(i + 1 + n) != Some(&b':') {
        return None;
    }
    let e = set.get(&text[i + 1..i + 1 + n])?;
    Some((n + 2, Run::Emote(e.clone())))
}

/// Text and emote runs. A `:name:` that isn't a known emote stays as text.
pub fn split_emotes(text: &str, set: &EmoteSet) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < text.len() {
        if text.as_bytes()[i] == b':' {
            if let Some((len, run)) = token_at(text, i, set) {
                if !plain.is_empty() {
                    runs.push(Run::Text(std::mem::take(&mut plain)));
                }
                runs.push(run);
                i += len;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        plain.push(ch);
        i += ch.len_utf8();
    }
    if !plain.is_empty() {
        runs.push(Run::Text(plain));
    }
    runs
}

/// What a guest may send: one or more known emotes and whitespace, nothing else.
pub fn is_guest_line(text: &str, set: &EmoteSet) -> bool {
    let runs = split_emotes(text, set);
    runs.iter().any(|r| matches!(r, Run::Emote(_)))
        && runs.iter().all(|r| match r {
            Run::Emote(_) => true,
            Run::Text(t) => t.trim().is_empty(),
            Run::Sticker => false,
        })
}

pub fn within_limit(text: &str) -> bool {
    text.chars().count() <= MAX_CHARS
}

/// Up to two initials for an avatar circle; "?" for a blank name.
pub fn initials(name: &str) -> String {
    let out: String = name.split_whitespace().take(2).filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect();
    if out.is_empty() { "?".to_owned() } else { out }
}
