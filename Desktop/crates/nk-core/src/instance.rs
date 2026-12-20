//! One running app per user. The first instance listens on a random `127.0.0.1` port and writes
//! `{port, key, exe, build}` to the instance file; a later launch (a second double-click, or the browser
//! opening a `neurokaraoke://` link) sends its message there and exits.
//!
//! Wire format, one line: `NK1 <key> show` or `NK1 <key> link <url>`; the listener answers `ok`.
use crate::cache::write_private;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEME: &str = "neurokaraoke://";
const MAX_LINE: u64 = 4096;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);
const READ_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Bring the window forward.
    Show,
    /// A `neurokaraoke://` link to handle (Discord sign-in callback).
    Link(String),
    /// Close (the uninstaller asks before removing the files).
    Quit,
}

/// What this launch should tell a running instance: the link it was started with, if any.
pub fn message_for_args(args: &[String]) -> Message {
    match args.get(1) {
        Some(a) if a.starts_with(SCHEME) => Message::Link(a.clone()),
        _ => Message::Show,
    }
}

fn encode(key: &str, msg: &Message) -> String {
    match msg {
        Message::Show => format!("NK1 {key} show\n"),
        Message::Link(url) => format!("NK1 {key} link {url}\n"),
        Message::Quit => format!("NK1 {key} quit\n"),
    }
}

/// The message in `line`, if it carries `key` and is well formed. Links must use our scheme.
fn decode(line: &str, key: &str) -> Option<Message> {
    let mut parts = line.trim_end_matches(['\r', '\n']).splitn(4, ' ');
    if parts.next()? != "NK1" || parts.next()? != key {
        return None;
    }
    match (parts.next()?, parts.next()) {
        ("show", None) => Some(Message::Show),
        ("quit", None) => Some(Message::Quit),
        ("link", Some(url)) if url.starts_with(SCHEME) && !url.contains(char::is_whitespace) => {
            Some(Message::Link(url.to_owned()))
        }
        _ => None,
    }
}

fn read_file(path: &Path) -> Option<(u16, String)> {
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let port = u16::try_from(v.get("port")?.as_u64()?).ok()?;
    Some((port, v.get("key")?.as_str()?.to_owned()))
}

/// The exe the instance named in `path` runs from (it may have exited since).
pub fn running_exe(path: &Path) -> Option<PathBuf> {
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    v.get("exe")?.as_str().filter(|s| !s.is_empty()).map(PathBuf::from)
}

/// Tells one build of the app from another, even at the same path and version: the size and date
/// of the exe this process was started from. Empty when they can't be read.
fn build_id() -> String {
    let meta = std::env::current_exe().and_then(std::fs::metadata);
    let id = meta.and_then(|m| {
        let at = m.modified()?.duration_since(std::time::UNIX_EPOCH).map_err(std::io::Error::other)?;
        Ok(format!("{}-{}", m.len(), at.as_secs()))
    });
    id.unwrap_or_default()
}

/// Whether the instance named in `path` is another build than this one, such as the old app still
/// running after a package update. Versions before this check didn't name theirs: also another.
fn is_other_build(path: &Path) -> bool {
    let ours = build_id();
    let theirs = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let theirs = theirs.as_ref().and_then(|v| v.get("build")?.as_str()).unwrap_or_default();
    !ours.is_empty() && ours != theirs
}

/// If another build is running, asks it to close and waits up to `timeout` until it has. True
/// once it is gone, so this one can start in its place.
pub fn replace_other_build(path: &Path, timeout: Duration) -> bool {
    if !is_other_build(path) || !forward(path, &Message::Quit) {
        return false;
    }
    let until = std::time::Instant::now() + timeout;
    while alive(path) {
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// True while the instance named in `path` accepts connections (nothing is sent).
pub fn alive(path: &Path) -> bool {
    read_file(path).is_some_and(|(port, _)| {
        TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), CONNECT_TIMEOUT).is_ok()
    })
}

/// Hands `msg` to the instance named in `path`. True only if it answered `ok`.
pub fn forward(path: &Path, msg: &Message) -> bool {
    let Some((port, key)) = read_file(path) else { return false };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) else { return false };
    let _ = stream.set_read_timeout(Some(REPLY_TIMEOUT));
    let _ = stream.set_write_timeout(Some(REPLY_TIMEOUT));
    if stream.write_all(encode(&key, msg).as_bytes()).is_err() {
        return false;
    }
    let mut reply = [0u8; 3];
    let mut got = 0;
    while got < reply.len() {
        match stream.read(&mut reply[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    &reply[..got] == b"ok\n"
}

fn random_key() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn serve(stream: TcpStream, key: &str, on_message: &dyn Fn(Message)) {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
    let Ok(read_half) = stream.try_clone() else { return };
    let mut line = String::new();
    if BufReader::new(read_half).take(MAX_LINE).read_line(&mut line).is_err() || !line.ends_with('\n') {
        return;
    }
    if let Some(msg) = decode(&line, key) {
        let mut stream = stream;
        let _ = stream.write_all(b"ok\n");
        on_message(msg);
    }
}

/// Becomes the running instance: binds a loopback port, writes the instance file and serves
/// messages on one background thread for the life of the process.
pub fn listen(path: &Path, on_message: impl Fn(Message) + Send + 'static) -> std::io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let key = random_key();
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let body = json!({ "port": port, "key": key, "exe": exe, "build": build_id() }).to_string();
    // The key lets a program hand links to this copy, so it is nobody else's business.
    write_private(path, body.as_bytes()).map_err(|e| std::io::Error::other(e.to_string()))?;
    std::thread::Builder::new().name("nk-instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            serve(stream, &key, &on_message);
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_format() {
        assert_eq!(decode(&encode("k", &Message::Show), "k"), Some(Message::Show));
        let link = Message::Link("neurokaraoke://auth?code=a".into());
        assert_eq!(decode(&encode("k", &link), "k"), Some(link));
        assert_eq!(decode("NK1 k show extra\n", "k"), None);
        assert_eq!(decode("NK1 k link neurokaraoke://a b\n", "k"), None);
        assert_eq!(decode("NK2 k show\n", "k"), None);
    }
}
