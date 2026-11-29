use nk_core::chat::Identity;
use nk_core::listen::conn::*;
use nk_core::listen::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/listen/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

struct Server {
    base: String,
    accepts: Arc<AtomicUsize>,
    got: Arc<Mutex<Vec<String>>>,
}

fn server(script: impl Fn(usize, &mut WebSocket<TcpStream>) -> bool + Send + Sync + 'static) -> Server {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let accepts = Arc::new(AtomicUsize::new(0));
    let got = Arc::new(Mutex::new(Vec::new()));
    let (a, g, script) = (accepts.clone(), got.clone(), Arc::new(script));
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(stream) = stream else { continue };
            let n = a.fetch_add(1, Ordering::SeqCst);
            let (g, script) = (g.clone(), script.clone());
            std::thread::spawn(move || {
                let Ok(mut ws) = tungstenite::accept(stream) else { return };
                if !script(n, &mut ws) {
                    return;
                }
                while let Ok(m) = ws.read() {
                    if let Message::Text(t) = m {
                        g.lock().unwrap().push(t.to_string());
                    }
                }
            });
        }
    });
    Server { base, accepts, got }
}

type Log = Arc<Mutex<Vec<(u64, ListenConnEvent)>>>;

fn start(base: &str, identity: Identity, ping_every_ms: u64) -> (RoomConnection, Log) {
    let log: Log = Arc::default();
    let l = log.clone();
    let cfg = ListenConfig {
        base: base.to_owned(),
        target: Target::Room("room-001".into()),
        identity,
        gen: 11,
        delay_unit_ms: 5,
        ping_every_ms,
        connect_timeout_ms: 300,
        profile: None,
        on_open: Vec::new(),
    };
    let c = RoomConnection::start(cfg, move |gen, e| l.lock().unwrap().push((gen, e)));
    (c, log)
}

fn guest() -> Identity {
    Identity::Guest("g-test".into())
}

fn wait(mut ok: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn events(log: &Log) -> Vec<ListenConnEvent> {
    log.lock().unwrap().iter().map(|(_, e)| e.clone()).collect()
}

#[test]
fn receives_state_then_sync() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        ws.send(Message::text(r#"{"type":"Pong"}"#)).unwrap();
        ws.send(Message::text(fx("playback_sync.json"))).unwrap();
        true
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| matches!(e, ListenConnEvent::Event(ListenEvent::Sync(_))))));
    let ev = events(&log);
    let conn = ev.iter().position(|e| *e == ListenConnEvent::Status(ListenStatus::Connected)).unwrap();
    let state = ev.iter().position(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. }))).unwrap();
    let sync = ev.iter().position(|e| matches!(e, ListenConnEvent::Event(ListenEvent::Sync(_)))).unwrap();
    assert!(conn < state && state < sync, "{ev:?}");
    assert!(log.lock().unwrap().iter().all(|(g, _)| *g == 11));
}

#[test]
fn pings_on_schedule() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        true
    });
    let (_c, _log) = start(&s.base, guest(), 100);
    assert!(wait(|| s.got.lock().unwrap().iter().any(|f| f == PING_FRAME)));
}

#[test]
fn reconnects_and_gets_room_state_again() {
    let s = server(|n, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        if n == 0 {
            let _ = ws.close(None);
            let _ = ws.flush();
            return false;
        }
        true
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(
        wait(|| {
            events(&log)
                .iter()
                .filter(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. })))
                .count()
                >= 2
        }),
        "{:?}",
        events(&log)
    );
    let ev = events(&log);
    let first = ev.iter().position(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. }))).unwrap();
    let re = ev.iter().position(|e| *e == ListenConnEvent::Status(ListenStatus::Reconnecting { attempt: 1 })).unwrap();
    let second = ev.iter().rposition(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. }))).unwrap();
    assert!(first < re && re < second, "{ev:?}");
}

