//! Radio chat and room chat on the shared `nk_logic::chat_state`: who we chat as, sends that
//! didn't come back ("Not sent"), the 300-character limit, guest emote-only lines, time-outs and
//! the connection states the Slint app shows.
use crate::app::NeuroApp;
use crate::phase2_state::{ActiveInput, P2Msg};
use nk_core::chat::conn::{ConnConfig, ConnEvent, ConnStatus, Connection};
use nk_core::chat::{is_guest_line, within_limit, ChatEvent, Identity, Lang, CHAT_WS};
use nk_core::listen::ListenEvent;
use nk_logic::chat_state::{chat_identity, confirm_pending, is_current, pending_failed, Pending};

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The status line under the language tabs ("" once connected).
pub fn status_text(s: &ConnStatus) -> &'static str {
    match s {
        ConnStatus::Connecting => "Connecting…",
        ConnStatus::Connected => "",
        ConnStatus::Reconnecting { attempt } if *attempt >= 3 => "Chat is unavailable right now",
        ConnStatus::Reconnecting { .. } => "Reconnecting…",
        ConnStatus::AuthRefused => "",
    }
}

/// Why a line can't be sent, checked before it goes out.
pub fn send_refusal(text: &str, signed_in: bool, guest_ok: impl FnOnce(&str) -> bool) -> Option<&'static str> {
    if !within_limit(text) {
        Some("Messages can be up to 300 characters")
    } else if !signed_in && !guest_ok(text) {
        Some("Guests can send emotes only")
    } else {
        None
    }
}

/// A room chat event as the radio chat's, so both use the same log.
fn room_chat_event(ev: ListenEvent) -> Option<ChatEvent> {
    Some(match ev {
        ListenEvent::ChatHistory(v) => ChatEvent::History(v),
        ListenEvent::ChatMessage(m) => ChatEvent::Message(m),
        ListenEvent::MessageDeleted(id) => ChatEvent::Deleted(id),
        ListenEvent::MessagesPurged => ChatEvent::Purged,
        _ => return None,
    })
}

impl NeuroApp {
    fn own_user_id(&self) -> Option<String> {
        self.p2.claims().map(|c| c.user_id.clone())
    }

    fn chat_who(&self) -> Identity {
        let token = self.p2.token();
        chat_identity(token.as_deref(), &self.p2.guest_id, self.p2.chat_refused.as_deref())
    }

    /// Whether the radio chat connection is signed in (not only the app).
    pub fn chat_signed_in(&self) -> bool {
        matches!(self.p2.chat_identity, Some(Identity::Token(_)))
    }

    pub fn chat_toggle(&mut self) {
        self.p2.chat_open = !self.p2.chat_open;
        if self.p2.chat_open {
            self.queue_open = false;
            if self.p2.chat_conn.is_none() {
                self.p2.chat_lang = Lang::from_code(&self.settings.chat_lang);
                self.chat_connect();
            }
        } else {
            self.p2.chat_picker_open = false;
        }
    }

    pub fn chat_set_lang(&mut self, lang: Lang) {
        if self.p2.chat_lang == lang && self.p2.chat_conn.is_some() {
            return;
        }
        self.p2.chat_lang = lang;
        self.settings.chat_lang = lang.code().to_owned();
        self.save_settings();
        self.p2.chat_reply_to = None;
        self.chat_connect();
    }

    pub fn chat_connect(&mut self) {
        let who = self.chat_who();
        self.chat_connect_as(who);
    }

    fn chat_connect_as(&mut self, identity: Identity) {
        self.load_chat_emotes();
        if let Some(old) = self.p2.chat_conn.take() {
            old.close();
        }
        self.p2.chat_gen += 1;
        let gen = self.p2.chat_gen;
        self.p2.chat_log.clear();
        self.p2.chat_pending = None;
        self.p2.chat_status = "Connecting…".into();
        let cfg = ConnConfig {
            base: CHAT_WS.to_owned(),
            lang: self.p2.chat_lang,
            identity: identity.clone(),
            gen,
            delay_unit_ms: 1000,
            ping_every_ms: 30_000,
            connect_timeout_ms: 10_000,
        };
        self.p2.chat_identity = Some(identity);
        let tx = self.p2.tx.clone();
        self.p2.chat_conn = Some(Connection::start(cfg, move |g, ev| {
            let _ = tx.send(P2Msg::Chat { gen: g, ev });
        }));
    }

