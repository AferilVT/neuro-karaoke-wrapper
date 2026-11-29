//! Discord Rich Presence: "Listening to" the current song, sent to the local Discord app over its
//! IPC pipe (Windows `\\.\pipe\discord-ipc-N`, a Unix socket elsewhere). The protocol is small:
//! frames of `opcode (u32 LE), length (u32 LE), JSON`; a handshake, then `SET_ACTIVITY` commands.
//! One background thread owns the connection (see `start`).
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// The Electron app's Discord application (same name and image assets).
pub const CLIENT_ID: &str = "1464192200849100862";
const SITE_LABEL: &str = "Listen on Neuro Karaoke";
const SITE_URL: &str = "https://www.neurokaraoke.com/";
/// The application's own image asset, used when a song has no usable cover.
const APP_IMAGE: &str = "neurokaraoke";
const MAX_TEXT: usize = 128;
const MAX_IMAGE_URL: usize = 256;
/// Changes are gathered this long before one update goes out.
const GATHER: Duration = Duration::from_millis(750);
/// Discord allows 5 activity updates per 20 s.
const SPACING: Duration = Duration::from_secs(5);
/// How often to look for Discord again while it isn't running.
const RECONNECT: Duration = Duration::from_secs(30);
const MAX_FRAME: u32 = 64 * 1024;
/// The longest Discord gets to answer before the connection is given up.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;

/// What Discord shows. Times are Unix seconds; no end for the radio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub playing: bool,
    pub start_unix: Option<u64>,
    pub end_unix: Option<u64>,
}

pub fn frame(op: u32, json: &str) -> Vec<u8> {
    let mut f = Vec::with_capacity(8 + json.len());
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&(json.len() as u32).to_le_bytes());
    f.extend_from_slice(json.as_bytes());
    f
}

pub fn read_frame(r: &mut impl Read) -> io::Result<(u32, String)> {
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok((op, String::from_utf8_lossy(&body).into_owned()))
}

/// How many bytes are waiting to be read without blocking. `None`: unknown, and the pipe's own
/// read timeout keeps reads from blocking forever.
pub trait Available {
    fn available(&mut self) -> io::Result<Option<usize>>;
}

impl<T: Available + ?Sized> Available for Box<T> {
    fn available(&mut self) -> io::Result<Option<usize>> {
        (**self).available()
    }
}

fn wait_for<R: Available + ?Sized>(r: &mut R, n: usize, deadline: Instant) -> io::Result<()> {
    loop {
        match r.available()? {
            None => return Ok(()),
            Some(have) if have >= n => return Ok(()),
            Some(_) => {}
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "Discord didn't answer"));
        }
        std::thread::sleep(POLL.min(deadline - now));
    }
}

/// `read_frame`, but gives up (`TimedOut`) when no full frame arrives in time.
pub fn read_frame_within<R: Read + Available>(r: &mut R, timeout: Duration) -> io::Result<(u32, String)> {
    let deadline = Instant::now() + timeout;
    wait_for(r, 8, deadline)?;
    let mut head = [0u8; 8];
    r.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    wait_for(r, len as usize, deadline)?;
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok((op, String::from_utf8_lossy(&body).into_owned()))
}

pub fn handshake() -> String {
    json!({ "v": 1, "client_id": CLIENT_ID }).to_string()
}

/// Discord takes 2..=128 characters.
fn fit(s: &str) -> String {
    let s = s.trim();
    let n = s.chars().count();
    if n > MAX_TEXT {
        let mut cut: String = s.chars().take(MAX_TEXT - 1).collect();
        cut.push('…');
        cut
    } else if n < 2 {
        // A blank that Discord doesn't trim away.
        format!("{s}{}", "\u{2800}".repeat(2 - n))
    } else {
        s.to_owned()
    }
}

fn activity(p: &Presence) -> Value {
    let artist = if p.artist.trim().is_empty() { "Listening" } else { p.artist.trim() };
    let state = if p.playing { artist.to_owned() } else { format!("{artist} · Paused") };
    let image = p
        .cover_url
        .as_deref()
        .filter(|u| u.starts_with("https://") && u.len() <= MAX_IMAGE_URL)
        .unwrap_or(APP_IMAGE);
    let mut a = json!({
        "type": 2,
        "details": fit(&p.title),
        "state": fit(&state),
        "assets": {
            "large_image": image,
            "large_text": "Neuro Karaoke",
            "small_image": if p.playing { "play" } else { "pause" },
            "small_text": if p.playing { "Playing" } else { "Paused" },
        },
        "buttons": [{ "label": SITE_LABEL, "url": SITE_URL }],
        "instance": false,
    });
    // Discord has no paused clock: only a playing song shows times.
    if p.playing && (p.start_unix.is_some() || p.end_unix.is_some()) {
        let mut t = serde_json::Map::new();
        if let Some(s) = p.start_unix {
            t.insert("start".into(), s.into());
        }
        if let Some(e) = p.end_unix {
            t.insert("end".into(), e.into());
        }
        a["timestamps"] = Value::Object(t);
    }
    a
}

/// The `SET_ACTIVITY` command; `None` clears the activity.
pub fn activity_payload(p: Option<&Presence>, pid: u32, nonce: &str) -> String {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": p.map(activity) },
        "nonce": nonce,
    })
    .to_string()
}

/// How long to wait before sending: changes are gathered briefly, and sends are spaced out.
#[derive(Debug, Default, Clone)]
pub struct Pacer {
    last_sent: Option<Instant>,
}

impl Pacer {
    pub fn wait(&self, now: Instant) -> Duration {
        let spacing = self.last_sent.map_or(Duration::ZERO, |t| (t + SPACING).saturating_duration_since(now));
        spacing.max(GATHER)
    }

