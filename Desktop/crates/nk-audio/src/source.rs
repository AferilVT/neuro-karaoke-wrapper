//! Streaming HTTP byte source for symphonia, with Range-based seeking.
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use symphonia::core::io::MediaSource;

type BodyReader = Box<dyn Read + Send>;

const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// Re-requests from the current position after a dropped/stalled connection, per read call.
const RESUME_ATTEMPTS: u32 = 2;

fn agent(url: &str) -> ureq::Agent {
    static AGENTS: OnceLock<nk_net::Agents> = OnceLock::new();
    AGENTS.get_or_init(|| nk_net::Agents::new(build_agent)).for_url(url)
}

fn build_agent(proxy: Option<nk_net::Proxy>) -> ureq::Agent {
    #[cfg(windows)]
    let provider = ureq::tls::TlsProvider::NativeTls;
    #[cfg(not(windows))]
    let provider = ureq::tls::TlsProvider::Rustls;
    // No global timeout: a song streams for minutes. Bound connect, first byte, and each read
    // (a stalled socket must not freeze the engine thread; reads only happen while playing).
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(READ_TIMEOUT))
        .user_agent(concat!("NeuroKaraoke-Desktop/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(provider)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .proxy(proxy)
        .build()
        .into()
}

pub struct HttpSource {
    url: String,
    /// Mutex only to satisfy `MediaSource: Sync`; never contended.
    reader: Mutex<BodyReader>,
    /// Absolute position in the file.
    pos: u64,
    len: Option<u64>,
    seekable: bool,
    /// Where the audio starts (past a skipped ID3v2 tag). Positions and lengths seen by the
    /// decoder are relative to it.
    base: u64,
}

struct Opened {
    reader: BodyReader,
    status: u16,
    total: Option<u64>,
}

fn request(url: &str, from: u64) -> Result<Opened, String> {
    let resp = agent(url)
        .get(url)
        .header("Range", &format!("bytes={from}-"))
        .call()
        .map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let total = match status {
        // "bytes 100-199/200"
        206 => header("content-range").and_then(|v| v.rsplit('/').next()?.parse().ok()),
        _ => header("content-length").and_then(|v| v.parse().ok()),
    };
    let reader: BodyReader = Box::new(resp.into_body().into_reader());
    Ok(Opened { reader, status, total })
}

impl HttpSource {
    pub fn open(url: &str) -> Result<Self, String> {
        let o = request(url, 0)?;
        Ok(Self {
            url: url.to_owned(),
            reader: Mutex::new(o.reader),
            pos: 0,
            len: o.total,
            seekable: o.status == 206,
            base: 0,
        })
    }

    /// Starts the stream past an ID3v2 tag, if the file opens with one. The format probe gives
    /// up after scanning 1 MB, and some songs carry a bigger tag (embedded cover art); jumping
    /// over it also saves downloading it. Without a tag, the header bytes are put back.
    pub fn skip_id3v2(&mut self) -> io::Result<()> {
        let mut head = Vec::with_capacity(10);
        self.reader().take(10).read_to_end(&mut head)?;
        self.pos += head.len() as u64;
        match id3v2_len(&head) {
            Some(tag) => {
                self.seek(SeekFrom::Start(tag))?;
                self.base = tag;
            }
            None => {
                let rest = std::mem::replace(self.reader(), Box::new(io::empty()));
                *self.reader() = Box::new(io::Cursor::new(head).chain(rest));
                self.pos = 0;
            }
        }
        Ok(())
    }

    fn reader(&mut self) -> &mut BodyReader {
        self.reader.get_mut().unwrap_or_else(|p| p.into_inner())
    }
}

impl HttpSource {
    /// Whether a short read means the connection died rather than the file ended.
    fn truncated(&self) -> bool {
        self.len.is_some_and(|len| self.pos < len)
    }

    /// Replaces the body reader with a fresh `Range: bytes={pos}-` request.
    fn resume(&mut self) -> io::Result<()> {
        let o = request(&self.url, self.pos).map_err(io::Error::other)?;
        if o.status != 206 {
            return Err(io::Error::other("server stopped honouring Range"));
        }
        *self.reader() = o.reader;
        Ok(())
    }
}

impl Read for HttpSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut attempt = 0;
        loop {
            let result = self.reader().read(buf);
            let dropped = match &result {
                Ok(0) => self.truncated(),
                Ok(_) => false,
                Err(e) => e.kind() != io::ErrorKind::Interrupted,
            };
            // A paused song's idle connection is often closed by the server; pick up where we were.
            if dropped && self.seekable && attempt < RESUME_ATTEMPTS {
                attempt += 1;
                if self.resume().is_ok() {
                    continue;
                }
            }
            let n = result?;
            self.pos += n as u64;
            return Ok(n);
        }
    }
}

impl Seek for HttpSource {
    /// Positions are relative to `base` (the audio's start); the requests use absolute ones.
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => n.checked_add(self.base),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => self.len.and_then(|l| l.checked_add_signed(d)),
        }
        .filter(|&t| t >= self.base)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"))?;
        self.seek_abs(target).map(|abs| abs - self.base)
    }
}

impl HttpSource {
    fn seek_abs(&mut self, target: u64) -> io::Result<u64> {
        if target == self.pos {
            return Ok(target);
        }
        // At or past the end there is nothing to fetch (and servers answer that Range with 416);
        // MP4 probing does this to find the end. Reads then return EOF.
        if self.seekable && self.len.is_some_and(|len| target >= len) {
            *self.reader() = Box::new(io::empty());
            self.pos = target;
            return Ok(target);
        }
        if self.seekable {
            let o = request(&self.url, target).map_err(io::Error::other)?;
            if o.status != 206 {
                return Err(io::Error::other("server stopped honouring Range"));
            }
            *self.reader() = o.reader;
            self.pos = target;
        } else if target > self.pos {
            let skip = target - self.pos;
            let copied = io::copy(&mut self.reader().take(skip), &mut io::sink())?;
            self.pos += copied;
            if copied < skip {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "seek past end"));
            }
        } else {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "server does not support Range"));
        }
        Ok(self.pos)
    }
}

impl MediaSource for HttpSource {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.len.map(|l| l.saturating_sub(self.base))
    }
}

/// The length of the ID3v2 tag (header, body and any footer) that `head`, a file's first 10
/// bytes, starts, or `None` when it doesn't start one.
pub fn id3v2_len(head: &[u8]) -> Option<u64> {
    let h = head.get(..10)?;
    if &h[..3] != b"ID3" || !(2..=4).contains(&h[3]) || h[6..10].iter().any(|&b| b & 0x80 != 0) {
        return None;
    }
    let size = h[6..10].iter().fold(0u64, |n, &b| (n << 7) | u64::from(b));
    let footer = if h[3] == 4 && h[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + size + footer)
}