    /// Sign-in or sign-out: an open chat reconnects as the new identity.
    pub fn chat_identity_changed(&mut self) {
        if self.p2.chat_conn.is_none() {
            return;
        }
        let who = self.chat_who();
        if self.p2.chat_identity.as_ref() != Some(&who) {
            self.p2.chat_draft.clear();
            self.p2.chat_reply_to = None;
            self.chat_connect_as(who);
        }
    }

    pub fn on_chat_event(&mut self, gen: u64, ev: ConnEvent) {
        if !is_current(gen, self.p2.chat_gen) || self.p2.chat_conn.is_none() {
            return;
        }
        let ev = match ev {
            ConnEvent::Status(ConnStatus::AuthRefused) => {
                if let Some(Identity::Token(t)) = &self.p2.chat_identity {
                    self.p2.chat_refused = Some(t.clone());
                }
                let guest = self.chat_who();
                self.chat_connect_as(guest);
                self.p2.chat_notice = Some("Signed out of chat".into());
                return;
            }
            ConnEvent::Status(s) => {
                self.p2.chat_status = status_text(&s).to_owned();
                return;
            }
            ConnEvent::Event(ev) => ev,
        };
        match &ev {
            ChatEvent::UserCount(n) => {
                self.p2.chat_user_count = *n;
                return;
            }
            ChatEvent::NowPlaying(np) => {
                self.p2.chat_now_playing = Some(np.clone());
                return;
            }
            ChatEvent::TimedOut { user_id, remaining_secs } => {
                if self.own_user_id().as_deref() == Some(user_id.as_str()) {
                    self.p2.chat_timed_out_until = now_secs() + remaining_secs.unwrap_or(300);
                    self.p2.chat_notice = Some("You are timed out".into());
                }
                return;
            }
            ChatEvent::Message(m) => {
                if confirm_pending(&mut self.p2.chat_pending, m) {
                    self.p2.chat_notice = None;
                }
            }
            _ => {}
        }
        let max_y: f32 = self.chat_vscroll.max_offset().height.into();
        let cur_y: f32 = (-self.chat_vscroll.offset().y).into();
        let at_bottom = max_y <= 4.0 || cur_y >= max_y - 48.0;
        let reset = matches!(ev, ChatEvent::History(_));
        self.p2.chat_log.apply(&ev);
        if reset || at_bottom {
            self.chat_vscroll.scroll_to_bottom();
        }
    }

    pub fn chat_send(&mut self) {
        let text = self.p2.chat_draft.trim().to_owned();
        if text.is_empty() {
            return;
        }
        if self.p2.chat_timed_out_until > now_secs() {
            self.p2.chat_notice = Some("You are timed out".into());
            return;
        }
        let emotes = &self.p2.emotes;
        if let Some(why) = send_refusal(&text, self.chat_signed_in(), |t| is_guest_line(t, emotes)) {
            self.p2.chat_notice = Some(why.into());
            return;
        }
        let Some(conn) = &self.p2.chat_conn else { return };
        let reply_id = self.p2.chat_reply_to.as_ref().map(|(id, _)| id.clone());
        match conn.send(&text, reply_id.as_deref()) {
            Ok(()) => {
                self.p2.chat_pending = Some(Pending { content: text, sent_at: now_secs(), user_id: self.own_user_id() });
                self.p2.chat_draft.clear();
                self.p2.chat_reply_to = None;
                self.p2.chat_notice = None;
                self.p2.chat_picker_open = false;
                self.chat_vscroll.scroll_to_bottom();
            }
            Err(_) => self.p2.chat_notice = Some("Not connected".into()),
        }
    }

