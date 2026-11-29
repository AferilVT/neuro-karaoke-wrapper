use nk_core::chat::conn::*;
use nk_core::chat::*;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/chat/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// A local chat server. `script(n, ws)` runs for the n-th connection (0-based). Then, unless it
/// returned false, the server keeps reading frames into `got` until the client goes away.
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

type Log = Arc<Mutex<Vec<(u64, ConnEvent)>>>;

fn start(base: &str, identity: Identity, ping_every_ms: u64) -> (Connection, Log) {
    let log: Log = Arc::default();
    let l = log.clone();
    let cfg = ConnConfig { base: base.to_owned(), lang: Lang::En, identity, gen: 7, delay_unit_ms: 5, ping_every_ms, connect_timeout_ms: 300 };
    let c = Connection::start(cfg, move |gen, e| l.lock().unwrap().push((gen, e)));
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

fn events(log: &Log) -> Vec<ConnEvent> {
    log.lock().unwrap().iter().map(|(_, e)| e.clone()).collect()
}

fn history_len(e: &ConnEvent) -> Option<usize> {
    match e {
        ConnEvent::Event(ChatEvent::History(v)) => Some(v.len()),
        _ => None,
    }
}

#[test]
fn receives_history_then_messages() {
    let s = server(|_, ws| {
        ws.send(Message::text(fx("history.json"))).unwrap();
        ws.send(Message::text(r#"{"type":"Pong"}"#)).unwrap();
        ws.send(Message::text(fx("message.json"))).unwrap();
        true
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| matches!(e, ConnEvent::Event(ChatEvent::Message(_))))));
    let ev = events(&log);
    let connected = ev.iter().position(|e| *e == ConnEvent::Status(ConnStatus::Connected)).unwrap();
    let hist = ev.iter().position(|e| history_len(e) == Some(3)).unwrap();
    let msg = ev.iter().position(|e| matches!(e, ConnEvent::Event(ChatEvent::Message(_)))).unwrap();
    assert!(connected < hist && hist < msg, "{ev:?}");
    assert!(log.lock().unwrap().iter().all(|(g, _)| *g == 7));
}

#[test]
fn sends_a_message_frame() {
    let s = server(|_, _| true);
    let (c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ConnEvent::Status(ConnStatus::Connected))));
    c.send("hi", Some("m1")).unwrap();
    let want = send_frame("hi", Some("m1"));
    assert!(wait(|| s.got.lock().unwrap().contains(&want)));
}

#[test]
fn pings_on_schedule() {
    let s = server(|_, _| true);
    let (_c, _log) = start(&s.base, guest(), 100);
    assert!(wait(|| s.got.lock().unwrap().iter().any(|f| f == PING_FRAME)));
}

#[test]
fn reconnects_after_a_drop_with_fresh_history() {
    let s = server(|n, ws| {
        if n == 0 {
            ws.send(Message::text(fx("history.json"))).unwrap();
            let _ = ws.close(None);
            let _ = ws.flush();
            return false;
        }
        let one = r#"{"type":"ReceiveMessageHistory","payload":{"messages":[{"id":"z1","content":"again"}],"hasMore":false,"totalCount":1}}"#;
        ws.send(Message::text(one)).unwrap();
        true
    });
    let (_c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| history_len(e) == Some(1))), "{:?}", events(&log));
    let ev = events(&log);
    let first = ev.iter().position(|e| history_len(e) == Some(3)).unwrap();
    let re = ev.iter().position(|e| *e == ConnEvent::Status(ConnStatus::Reconnecting { attempt: 1 })).unwrap();
    let second = ev.iter().position(|e| history_len(e) == Some(1)).unwrap();
    assert!(first < re && re < second, "{ev:?}");
}

#[test]
fn token_refused_before_history_stops() {
    let s = server(|_, ws| {
        let _ = ws.close(None);
        let _ = ws.flush();
        false
    });
    let (_c, log) = start(&s.base, Identity::Token("bad".into()), 30_000);
    assert!(wait(|| events(&log).contains(&ConnEvent::Status(ConnStatus::AuthRefused))), "{:?}", events(&log));
    std::thread::sleep(Duration::from_millis(200));
    // One early close might be a blip; the second in a row means the token was refused.
    assert_eq!(s.accepts.load(Ordering::SeqCst), 2);
}

#[test]
fn one_early_close_is_not_a_refusal() {
    let s = server(|n, ws| {
        if n == 0 {
            let _ = ws.close(None);
            let _ = ws.flush();
            return false;
        }
        ws.send(Message::text(fx("history.json"))).unwrap();
        true
    });
    let (_c, log) = start(&s.base, Identity::Token("ok".into()), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| history_len(e) == Some(3))), "{:?}", events(&log));
    assert!(!events(&log).contains(&ConnEvent::Status(ConnStatus::AuthRefused)));
}

#[test]
fn close_stops_events() {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let rx = Mutex::new(rx);
    let s = server(move |_, ws| {
        ws.send(Message::text(fx("history.json"))).unwrap();
        let _ = rx.lock().unwrap().recv();
        let _ = ws.send(Message::text(fx("message.json")));
        true
    });
    let (c, log) = start(&s.base, guest(), 30_000);
    assert!(wait(|| events(&log).iter().any(|e| history_len(e).is_some())));
    c.close();
    let before = events(&log).len();
    tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(events(&log).len(), before, "{:?}", events(&log));
}

#[test]
fn send_while_disconnected_is_refused() {
    // Bound but never accepted: the handshake never finishes.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let (c, _log) = start(&base, guest(), 30_000);
    let err = c.send("hi", None).unwrap_err();
    assert!(err.to_string().contains("Not connected"), "{err}");
    drop(l);
}

#[test]
fn a_server_that_never_answers_the_handshake_is_retried() {
    // Bound but never accepted: TCP connects (backlog) but the handshake never finishes.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("ws://{}/ws", l.local_addr().unwrap());
    let (_c, log) = start(&base, guest(), 30_000);
    assert!(wait(|| events(&log).contains(&ConnEvent::Status(ConnStatus::Reconnecting { attempt: 1 }))), "{:?}", events(&log));
    drop(l);
}
