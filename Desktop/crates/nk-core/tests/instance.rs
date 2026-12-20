use nk_core::instance::{self, Message};
use std::path::PathBuf;
use std::time::Duration;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nk-instance-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.json"));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn forward_to_live_listener() {
    let path = temp("live");
    let (tx, rx) = std::sync::mpsc::channel();
    instance::listen(&path, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    assert!(instance::forward(&path, &Message::Link("neurokaraoke://auth?code=a&state=b".into())));
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        Message::Link("neurokaraoke://auth?code=a&state=b".into())
    );
    assert!(instance::forward(&path, &Message::Show));
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), Message::Show);
}

#[test]
fn stale_instance_file_is_ignored() {
    let path = temp("stale");
    // Bound then dropped: nothing listens on this port any more.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::fs::write(&path, format!(r#"{{"port":{port},"key":"00"}}"#)).unwrap();
    let t = std::time::Instant::now();
    assert!(!instance::forward(&path, &Message::Show));
    assert!(t.elapsed() < Duration::from_millis(400));
    assert!(!instance::forward(&temp("missing"), &Message::Show));
}

#[test]
fn wrong_key_is_refused() {
    let path = temp("key");
    let (tx, rx) = std::sync::mpsc::channel();
    instance::listen(&path, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["key"] = "ffff".into();
    let forged = temp("forged");
    std::fs::write(&forged, v.to_string()).unwrap();
    assert!(!instance::forward(&forged, &Message::Show));
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn only_app_links_are_accepted() {
    let path = temp("scheme");
    let (tx, rx) = std::sync::mpsc::channel();
    instance::listen(&path, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    assert!(!instance::forward(&path, &Message::Link("https://example.com".into())));
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn args_to_message() {
    let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(instance::message_for_args(&a(&["nk.exe"])), Message::Show);
    assert_eq!(
        instance::message_for_args(&a(&["nk.exe", "neurokaraoke://auth?code=x"])),
        Message::Link("neurokaraoke://auth?code=x".into())
    );
    assert_eq!(instance::message_for_args(&a(&["nk.exe", "--flag"])), Message::Show);
}

#[test]
fn quit_reaches_a_running_instance() {
    let path = temp("quit");
    let (tx, rx) = std::sync::mpsc::channel();
    instance::listen(&path, move |m| {
        let _ = tx.send(m);
    })
    .unwrap();
    assert!(instance::forward(&path, &Message::Quit));
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), Message::Quit);
}

#[test]
fn instance_file_names_the_running_exe() {
    let path = temp("exe");
    instance::listen(&path, |_| {}).unwrap();
    assert_eq!(instance::running_exe(&path), std::env::current_exe().ok());
    assert_eq!(instance::running_exe(&temp("none")), None);
}

#[test]
fn alive_only_while_someone_listens() {
    let path = temp("alive");
    assert!(!instance::alive(&path));
    instance::listen(&path, |_| {}).unwrap();
    assert!(instance::alive(&path));
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    std::fs::write(&path, format!(r#"{{"port":{port},"key":"00"}}"#)).unwrap();
    assert!(!instance::alive(&path), "stale file");
}

/// A running app that answers `ok` to one message and then exits; returns what it was told.
fn running_once(path: &std::path::Path, build: Option<&str>) -> std::thread::JoinHandle<String> {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut body = serde_json::json!({ "port": l.local_addr().unwrap().port(), "key": "k" });
    if let Some(b) = build {
        body["build"] = b.into();
    }
    nk_core::cache::write_atomic(path, body.to_string().as_bytes()).unwrap();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap();
        s.write_all(b"ok\n").unwrap();
        line
    })
}

#[test]
fn an_older_build_is_closed_so_the_new_one_can_start() {
    for (name, build) in [("other-build", Some("1-1")), ("no-build", None)] {
        let path = std::env::temp_dir().join(format!("nk-inst-{name}-{}.json", std::process::id()));
        let old = running_once(&path, build);
        assert!(instance::replace_other_build(&path, std::time::Duration::from_secs(5)));
        assert_eq!(old.join().unwrap(), "NK1 k quit\n");
        let _ = std::fs::remove_file(&path);
    }
}

#[test]
fn the_same_build_keeps_running() {
    let path = std::env::temp_dir().join(format!("nk-inst-same-{}.json", std::process::id()));
    let (tx, rx) = std::sync::mpsc::channel();
    instance::listen(&path, move |m| tx.send(m).unwrap()).unwrap();
    assert!(!instance::replace_other_build(&path, std::time::Duration::from_secs(1)));
    assert!(rx.try_recv().is_err(), "it was told nothing");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn with_nothing_running_there_is_nothing_to_replace() {
    let path = std::env::temp_dir().join("nk-inst-none.json");
    assert!(!instance::replace_other_build(&path, std::time::Duration::from_secs(1)));
}