    /// Once a second: sends that never came back, and time-outs that ran out.
    pub fn chat_tick(&mut self) -> bool {
        let now = now_secs();
        let mut changed = false;
        if pending_failed(&self.p2.chat_pending, now) {
            self.p2.chat_pending = None;
            self.p2.chat_notice = Some("Not sent".into());
            changed = true;
        }
        if self.p2.chat_timed_out_until != 0 && now >= self.p2.chat_timed_out_until {
            self.p2.chat_timed_out_until = 0;
            self.p2.chat_notice = None;
            changed = true;
        }
        if pending_failed(&self.p2.listen_chat_pending, now) {
            self.p2.listen_chat_pending = None;
            self.p2.listen_chat_notice = Some("Not sent".into());
            changed = true;
        }
        changed
    }

    // ---- room chat -----------------------------------------------------------------------------

    /// A room chat event (history, message, deletion, purge); false for any other event.
    pub fn on_room_chat_event(&mut self, ev: ListenEvent) -> bool {
        let Some(ev) = room_chat_event(ev) else { return false };
        if let ChatEvent::Message(m) = &ev {
            if confirm_pending(&mut self.p2.listen_chat_pending, m) {
                self.p2.listen_chat_notice = None;
            }
        }
        let max_y: f32 = self.room_chat_vscroll.max_offset().height.into();
        let cur_y: f32 = (-self.room_chat_vscroll.offset().y).into();
        let at_bottom = max_y <= 4.0 || cur_y >= max_y - 48.0;
        let reset = matches!(ev, ChatEvent::History(_));
        self.p2.listen_chat.apply(&ev);
        if reset || at_bottom {
            self.room_chat_vscroll.scroll_to_bottom();
        }
        true
    }

    pub fn room_chat_clear(&mut self) {
        self.p2.listen_chat.clear();
        self.p2.listen_chat_pending = None;
        self.p2.listen_chat_notice = None;
    }

    pub fn send_listen_chat(&mut self) {
        let text = self.p2.listen_chat_draft.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let signed_in = matches!(self.p2.room.identity, Some(Identity::Token(_)));
        let emotes = &self.p2.emotes;
        if let Some(why) = send_refusal(&text, signed_in, |t| is_guest_line(t, emotes)) {
            self.p2.listen_chat_notice = Some(why.into());
            return;
        }
        let Some(conn) = &self.p2.listen_conn else { return };
        match conn.send_chat(&text, None) {
            Ok(()) => {
                self.p2.listen_chat_pending =
                    Some(Pending { content: text, sent_at: now_secs(), user_id: self.own_user_id() });
                self.p2.listen_chat_draft.clear();
                self.p2.listen_chat_notice = None;
                self.p2.room_picker_open = false;
                self.p2.active_input = ActiveInput::RoomChat;
                self.room_chat_vscroll.scroll_to_bottom();
            }
            Err(_) => self.p2.listen_chat_notice = Some("Not connected".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_states_use_the_slint_wording() {
        assert_eq!(status_text(&ConnStatus::Connected), "");
        assert_eq!(status_text(&ConnStatus::Reconnecting { attempt: 1 }), "Reconnecting…");
        assert_eq!(status_text(&ConnStatus::Reconnecting { attempt: 3 }), "Chat is unavailable right now");
    }

    #[test]
    fn long_lines_and_guest_text_are_refused() {
        let long = "a".repeat(301);
        assert_eq!(send_refusal(&long, true, |_| true), Some("Messages can be up to 300 characters"));
        assert_eq!(send_refusal(&"a".repeat(300), true, |_| false), None);
        assert_eq!(send_refusal("hello", false, |_| false), Some("Guests can send emotes only"));
        assert_eq!(send_refusal(":wave:", false, |_| true), None);
    }

    #[test]
    fn only_chat_events_map_to_the_log() {
        assert!(matches!(room_chat_event(ListenEvent::MessagesPurged), Some(ChatEvent::Purged)));
        assert!(room_chat_event(ListenEvent::Closed).is_none());
    }
}
