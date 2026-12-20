//! Every kind of connection goes through the proxy. The `.test` names don't exist, so nothing
//! here can work by connecting directly.
use nk_core::api::http::Client;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A SOCKS5 proxy that sends every connection to `target` and notes the names asked for.
fn socks_proxy(target: SocketAddr) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    std::thread::spawn(move || {
        for client in l.incoming() {
            let (mut client, log) = (client.unwrap(), log.clone());
            std::thread::spawn(move || -> std::io::Result<()> {
                let mut hello = [0u8; 2];
                client.read_exact(&mut hello)?;
                client.read_exact(&mut vec![0u8; hello[1].into()])?;
                client.write_all(&[5, 0])?;
                let mut head = [0u8; 5];
                client.read_exact(&mut head)?;
                assert_eq!(head[3], 3, "the proxy must get a name, not an address");
                let mut rest = vec![0u8; usize::from(head[4]) + 2];
                client.read_exact(&mut rest)?;
                log.lock().unwrap().push(String::from_utf8_lossy(&rest[..rest.len() - 2]).into_owned());
                client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])?;
                let mut server = TcpStream::connect(target)?;
                let (mut from, mut to) = (client.try_clone()?, server.try_clone()?);
                std::thread::spawn(move || std::io::copy(&mut from, &mut to));
                std::io::copy(&mut server, &mut client)?;
                let _ = client.shutdown(std::net::Shutdown::Both);
                Ok(())
            });
        }
    });
    (port, asked)
}

/// Answers plain requests with `[1]`, and WebSocket ones with a handshake.
fn site() -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let mut s = s.unwrap();
            std::thread::spawn(move || {
                let mut head = [0u8; 2048];
                let n = s.peek(&mut head).unwrap();
                if String::from_utf8_lossy(&head[..n]).to_lowercase().contains("upgrade: websocket") {
                    let mut ws = tungstenite::accept(s).unwrap();
                    while ws.read().is_ok() {}
                } else {
                    let _ = s.read(&mut head);
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n[1]");
                }
            });
        }
    });
    addr
}

// One test: the proxy variable belongs to the whole process.
#[test]
fn requests_and_sockets_use_the_proxy() {
    let (port, asked) = socks_proxy(site());
    std::env::set_var("HTTPS_PROXY", format!("socks5://127.0.0.1:{port}"));

    assert_eq!(Client::new().get_bytes("http://api.test/x").unwrap(), b"[1]");

    use nk_core::{chat, listen};
    let _chat = chat::conn::Connection::start(
        chat::conn::ConnConfig {
            base: "ws://chat.test/ws".into(),
            lang: chat::Lang::En,
            identity: chat::Identity::Guest("g-test".into()),
            gen: 1,
            delay_unit_ms: 5,
            ping_every_ms: 1000,
            connect_timeout_ms: 2000,
        },
        |_, _| {},
    );
    let _room = listen::conn::RoomConnection::start(
        listen::conn::ListenConfig {
            base: "ws://rooms.test/ws".into(),
            target: listen::Target::Room("r1".into()),
            identity: chat::Identity::Guest("g-test".into()),
            gen: 1,
            delay_unit_ms: 5,
            ping_every_ms: 1000,
            connect_timeout_ms: 2000,
            profile: None,
            on_open: Vec::new(),
        },
        |_, _| {},
    );

    let end = Instant::now() + Duration::from_secs(10);
    let seen = |h: &str| asked.lock().unwrap().iter().any(|a| a == h);
    while !(seen("chat.test") && seen("rooms.test")) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(seen("api.test") && seen("chat.test") && seen("rooms.test"), "{:?}", asked.lock().unwrap());
}
