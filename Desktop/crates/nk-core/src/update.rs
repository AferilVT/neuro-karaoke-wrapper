//! Finding a newer release on GitHub and checking what was downloaded. The UI asks before
//! anything is installed; see `nk_logic::update` for the swap.
use crate::api::http::Client;
use crate::NkError;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The releases the app updates from (newest first, as GitHub lists them).
pub const FEED_URL: &str = "https://api.github.com/repos/AferilVT/neuro-karaoke-wrapper/releases?per_page=15";

const SUMS_NAME: &str = "SHA256SUMS";

/// A plain `x.y.z` release number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// `1.9.1` or `v1.9.1`. Anything else (suffixes, other tags) is None.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.').map(|p| {
            p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse::<u32>().ok()).flatten()
        });
        let v = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(v)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// The kind of install, which decides the release file that belongs to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Windows,
    AppImage,
    /// The bare binary, for the tarball install in `~/.local/bin`.
    LinuxBinary,
    /// A `.deb`, `.rpm` or Arch package (only offered as a download page).
    LinuxPackage,
    Mac,
}

impl Target {
    /// The release file's name. It carries no version: the website links to these names.
    /// `arch` is `std::env::consts::ARCH`; only the Linux files differ by it.
    pub fn asset_name(&self, arch: &str) -> &'static str {
        let arm = arch == "aarch64";
        match self {
            Target::Windows => "Neuro.Karaoke.Setup.exe",
            Target::Mac => "Neuro.Karaoke.Player.Setup.dmg",
            Target::AppImage if arm => "Neuro.Karaoke.Player-arm64.AppImage",
            Target::AppImage => "Neuro.Karaoke.Player-x86_64.AppImage",
            Target::LinuxBinary if arm => "Neuro.Karaoke.Player-arm64.bin",
            Target::LinuxBinary => "Neuro.Karaoke.Player-x86_64.bin",
            Target::LinuxPackage if arm => "Neuro.Karaoke.Player-arm64.deb",
            Target::LinuxPackage => "Neuro.Karaoke.Player-x86_64.deb",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The release's web page.
    pub page_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: Option<String>,
}

/// The highest published release newer than `current` that has a file for `target`.
/// A reply that isn't a list (such as a rate-limit message) is an error.
pub fn pick(feed: &Value, current: Version, target: Target) -> Result<Option<Release>, NkError> {
    let list = feed.as_array().ok_or_else(|| NkError::Parse("the release list isn't a list".into()))?;
    Ok(list.iter().filter_map(|r| candidate(r, current, target)).max_by_key(|r| r.version))
}

fn candidate(r: &Value, current: Version, target: Target) -> Option<Release> {
    let flag = |key: &str| r.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("draft") || flag("prerelease") {
        return None;
    }
    let version = Version::parse(r.get("tag_name")?.as_str()?).filter(|v| *v > current)?;
    let assets = r.get("assets")?.as_array()?;
    let url_of = |name: &str| {
        assets
            .iter()
            .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
            .and_then(|a| a.get("browser_download_url")?.as_str())
            .map(str::to_owned)
    };
    let asset_name = target.asset_name(std::env::consts::ARCH);
    Some(Release {
        version,
        page_url: r.get("html_url").and_then(Value::as_str).unwrap_or_default().to_owned(),
        asset_url: url_of(asset_name)?,
        sums_url: url_of(SUMS_NAME),
        asset_name: asset_name.to_owned(),
    })
}

/// The SHA-256 (lower-case hex) that a `sha256sum` listing gives for exactly `file_name`.
pub fn expected_sha256(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim_end().split_once(' ')?;
        let name = name.strip_prefix([' ', '*']).unwrap_or(name);
        (name == file_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Hashes what is written on its way to the file.
struct Hashing<W> {
    inner: W,
    hash: Sha256,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Downloads `url` to `dest`, which only appears if the whole file arrived and its SHA-256 is
/// `expected`. Until then the bytes are in `<dest>.part`, removed on any failure.
pub fn download_verified(
    client: &Client,
    url: &str,
    dest: &Path,
    expected: &str,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), NkError> {
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let io_err = |e: io::Error| NkError::Io(e.to_string());
    let result = std::fs::File::create(&part).map_err(io_err).and_then(|file| {
        let mut out = Hashing { inner: file, hash: Sha256::new() };
        client.download(url, &mut out, progress)?;
        out.inner.sync_all().map_err(io_err)?;
        let got: String = out.hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        drop(out.inner);
        if got != expected.to_ascii_lowercase() {
            return Err(NkError::Verify("the download's checksum doesn't match the release".into()));
        }
        std::fs::rename(&part, dest).map_err(io_err)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}
