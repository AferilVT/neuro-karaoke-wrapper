//! One Listen Along socket on its own thread: ping, room chat send, reconnect with backoff, stop rules.
use super::{parse_event, ws_url, Command, ListenEvent, Target, WsProfile, PING_FRAME};
use crate::chat::conn::{connect, delay, set_read_timeout};
use crate::chat::{send_frame, Identity};
use crate::NkError;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// How often the thread wakes to ping and check for a stop.
const TICK: Duration = Duration::from_millis(250);

pub struct ListenConfig {
    pub base: String,
    pub target: Target,
    pub identity: Identity,
    /// Passed back with every event so the app can drop a replaced connection's leftovers.
    pub gen: u64,
    pub delay_unit_ms: u64,
    pub ping_every_ms: u64,
    /// Longest wait for the TCP connect, TLS and WebSocket handshake before retrying.
    pub connect_timeout_ms: u64,
    /// Identity params the site sends on connect (signed-in only).
    pub profile: Option<WsProfile>,
    /// Frames sent once, right after the first successful handshake (a create's playlist).
    pub on_open: Vec<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ListenStatus {
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    AuthRefused,
    JoinFailed,
    Kicked,
    Closed,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ListenConnEvent {
    Status(ListenStatus),
    Event(ListenEvent),
}

pub struct RoomConnection {
    tx: Sender<String>,
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
}

struct Shared<F> {
    cfg: ListenConfig,
    on: F,
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    rx: Receiver<String>,
}

enum SessionEnd {
    /// `room` is the room id a `RoomState` named, if one arrived.
    Ended { got_state: bool, room: Option<String> },
    Kicked,
    Closed,
}

impl<F: Fn(u64, ListenConnEvent)> Shared<F> {
    fn emit(&self, e: ListenConnEvent) {
        if !self.stop.load(Ordering::SeqCst) {
            (self.on)(self.cfg.gen, e);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn wait(&self, units: u64) -> bool {
        let end = Instant::now() + Duration::from_millis(units.saturating_mul(self.cfg.delay_unit_ms));
        while Instant::now() < end {
            if self.stopped() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50).min(end.saturating_duration_since(Instant::now())));
        }
        !self.stopped()
    }

    fn run(self) {
        let mut target = self.cfg.target.clone();
        let mut on_open = self.cfg.on_open.clone();
        let signed_in = matches!(self.cfg.identity, Identity::Token(_));
        self.emit(ListenConnEvent::Status(ListenStatus::Connecting));
        let mut attempt = 0u32;
        let mut early_closes = 0u32;
        loop {
            if self.stopped() {
                return;
            }
            let url = ws_url(&self.cfg.base, &target, &self.cfg.identity, self.cfg.profile.as_ref());
            let end = match connect(url.as_str(), self.cfg.connect_timeout_ms) {
                Ok((ws, _)) => self.session(ws, std::mem::take(&mut on_open)),
                Err(tungstenite::Error::Http(resp)) if signed_in && matches!(resp.status().as_u16(), 401 | 403) => {
                    self.emit(ListenConnEvent::Status(ListenStatus::AuthRefused));
                    return;
                }
                Err(_) => {
                    attempt += 1;
                    self.emit(ListenConnEvent::Status(ListenStatus::Reconnecting { attempt }));
                    if !self.wait(delay(attempt)) {
                        return;
                    }
                    continue;
                }
            };
            self.connected.store(false, Ordering::SeqCst);
            if self.stopped() {
                return;
            }
            match end {
                SessionEnd::Kicked => {
                    self.emit(ListenConnEvent::Status(ListenStatus::Kicked));
                    return;
                }
                SessionEnd::Closed => {
                    self.emit(ListenConnEvent::Status(ListenStatus::Closed));
                    return;
                }
                SessionEnd::Ended { got_state, room } => {
                    // A created room is rejoined by id, never created again.
                    if let (Target::Create(_), Some(id)) = (&target, room) {
                        target = Target::Room(id);
                    }
                    early_closes = if !got_state { early_closes + 1 } else { 0 };
                    if early_closes >= 2 {
                        self.emit(ListenConnEvent::Status(ListenStatus::JoinFailed));
                        return;
                    }
                    attempt = if got_state { 1 } else { attempt + 1 };
                    self.emit(ListenConnEvent::Status(ListenStatus::Reconnecting { attempt }));
                    if !self.wait(delay(attempt)) {
                        return;
                    }
                }
            }
        }
    }

    fn session(&self, mut ws: WebSocket<MaybeTlsStream<TcpStream>>, on_open: Vec<String>) -> SessionEnd {
        let ping_every = Duration::from_millis(self.cfg.ping_every_ms.max(1));
        set_read_timeout(&ws, TICK.min(ping_every));
        while self.rx.try_recv().is_ok() {}
        self.connected.store(true, Ordering::SeqCst);
        self.emit(ListenConnEvent::Status(ListenStatus::Connected));
        let mut last_ping = Instant::now();
        let mut got_state = false;
        let mut room: Option<String> = None;
        for frame in on_open {
            if ws.send(Message::text(frame)).is_err() {
                return SessionEnd::Ended { got_state, room };
            }
        }
        loop {
            if self.stopped() {
                let _ = ws.close(None);
                let _ = ws.flush();
                return SessionEnd::Ended { got_state, room };
            }
            while let Ok(frame) = self.rx.try_recv() {
                if ws.send(Message::text(frame)).is_err() {
                    return SessionEnd::Ended { got_state, room };
                }
            }
            if last_ping.elapsed() >= ping_every {
                last_ping = Instant::now();
                if ws.send(Message::text(PING_FRAME)).is_err() {
                    return SessionEnd::Ended { got_state, room };
                }
            }
            match ws.read() {
                Ok(Message::Text(t)) => {
                    if let Some(e) = parse_event(&t) {
                        match e {
                            ListenEvent::Kicked => {
                                self.emit(ListenConnEvent::Event(ListenEvent::Kicked));
                                let _ = ws.close(None);
                                let _ = ws.flush();
                                return SessionEnd::Kicked;
                            }
                            ListenEvent::Closed => {
                                self.emit(ListenConnEvent::Event(ListenEvent::Closed));
                                let _ = ws.close(None);
                                let _ = ws.flush();
                                return SessionEnd::Closed;
                            }
                            other => {
                                if let ListenEvent::State { room: r, .. } = &other {
                                    got_state = true;
                                    room = Some(r.id.clone());
                                }
                                self.emit(ListenConnEvent::Event(other));
                            }
                        }
                    }
                }
                Ok(Message::Close(_)) => {
                    let _ = ws.flush();
                    return SessionEnd::Ended { got_state, room };
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => return SessionEnd::Ended { got_state, room },
            }
        }
    }
}

impl RoomConnection {
    pub fn start(cfg: ListenConfig, on: impl Fn(u64, ListenConnEvent) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let shared = Shared { cfg, on, stop: stop.clone(), connected: connected.clone(), rx };
        let _ = std::thread::Builder::new().name("nk-listen".into()).spawn(move || shared.run());
        Self { tx, stop, connected }
    }

    pub fn send_chat(&self, content: &str, reply_to: Option<&str>) -> Result<(), NkError> {
        if !self.connected.load(Ordering::SeqCst) || self.stop.load(Ordering::SeqCst) {
            return Err(NkError::Network("Not connected".into()));
        }
        self.tx.send(send_frame(content, reply_to)).map_err(|_| NkError::Network("Not connected".into()))
    }

    /// Queue one room command for the socket thread.
    pub fn send(&self, cmd: &Command) -> Result<(), NkError> {
        if !self.connected.load(Ordering::SeqCst) || self.stop.load(Ordering::SeqCst) {
            return Err(NkError::Network("Not connected".into()));
        }
        self.tx.send(cmd.to_frame()).map_err(|_| NkError::Network("Not connected".into()))
    }

    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for RoomConnection {
    fn drop(&mut self) {
        self.close();
    }
}