    pub fn sent(&mut self, at: Instant) {
        self.last_sent = Some(at);
    }
}

// ---- transport ----------------------------------------------------------------------------

trait Pipe: Read + Write + Available + Send {}
impl<T: Read + Write + Available + Send> Pipe for T {}

#[cfg(windows)]
struct WinPipe(std::fs::File);

#[cfg(windows)]
impl Read for WinPipe {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b)
    }
}

#[cfg(windows)]
impl Write for WinPipe {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

#[cfg(windows)]
impl Available for WinPipe {
    fn available(&mut self) -> io::Result<Option<usize>> {
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        extern "system" {
            fn PeekNamedPipe(
                pipe: *mut std::ffi::c_void,
                buf: *mut std::ffi::c_void,
                size: u32,
                read: *mut u32,
                avail: *mut u32,
                left: *mut u32,
            ) -> i32;
        }
        let mut avail = 0u32;
        // SAFETY: a valid pipe handle owned by `self.0`; no buffer is passed, only the count.
        let ok = unsafe {
            PeekNamedPipe(
                self.0.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut avail,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Some(avail as usize))
        }
    }
}

#[cfg(unix)]
impl Available for std::os::unix::net::UnixStream {
    fn available(&mut self) -> io::Result<Option<usize>> {
        // The socket's read timeout (set in `open_pipe`) bounds every read instead.
        Ok(None)
    }
}

#[cfg(windows)]
fn open_pipe() -> Option<Box<dyn Pipe>> {
    (0..10).find_map(|i| {
        std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}"))
            .ok()
            .map(|f| Box::new(WinPipe(f)) as Box<dyn Pipe>)
    })
}

#[cfg(unix)]
fn open_pipe() -> Option<Box<dyn Pipe>> {
    use std::os::unix::net::UnixStream;
    let bases: Vec<std::path::PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(Into::into))
        .chain(std::iter::once("/tmp".into()))
        .collect();
    // Flatpak and Snap Discord put the socket in a subfolder.
    let subs = ["", "app/com.discordapp.Discord", "snap.discord"];
    for base in &bases {
        for sub in subs {
            for i in 0..10 {
                if let Ok(s) = UnixStream::connect(base.join(sub).join(format!("discord-ipc-{i}"))) {
                    let _ = s.set_read_timeout(Some(REPLY_TIMEOUT));
                    let _ = s.set_write_timeout(Some(REPLY_TIMEOUT));
                    return Some(Box::new(s));
                }
            }
        }
    }
    None
}

#[cfg(not(any(windows, unix)))]
fn open_pipe() -> Option<Box<dyn Pipe>> {
    None
}

struct Conn {
    pipe: Box<dyn Pipe>,
    nonce: u64,
}

impl Conn {
    fn open() -> Option<Conn> {
        let mut pipe = open_pipe()?;
        pipe.write_all(&frame(OP_HANDSHAKE, &handshake())).ok()?;
        match read_frame_within(&mut pipe, REPLY_TIMEOUT) {
            Ok((OP_FRAME, _)) => Some(Conn { pipe, nonce: 0 }),
            _ => None,
        }
    }

    fn set(&mut self, p: Option<&Presence>) -> io::Result<()> {
        self.nonce += 1;
        let payload = activity_payload(p, std::process::id(), &self.nonce.to_string());
        self.pipe.write_all(&frame(OP_FRAME, &payload))?;
        match read_frame_within(&mut self.pipe, REPLY_TIMEOUT)? {
            (OP_CLOSE, _) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "Discord closed the pipe")),
            _ => Ok(()),
        }
    }
}

// ---- worker -------------------------------------------------------------------------------

enum Msg {
    Set(Option<Presence>),
    Stop,
}

/// Talks to Discord from its own thread. Dropping it (or `stop`) clears the activity.
pub struct Discord {
    tx: Sender<Msg>,
}

impl Discord {
    pub fn set(&self, p: Option<Presence>) {
        let _ = self.tx.send(Msg::Set(p));
    }

    /// Clears the activity and ends the thread.
    pub fn stop(&self) {
        let _ = self.tx.send(Msg::Stop);
    }
}

impl Drop for Discord {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start() -> Discord {
    let (tx, rx) = mpsc::channel::<Msg>();
    let _ = std::thread::Builder::new().name("nk-discord".into()).spawn(move || {
        let mut desired: Option<Presence> = None;
        let mut dirty = false;
        let mut conn: Option<Conn> = None;
        let mut pacer = Pacer::default();
        let mut next_try = Instant::now();
        loop {
            let now = Instant::now();
            let timeout = if !dirty {
                Duration::from_secs(3600)
            } else if conn.is_none() && now < next_try {
                (next_try - now).max(pacer.wait(now))
            } else {
                pacer.wait(now)
            };
            match rx.recv_timeout(timeout) {
                Ok(Msg::Set(p)) => {
                    if p != desired {
                        desired = p;
                        dirty = true;
                    }
                    continue;
                }
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => {
                    if let Some(c) = conn.as_mut() {
                        let _ = c.set(None);
                    }
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            if conn.is_none() {
                if desired.is_none() {
                    // Nothing to clear on a Discord we aren't connected to.
                    dirty = false;
                    continue;
                }
                if now < next_try {
                    continue;
                }
                conn = Conn::open();
                if conn.is_none() {
                    next_try = now + RECONNECT;
                    continue;
                }
            }
            if let Some(c) = conn.as_mut() {
                if c.set(desired.as_ref()).is_ok() {
                    dirty = false;
                    pacer.sent(Instant::now());
                } else {
                    // Discord went away: look for it again later.
                    conn = None;
                    next_try = Instant::now() + RECONNECT;
                }
            }
        }
    });
    Discord { tx }
}
