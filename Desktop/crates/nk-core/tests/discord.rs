use nk_core::discord::{activity_payload, frame, handshake, read_frame, Pacer, Presence, CLIENT_ID};
use serde_json::Value;
use std::time::{Duration, Instant};

fn song() -> Presence {
    Presence {
        title: "Mz. Hyde".into(),
        artist: "Neuro".into(),
        cover_url: Some("https://images.neurokaraoke.com/covers/a.jpg".into()),
        playing: true,
        start_unix: Some(1_000),
        end_unix: Some(1_200),
    }
}

fn activity(p: Option<&Presence>) -> Value {
    let v: Value = serde_json::from_str(&activity_payload(p, 42, "n1")).unwrap();
    assert_eq!(v["cmd"], "SET_ACTIVITY");
    assert_eq!(v["nonce"], "n1");
    assert_eq!(v["args"]["pid"], 42);
    v["args"]["activity"].clone()
}

#[test]
fn frames_are_opcode_length_json() {
    let f = frame(1, "{}");
    assert_eq!(f, [1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
    let mut r = std::io::Cursor::new(frame(1, r#"{"evt":"READY"}"#));
    assert_eq!(read_frame(&mut r).unwrap(), (1, r#"{"evt":"READY"}"#.to_owned()));
    assert!(read_frame(&mut std::io::Cursor::new(vec![1, 0, 0])).is_err(), "cut-off header");
}

#[test]
fn handshake_names_the_app() {
    let v: Value = serde_json::from_str(&handshake()).unwrap();
    assert_eq!(v["v"], 1);
    assert_eq!(v["client_id"], CLIENT_ID);
    assert_eq!(CLIENT_ID, "1464192200849100862", "the Electron app's Discord application");
}

#[test]
fn playing_song_shows_as_listening_with_times_and_cover() {
    let a = activity(Some(&song()));
    assert_eq!(a["type"], 2, "Listening to");
    assert_eq!(a["details"], "Mz. Hyde");
    assert_eq!(a["state"], "Neuro");
    assert_eq!(a["timestamps"]["start"], 1_000);
    assert_eq!(a["timestamps"]["end"], 1_200);
    assert_eq!(a["assets"]["large_image"], "https://images.neurokaraoke.com/covers/a.jpg");
    assert_eq!(a["assets"]["large_text"], "Neuro Karaoke");
    assert_eq!(a["assets"]["small_image"], "play");
    assert_eq!(a["buttons"][0]["label"], "Listen on Neuro Karaoke");
    assert_eq!(a["buttons"][0]["url"], "https://www.neurokaraoke.com/");
}

#[test]
fn paused_song_has_no_clock() {
    let p = Presence { playing: false, ..song() };
    let a = activity(Some(&p));
    assert_eq!(a["state"], "Neuro · Paused");
    assert!(a.get("timestamps").is_none());
    assert_eq!(a["assets"]["small_image"], "pause");
}

#[test]
fn odd_values_are_made_acceptable() {
    // No cover (or not https): the app's own image. No artist: "Listening". Discord wants 2..=128
    // characters in details and state.
    let p = Presence { title: "X".into(), artist: String::new(), cover_url: Some("http://a/b.jpg".into()), end_unix: None, ..song() };
    let a = activity(Some(&p));
    assert_eq!(a["assets"]["large_image"], "neurokaraoke");
    assert_eq!(a["state"], "Listening");
    assert_eq!(a["details"].as_str().unwrap().chars().count(), 2);
    assert_eq!(a["timestamps"]["start"], 1_000);
    assert!(a["timestamps"].get("end").is_none(), "radio: no end");
    let long = Presence { title: "あ".repeat(300), ..song() };
    let d = activity(Some(&long))["details"].as_str().unwrap().to_owned();
    assert_eq!(d.chars().count(), 128);
    assert!(d.ends_with('…'));
}

#[test]
fn nothing_loaded_clears_the_activity() {
    assert!(activity(None).is_null());
}

#[test]
fn pacer_gathers_changes_and_spaces_sends() {
    let t0 = Instant::now();
    let mut p = Pacer::default();
    // First change: wait the gathering delay.
    assert_eq!(p.wait(t0), Duration::from_millis(750));
    p.sent(t0 + Duration::from_millis(750));
    // Right after a send: wait out the 5 s spacing.
    assert_eq!(p.wait(t0 + Duration::from_secs(1)), Duration::from_millis(4750));
    // Long after: just the gathering delay again.
    assert_eq!(p.wait(t0 + Duration::from_secs(60)), Duration::from_millis(750));
}

/// A pipe whose other end never answers (Discord frozen or still starting).
struct Silent;
impl std::io::Read for Silent {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        panic!("must not block in read when nothing is waiting");
    }
}
impl nk_core::discord::Available for Silent {
    fn available(&mut self) -> std::io::Result<Option<usize>> {
        Ok(Some(0))
    }
}

#[test]
fn a_reply_that_never_comes_times_out() {
    let t = Instant::now();
    let e = nk_core::discord::read_frame_within(&mut Silent, Duration::from_millis(200)).unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
    assert!(t.elapsed() < Duration::from_secs(2));
}

/// Bytes already waiting: read as usual.
struct Ready(std::io::Cursor<Vec<u8>>);
impl std::io::Read for Ready {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(b)
    }
}
impl nk_core::discord::Available for Ready {
    fn available(&mut self) -> std::io::Result<Option<usize>> {
        Ok(Some(self.0.get_ref().len() - self.0.position() as usize))
    }
}

#[test]
fn a_waiting_reply_is_read() {
    let mut p = Ready(std::io::Cursor::new(frame(1, r#"{"evt":"READY"}"#)));
    let got = nk_core::discord::read_frame_within(&mut p, Duration::from_millis(200)).unwrap();
    assert_eq!(got.0, 1);
}
