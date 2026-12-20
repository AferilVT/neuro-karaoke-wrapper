//! Plain TCP to a host, through the proxy if there is one. For the WebSocket connections.
use crate::{proxy_for, Proxy};
use base64::Engine;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;
use ureq::ProxyProtocol;

/// Each step gives up after `timeout`, which also stays set on the returned stream.
pub fn connect(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    match proxy_for(host) {
        None => dial(host, port, timeout),
        Some(proxy) => through(&proxy, host, port, timeout),
    }
}

fn dial(host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    let mut last = Error::new(ErrorKind::NotFound, "no address for the host");
    for addr in (host.trim_matches(['[', ']']), port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                s.set_read_timeout(Some(timeout))?;
                s.set_write_timeout(Some(timeout))?;
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub(crate) fn through(proxy: &Proxy, host: &str, port: u16, timeout: Duration) -> Result<TcpStream> {
    let shake: fn(&mut TcpStream, &Proxy, &str, u16) -> Result<()> = match proxy.protocol() {
        ProxyProtocol::Http => http_connect,
        ProxyProtocol::Socks5 | ProxyProtocol::Socks5h => socks5,
        _ => return Err(Error::new(ErrorKind::Unsupported, "this kind of proxy isn't supported here")),
    };
    let mut s = dial(proxy.host(), proxy.port(), timeout)?;
    shake(&mut s, proxy, host, port)?;
    Ok(s)
}

fn refused(what: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::ConnectionRefused, format!("the proxy refused the connection ({what})"))
}

fn http_connect(s: &mut TcpStream, proxy: &Proxy, host: &str, port: u16) -> Result<()> {
    let auth = proxy.username().map_or(String::new(), |user| {
        let pair = format!("{user}:{}", proxy.password().unwrap_or_default());
        format!("Proxy-Authorization: Basic {}\r\n", base64::engine::general_purpose::STANDARD.encode(pair))
    });
    s.write_all(format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n{auth}\r\n").as_bytes())?;
    // One byte at a time: what follows the blank line belongs to the caller.
    let mut head = Vec::new();
    let mut byte = [0u8];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(refused("endless reply"));
        }
        s.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head);
    match head.split_whitespace().nth(1) {
        Some(code) if code.len() == 3 && code.starts_with('2') => Ok(()),
        code => Err(refused(code.unwrap_or("no status"))),
    }
}

fn socks5(s: &mut TcpStream, proxy: &Proxy, host: &str, port: u16) -> Result<()> {
    let short = |v: &str| u8::try_from(v.len()).map_err(|_| Error::new(ErrorKind::InvalidInput, "name too long"));
    let login = proxy.username().map(|u| (u, proxy.password().unwrap_or_default()));
    s.write_all(if login.is_some() { &[5, 2, 0, 2] } else { &[5, 1, 0] })?;
    let mut choice = [0u8; 2];
    s.read_exact(&mut choice)?;
    match (choice, login) {
        ([5, 0], _) => {}
        ([5, 2], Some((user, pass))) => {
            let mut m = vec![1, short(user)?];
            m.extend(user.as_bytes());
            m.push(short(pass)?);
            m.extend(pass.as_bytes());
            s.write_all(&m)?;
            let mut ok = [0u8; 2];
            s.read_exact(&mut ok)?;
            if ok[1] != 0 {
                return Err(refused("wrong login"));
            }
        }
        _ => return Err(refused("no shared sign-in method")),
    }
    // The name, not an address: the proxy looks it up.
    let mut m = vec![5, 1, 0, 3, short(host)?];
    m.extend(host.as_bytes());
    m.extend(port.to_be_bytes());
    s.write_all(&m)?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head)?;
    if head[1] != 0 {
        return Err(refused(format_args!("code {}", head[1])));
    }
    let addr_len = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut n = [0u8];
            s.read_exact(&mut n)?;
            usize::from(n[0])
        }
        _ => return Err(refused("bad reply")),
    };
    s.read_exact(&mut vec![0u8; addr_len + 2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    /// A one-shot proxy: for each step, reads that many bytes and answers.
    fn fake(steps: Vec<(usize, Vec<u8>)>) -> (u16, JoinHandle<Vec<Vec<u8>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            steps
                .into_iter()
                .map(|(n, reply)| {
                    let mut got = vec![0; n];
                    s.read_exact(&mut got).unwrap();
                    s.write_all(&reply).unwrap();
                    got
                })
                .collect()
        });
        (port, h)
    }

    const T: Duration = Duration::from_secs(5);

    fn rest(mut s: TcpStream) -> String {
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn http_proxy_leaves_the_servers_first_bytes_alone() {
        let want = "CONNECT chat.test:443 HTTP/1.1\r\nHost: chat.test:443\r\nProxy-Authorization: Basic dTpw\r\n\r\n";
        let (port, h) = fake(vec![(want.len(), b"HTTP/1.1 200 OK\r\nX: y\r\n\r\nhello".to_vec())]);
        let p = Proxy::new(&format!("http://u:p@127.0.0.1:{port}")).unwrap();
        assert_eq!(rest(through(&p, "chat.test", 443, T).unwrap()), "hello");
        assert_eq!(String::from_utf8_lossy(&h.join().unwrap()[0]), want);
    }

    #[test]
    fn http_proxy_refusal_is_an_error() {
        let n = "CONNECT chat.test:443 HTTP/1.1\r\nHost: chat.test:443\r\n\r\n".len();
        let (port, h) = fake(vec![(n, b"HTTP/1.1 502 Bad Gateway\r\n\r\n".to_vec())]);
        let p = Proxy::new(&format!("http://127.0.0.1:{port}")).unwrap();
        assert!(through(&p, "chat.test", 443, T).unwrap_err().to_string().contains("502"));
        h.join().unwrap();
    }

    #[test]
    fn socks_proxy_gets_the_host_name_and_login() {
        let mut ask = vec![5, 1, 0, 3, 9];
        ask.extend(b"chat.test");
        ask.extend([1, 187]);
        let (port, h) = fake(vec![
            (4, vec![5, 2]),
            (5, vec![1, 0]),
            (ask.len(), [&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0][..], b"hello"].concat()),
        ]);
        let p = Proxy::new(&format!("socks5h://u:p@127.0.0.1:{port}")).unwrap();
        assert_eq!(rest(through(&p, "chat.test", 443, T).unwrap()), "hello");
        let got = h.join().unwrap();
        assert_eq!(got[1], [1, 1, b'u', 1, b'p']);
        assert_eq!(got[2], ask);
    }
}