#[test]
fn kicked_stops_without_reconnect() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        ws.send(Message::text(r#"{"type":"Kicked","payload":"You have been removed from the room"}"#)).unwrap();
        let _ = ws.close(None);
        let _ = ws.flush();
        false
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::Kicked))), "{:?}", events(&log));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(s.accepts.load(Ordering::SeqCst), 1);
    let ev = events(&log);
    let ev_pos = ev.iter().position(|e| *e == ListenConnEvent::Event(ListenEvent::Kicked)).unwrap();
    let st_pos = ev.iter().position(|e| *e == ListenConnEvent::Status(ListenStatus::Kicked)).unwrap();
    assert!(ev_pos < st_pos, "{ev:?}");
}

#[test]
fn room_closed_stops() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        ws.send(Message::text(r#"{"type":"RoomClosed","payload":null}"#)).unwrap();
        let _ = ws.close(None);
        let _ = ws.flush();
        false
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::Closed))), "{:?}", events(&log));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(s.accepts.load(Ordering::SeqCst), 1);
    let ev = events(&log);
    let ev_pos = ev.iter().position(|e| *e == ListenConnEvent::Event(ListenEvent::Closed)).unwrap();
    let st_pos = ev.iter().position(|e| *e == ListenConnEvent::Status(ListenStatus::Closed)).unwrap();
    assert!(ev_pos < st_pos, "{ev:?}");
}

#[test]
fn two_early_closes_is_join_failed() {
    let s = server(|_, ws| {
        let _ = ws.close(None);
        let _ = ws.flush();
        false
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::JoinFailed))), "{:?}", events(&log));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.accepts.load(Ordering::SeqCst), 2);
}

#[test]
fn token_401_is_auth_refused() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let accepts = Arc::new(AtomicUsize::new(0));
    let a = accepts.clone();
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(mut stream) = stream else { continue };
            a.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let _ = stream.flush();
        }
    });
    let (_c, log) = start(&base, Identity::Token("bad-token".into()), 30_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::AuthRefused))), "{:?}", events(&log));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(accepts.load(Ordering::SeqCst), 1);
}

#[test]
fn close_stops_events() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let rx = Mutex::new(rx);
    let s = server(move |_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        let _ = rx.lock().unwrap().recv();
        let _ = ws.send(Message::text(fx("playback_sync.json")));
        true
    });
    let (c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. })))));
    c.close();
    let before = events(&log).len();
    tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(events(&log).len(), before, "{:?}", events(&log));
}

#[test]
fn sends_only_pings() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        true
    });
    let (_c, log) = start(&s.base, guest(), 100);
    assert!(wait(|| events(&log).iter().any(|e| matches!(e, ListenConnEvent::Event(ListenEvent::State { .. })))));
    std::thread::sleep(Duration::from_millis(350));
    let frames = s.got.lock().unwrap().clone();
    assert!(!frames.is_empty(), "expected at least one ping");
    assert!(frames.iter().all(|f| f == PING_FRAME), "{frames:?}");
}

#[test]
fn sends_room_chat_message() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("room_state.json"))).unwrap();
        true
    });
    let (c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::Connected))));
    c.send_chat("hello", None).unwrap();
    let want = nk_core::chat::send_frame("hello", None);
    assert!(wait(|| s.got.lock().unwrap().contains(&want)));
}

#[test]
fn a_server_that_never_answers_the_handshake_is_retried() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let (_c, log) = start(&base, Identity::Guest("g-test".into()), 30_000);
    assert!(
        wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::Reconnecting { attempt: 1 }))),
        "{:?}",
        events(&log)
    );
    drop(l);
}

