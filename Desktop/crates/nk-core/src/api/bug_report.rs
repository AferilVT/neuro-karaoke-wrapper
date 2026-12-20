//! Bug reports from the app's "Report a bug" form. They go to the relay in `/bug-relay`, which
//! passes them on to the maintainers' Discord channel; the app never knows the webhook.
use crate::api::http::Client;
use crate::NkError;
use serde_json::{json, Value};

/// The relay's address (see /bug-relay/README.md). Not a secret. Empty: the app offers GitHub issues.
const RELAY_URL: &str = "https://nk-bug-relay.aferilgame.workers.dev/report";

/// The website's form has the same limit, and so does the relay.
pub const MAX_DESCRIPTION: usize = 2000;
pub const MAX_CONTACT: usize = 64;
/// Where reports go while there is no relay.
pub const ISSUES_URL: &str = "https://github.com/AferilVT/neuro-karaoke-wrapper/issues";

/// "Where did the bug occur?"
pub const AREAS: [&str; 8] =
    ["Player & sound", "Radio", "Listen Along", "Chat", "Library & sign-in", "Quiz", "Look & layout", "Other"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BugReport {
    pub area: String,
    pub description: String,
    /// How to reach the reporter; empty when they left it out.
    pub contact: String,
    pub version: String,
    pub system: String,
}

pub fn relay() -> Option<&'static str> {
    Some(RELAY_URL).filter(|u| !u.is_empty())
}

/// App version and system are all that is sent besides what the user typed.
pub fn system_info() -> String {
    let arch = std::env::consts::ARCH;
    match std::env::consts::OS {
        "linux" => {
            let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
            linux_info(&release, &session, arch)
        }
        "windows" => format!("Windows ({arch})"),
        "macos" => format!("macOS ({arch})"),
        other => format!("{other} ({arch})"),
    }
}

fn linux_info(os_release: &str, session: &str, arch: &str) -> String {
    let name = os_release
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|n| n.trim_matches('"'))
        .filter(|n| !n.is_empty())
        .unwrap_or("Linux");
    if session.is_empty() {
        format!("{name} ({arch})")
    } else {
        format!("{name} ({arch}, {session})")
    }
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn payload(r: &BugReport) -> Value {
    json!({
        "area": r.area,
        "description": clip(&r.description, MAX_DESCRIPTION),
        "contact": clip(&r.contact, MAX_CONTACT),
        "version": r.version,
        "system": clip(&r.system, 200),
    })
}

pub fn send(client: &Client, url: &str, report: &BugReport) -> Result<(), NkError> {
    client.post_json_with(url, &[], &payload(report)).map(drop)
}

/// What the form says when sending failed.
pub fn failure_text(e: &NkError) -> &'static str {
    match e {
        NkError::Http(429) => "Too many reports right now. Try again in a minute.",
        NkError::Http(400 | 404 | 405 | 410 | 413 | 415) => "This version can't send reports anymore. Try updating the app.",
        NkError::Network(_) => "Couldn't send the report. Check your connection.",
        _ => "Couldn't send the report. Try again later.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn report() -> BugReport {
        BugReport {
            area: "Radio".into(),
            description: "  It stops\nafter a song @everyone  ".into(),
            contact: String::new(),
            version: "1.2.3".into(),
            system: "TestOS (x86_64)".into(),
        }
    }

    /// Answers one request with `status` and gives back what was posted.
    fn serve(status: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", l.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let len = head
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap();
                    if body.len() >= len {
                        write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                        return body.to_owned();
                    }
                }
                assert!(n > 0, "request cut off");
            }
        });
        (url, t)
    }

    #[test]
    fn posts_what_the_relay_expects() {
        let (url, t) = serve("204 No Content");
        send(&Client::new(), &url, &report()).unwrap();
        let body: Value = serde_json::from_str(&t.join().unwrap()).unwrap();
        assert_eq!(
            body,
            json!({
                "area": "Radio",
                "description": "It stops\nafter a song @everyone",
                "contact": "",
                "version": "1.2.3",
                "system": "TestOS (x86_64)",
            })
        );
    }

    #[test]
    fn the_relay_address_is_a_relay_and_not_a_webhook() {
        if let Some(url) = relay() {
            assert!(url.starts_with("https://") && url.ends_with("/report") && !url.contains("discord"), "{url}");
        }
    }

    #[test]
    fn a_refused_report_is_an_error() {
        let (url, t) = serve("429 Too Many Requests");
        let e = send(&Client::new(), &url, &report()).unwrap_err();
        t.join().unwrap();
        assert_eq!(e, NkError::Http(429));
        assert!(failure_text(&e).contains("Too many"));
    }

    #[test]
    fn long_text_is_cut_by_characters() {
        let r = BugReport { description: "歌".repeat(3000), contact: "n".repeat(100), ..report() };
        let p = payload(&r);
        assert_eq!(p["description"].as_str().unwrap().chars().count(), MAX_DESCRIPTION);
        assert_eq!(p["contact"].as_str().unwrap().len(), MAX_CONTACT);
    }

    #[test]
    fn linux_info_names_the_distro_and_session() {
        assert_eq!(linux_info("NAME=x\nPRETTY_NAME=\"Arch Linux\"\n", "wayland", "x86_64"), "Arch Linux (x86_64, wayland)");
        assert_eq!(linux_info("", "", "x86_64"), "Linux (x86_64)");
    }
}
