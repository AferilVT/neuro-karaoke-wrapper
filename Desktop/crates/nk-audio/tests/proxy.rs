//! Songs stream through the proxy too. The `.test` name doesn't exist, so this can't work directly.
mod common;
use common::{serve, FIXTURE};
use nk_audio::source::HttpSource;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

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

#[test]
fn songs_use_the_proxy() {
    let site: SocketAddr = serve().trim_start_matches("http://").parse().unwrap();
    let (port, asked) = socks_proxy(site);
    std::env::set_var("HTTPS_PROXY", format!("socks5://127.0.0.1:{port}"));
    let mut song = Vec::new();
    HttpSource::open("http://songs.test/fixture.mp3").unwrap().read_to_end(&mut song).unwrap();
    assert!(song == FIXTURE);
    assert_eq!(asked.lock().unwrap().as_slice(), ["songs.test"]);
}