/// A server that records each handshake's request path+query.
fn url_server(
    script: impl Fn(usize, &mut WebSocket<TcpStream>) -> bool + Send + Sync + 'static,
) -> (Server, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let accepts = Arc::new(AtomicUsize::new(0));
    let got = Arc::new(Mutex::new(Vec::new()));
    let urls = Arc::new(Mutex::new(Vec::new()));
    let (a, g, u, script) = (accepts.clone(), got.clone(), urls.clone(), Arc::new(script));
    std::thread::spawn(move || {
        for stream in l.incoming() {
            let Ok(stream) = stream else { continue };
            let n = a.fetch_add(1, Ordering::SeqCst);
            let (g, u, script) = (g.clone(), u.clone(), script.clone());
            std::thread::spawn(move || {
                let cb = |req: &tungstenite::handshake::server::Request, resp| {
                    u.lock().unwrap().push(req.uri().to_string());
                    Ok(resp)
                };
                let Ok(mut ws) = tungstenite::accept_hdr(stream, cb) else { return };
                if !script(n, &mut ws) {
                    return;
                }
                while let Ok(m) = ws.read() {
                    if let Message::Text(t) = m {
                        g.lock().unwrap().push(t.to_string());
                    }
                }
            });
        }
    });
    (Server { base, accepts, got }, urls)
}

fn start_cfg(cfg: ListenConfig) -> (RoomConnection, Log) {
    let log: Log = Arc::default();
    let l = log.clone();
    let c = RoomConnection::start(cfg, move |gen, e| l.lock().unwrap().push((gen, e)));
    (c, log)
}

fn create_cfg(base: &str, on_open: Vec<String>) -> ListenConfig {
    ListenConfig {
        base: base.to_owned(),
        target: Target::Create(CreateRoom { name: "My room".into(), settings: RoomSettings::default() }),
        identity: Identity::Token("tok".into()),
        gen: 3,
        delay_unit_ms: 5,
        ping_every_ms: 60_000,
        connect_timeout_ms: 300,
        profile: None,
        on_open,
    }
}

const HOST_STATE: &str = r#"{"type":"RoomState","payload":{"room":{"roomId":"r1","roomName":"My room","hostUserId":"u1"},"queue":[],"listeners":[]}}"#;

#[test]
fn create_sends_on_open_first() {
    let frame = Command::SetPlaylist(vec![]).to_frame();
    let (s, urls) = url_server(|_, ws| {
        let _ = ws.send(Message::text(HOST_STATE));
        true
    });
    let (_c, _log) = start_cfg(create_cfg(&s.base, vec![frame.clone()]));
    assert!(wait(|| !s.got.lock().unwrap().is_empty()));
    assert_eq!(s.got.lock().unwrap()[0], frame);
    let u = urls.lock().unwrap()[0].clone();
    assert!(u.contains("action=create&roomName=My%20room"), "{u}");
}

#[test]
fn create_rejoins_by_room_id() {
    let frame = Command::SetPlaylist(vec![]).to_frame();
    let (s, urls) = url_server(|n, ws| {
        if n == 0 {
            // Take the playlist frame first, so the client has read State before the drop.
            let _ = ws.read();
            let _ = ws.send(Message::text(HOST_STATE));
            std::thread::sleep(Duration::from_millis(50));
            let _ = ws.close(None);
            let _ = ws.flush();
            return false;
        }
        let _ = ws.send(Message::text(HOST_STATE));
        true
    });
    let (_c, _log) = start_cfg(create_cfg(&s.base, vec![frame.clone()]));
    assert!(wait(|| urls.lock().unwrap().len() >= 2));
    let second = urls.lock().unwrap()[1].clone();
    assert!(second.contains("roomId=r1"), "{second}");
    assert!(!second.contains("action=create"), "{second}");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!s.got.lock().unwrap().contains(&frame), "on_open must not be resent on rejoin");
}

#[test]
fn send_command_reaches_server() {
    let s = server(|_, ws| {
        let _ = ws.send(Message::text(fx("room_state.json")));
        true
    });
    let (c, log) = start(&s.base, guest(), 60_000);
    assert!(wait(|| events(&log).contains(&ListenConnEvent::Status(ListenStatus::Connected))));
    c.send(&Command::SkipNext).unwrap();
    assert!(wait(|| s.got.lock().unwrap().iter().any(|f| f == r#"{"type":"SkipNext"}"#)));
}

#[test]
fn send_while_disconnected_errors() {
    let (c, _log) = start("ws://127.0.0.1:9/ws", guest(), 60_000);
    let err = c.send(&Command::Play).unwrap_err();
    assert!(err.to_string().contains("Not connected"), "{err}");
}
