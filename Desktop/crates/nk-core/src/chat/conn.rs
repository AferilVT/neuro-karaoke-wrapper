//! One radio chat socket on its own thread: ping, reconnect with backoff, stop on request.
use super::{parse_event, send_frame, ws_url, ChatEvent, Identity, Lang, PING_FRAME};
use crate::NkError;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// Reconnect waits, in `delay_unit_ms`; after these, every 30.
pub const RECONNECT_DELAYS: [u64; 4] = [1, 2, 5, 10];
const LATER_DELAY: u64 = 30;
/// How often the thread wakes to send, ping and check for a stop.
const TICK: Duration = Duration::from_millis(250);

pub struct ConnConfig {
    pub base: String,
    pub lang: Lang,
    pub identity: Identity,
    /// Passed back with every event so the app can drop a replaced connection's leftovers.
    pub gen: u64,
    pub delay_unit_ms: u64,
    pub ping_every_ms: u64,
    /// Longest wait for the TCP connect, TLS and WebSocket handshake before retrying.
    pub connect_timeout_ms: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ConnStatus {
    Connecting,
    Connected,
    Reconnecting { attempt: u32 },
    /// Signed in, but the server closed before sending history: the token was refused.
    AuthRefused,
}

#[derive(Clone, PartialEq, Debug)]
pub enum ConnEvent {
    Status(ConnStatus),
    Event(ChatEvent),
}

pub struct Connection {
    tx: Sender<String>,
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
}

struct Shared<F> {
    cfg: ConnConfig,
    on: F,
    stop: Arc<AtomicBool>,
    connected: Arc<AtomicBool>,
    rx: Receiver<String>,
}

impl<F: Fn(u64, ConnEvent)> Shared<F> {
    fn emit(&self, e: ConnEvent) {
        if !self.stop.load(Ordering::SeqCst) {
            (self.on)(self.cfg.gen, e);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Sleeps `units` delay units, waking early on a stop. False if stopped.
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
        let url = ws_url(&self.cfg.base, self.cfg.lang, &self.cfg.identity);
        let signed_in = matches!(self.cfg.identity, Identity::Token(_));
        self.emit(ConnEvent::Status(ConnStatus::Connecting));
        let mut attempt = 0u32;
        // Signed-in sockets closed before history, in a row (2 = the token was refused).
        let mut early_closes = 0u32;
        loop {
            if self.stopped() {
                return;
            }
            let got_history = match connect(url.as_str(), self.cfg.connect_timeout_ms) {
                Ok((ws, _)) => self.session(ws),
                Err(tungstenite::Error::Http(resp)) if signed_in && matches!(resp.status().as_u16(), 401 | 403) => {
                    self.emit(ConnEvent::Status(ConnStatus::AuthRefused));
                    return;
                }
                Err(_) => {
                    attempt += 1;
                    self.emit(ConnEvent::Status(ConnStatus::Reconnecting { attempt }));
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
            early_closes = if signed_in && !got_history { early_closes + 1 } else { 0 };
            if early_closes >= 2 {
                self.emit(ConnEvent::Status(ConnStatus::AuthRefused));
                return;
            }
            attempt = if got_history { 1 } else { attempt + 1 };
            self.emit(ConnEvent::Status(ConnStatus::Reconnecting { attempt }));
            if !self.wait(delay(attempt)) {
                return;
            }
        }
    }

    /// Runs one open socket until it closes or a stop. True if history arrived.
    fn session(&self, mut ws: WebSocket<MaybeTlsStream<TcpStream>>) -> bool {
        set_read_timeout(&ws, TICK);
        while self.rx.try_recv().is_ok() {} // nothing queued for an older socket goes out
        self.connected.store(true, Ordering::SeqCst);
        self.emit(ConnEvent::Status(ConnStatus::Connected));
        let ping_every = Duration::from_millis(self.cfg.ping_every_ms.max(1));
        let mut last_ping = Instant::now();
        let mut got_history = false;
        loop {
            if self.stopped() {
                let _ = ws.close(None);
                let _ = ws.flush();
                return got_history;
            }
            while let Ok(frame) = self.rx.try_recv() {
                if ws.send(Message::text(frame)).is_err() {
                    return got_history;
                }
            }
            if last_ping.elapsed() >= ping_every {
                last_ping = Instant::now();
                if ws.send(Message::text(PING_FRAME)).is_err() {
                    return got_history;
                }
            }
            match ws.read() {
                Ok(Message::Text(t)) => {
                    if let Some(e) = parse_event(&t) {
                        got_history |= matches!(e, ChatEvent::History(_));
                        self.emit(ConnEvent::Event(e));
                    }
                }
                Ok(Message::Close(_)) => {
                    let _ = ws.flush();
                    return got_history;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => return got_history,
            }
        }
    }
}

/// `tungstenite::connect`, but every step (resolve, TCP, TLS, handshake) gives up after
/// `timeout_ms` instead of waiting on a server that never answers.
pub(crate) fn connect(
    url: &str,
    timeout_ms: u64,
) -> Result<(WebSocket<MaybeTlsStream<TcpStream>>, tungstenite::handshake::client::Response), tungstenite::Error> {
    use std::net::ToSocketAddrs;
    use tungstenite::client::IntoClientRequest;
    use tungstenite::handshake::HandshakeError;
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let request = url.into_client_request()?;
    let uri = request.uri();
    let host = uri.host().ok_or(tungstenite::Error::Url(tungstenite::error::UrlError::NoHostName))?.to_owned();
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
    let timed_out = || tungstenite::Error::Io(std::io::Error::from(std::io::ErrorKind::TimedOut));
    let mut last = None;
    let mut stream = None;
    for addr in (host.as_str(), port).to_socket_addrs().map_err(tungstenite::Error::Io)? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = Some(e),
        }
    }
    let stream = match (stream, last) {
        (Some(s), _) => s,
        (None, Some(e)) => return Err(tungstenite::Error::Io(e)),
        (None, None) => return Err(tungstenite::Error::Url(tungstenite::error::UrlError::UnableToConnect(host))),
    };
    stream.set_read_timeout(Some(timeout)).map_err(tungstenite::Error::Io)?;
    stream.set_write_timeout(Some(timeout)).map_err(tungstenite::Error::Io)?;
    match tungstenite::client_tls_with_config(request, stream, None, None) {
        Ok(ok) => Ok(ok),
        Err(HandshakeError::Failure(e)) => Err(e),
        Err(HandshakeError::Interrupted(_)) => Err(timed_out()),
    }
}

pub(crate) fn delay(attempt: u32) -> u64 {
    RECONNECT_DELAYS.get(attempt.saturating_sub(1) as usize).copied().unwrap_or(LATER_DELAY)
}

pub(crate) fn set_read_timeout(ws: &WebSocket<MaybeTlsStream<TcpStream>>, t: Duration) {
    let tcp: Option<&TcpStream> = match ws.get_ref() {
        MaybeTlsStream::Plain(s) => Some(s),
        #[cfg(windows)]
        MaybeTlsStream::NativeTls(s) => Some(s.get_ref()),
        #[cfg(not(windows))]
        MaybeTlsStream::Rustls(s) => Some(&s.sock),
        #[allow(unreachable_patterns)]
        _ => None,
    };
    if let Some(tcp) = tcp {
        let _ = tcp.set_read_timeout(Some(t));
    }
}

impl Connection {
    pub fn start(cfg: ConnConfig, on: impl Fn(u64, ConnEvent) + Send + 'static) -> Connection {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let shared = Shared { cfg, on, stop: stop.clone(), connected: connected.clone(), rx };
        let _ = std::thread::Builder::new().name("nk-chat".into()).spawn(move || shared.run());
        Connection { tx, stop, connected }
    }

    pub fn send(&self, content: &str, reply_to: Option<&str>) -> Result<(), NkError> {
        if !self.connected.load(Ordering::SeqCst) || self.stop.load(Ordering::SeqCst) {
            return Err(NkError::Network("Not connected".into()));
        }
        self.tx.send(send_frame(content, reply_to)).map_err(|_| NkError::Network("Not connected".into()))
    }

    /// Stops the thread (within about 250 ms); nothing more is reported after this.
    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.close();
    }
}
