//! Bug reports from the app's "Report a bug" form, posted to the maintainers' Discord channel.
use crate::api::http::Client;
use crate::NkError;
use serde_json::{json, Value};

/// The website's form has the same limit.
pub const MAX_DESCRIPTION: usize = 2000;
pub const MAX_CONTACT: usize = 64;
/// Where reports go when this build has no webhook.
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

/// The webhook built into this app, if any (see build.rs).
pub fn webhook() -> Option<&'static str> {
    static URL: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    URL.get_or_init(|| unscramble(env!("NK_BUG_WEBHOOK_BUILT")).filter(|u| u.starts_with("https://"))).as_deref()
}

/// Undoes build.rs; `mask` is the same function there.
fn unscramble(hex: &str) -> Option<String> {
    let bytes = hex
        .as_bytes()
        .chunks(2)
        .enumerate()
        .map(|(i, pair)| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok().map(|b| b ^ mask(i)))
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

fn mask(i: usize) -> u8 {
    (i as u8).wrapping_mul(167).wrapping_add(91) ^ (i as u8).rotate_left(3)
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
    let mut fields = vec![
        json!({ "name": "Where", "value": r.area, "inline": true }),
        json!({ "name": "Version", "value": r.version, "inline": true }),
        json!({ "name": "System", "value": clip(&r.system, 200), "inline": true }),
    ];
    let contact = clip(&r.contact, MAX_CONTACT);
    if !contact.is_empty() {
        fields.push(json!({ "name": "Discord name", "value": contact, "inline": true }));
    }
    json!({
        "username": "Neuro Karaoke bug reports",
        // Nothing a user types may ping anyone.
        "allowed_mentions": { "parse": [] },
        "embeds": [{
            "title": "Bug report (desktop app)",
            "description": clip(&r.description, MAX_DESCRIPTION),
            "color": 0x00D4FF,
            "fields": fields,
        }],
    })
}

pub fn send(client: &Client, url: &str, report: &BugReport) -> Result<(), NkError> {
    client.post_json_with(url, &[], &payload(report)).map(drop)
}

/// What the form says when sending failed. Never the raw error: it can carry the webhook address.
pub fn failure_text(e: &NkError) -> &'static str {
    match e {
        NkError::Http(429) => "Too many reports right now. Try again in a minute.",
        NkError::Http(401 | 403 | 404) => "This version can't send reports anymore. Try updating the app.",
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
    fn posts_the_report_without_pings() {
        let (url, t) = serve("204 No Content");
        send(&Client::new(), &url, &report()).unwrap();
        let body: Value = serde_json::from_str(&t.join().unwrap()).unwrap();
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        let embed = &body["embeds"][0];
        assert_eq!(embed["description"], "It stops\nafter a song @everyone");
        let names: Vec<_> = embed["fields"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Where", "Version", "System"], "no contact field when it was left out");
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
    fn failures_never_show_the_address() {
        let e = NkError::Network("https://discord.com/api/webhooks/1/secret refused".into());
        assert!(!failure_text(&e).contains("discord"));
    }

    #[test]
    fn the_scrambled_address_comes_back_whole() {
        let url = format!("https://example.com/{}", "a-Z_9".repeat(60));
        let hex: String = url.bytes().enumerate().map(|(i, b)| format!("{:02x}", b ^ mask(i))).collect();
        assert!(!hex.contains("example"));
        assert_eq!(unscramble(&hex), Some(url));
        // The address this build was given, if any, must survive build.rs.
        let built = env!("NK_BUG_WEBHOOK_BUILT");
        assert_eq!(webhook().is_some(), !built.is_empty());
        assert_eq!(unscramble("zz"), None);
    }

    #[test]
    fn long_text_is_cut_by_characters() {
        let r = BugReport { description: "歌".repeat(3000), contact: "n".repeat(100), ..report() };
        let p = payload(&r);
        assert_eq!(p["embeds"][0]["description"].as_str().unwrap().chars().count(), MAX_DESCRIPTION);
        assert_eq!(p["embeds"][0]["fields"][3]["value"].as_str().unwrap().len(), MAX_CONTACT);
    }

    #[test]
    fn linux_info_names_the_distro_and_session() {
        assert_eq!(linux_info("NAME=x\nPRETTY_NAME=\"Arch Linux\"\n", "wayland", "x86_64"), "Arch Linux (x86_64, wayland)");
        assert_eq!(linux_info("", "", "x86_64"), "Linux (x86_64)");
    }
}
