//! Where this copy runs from, and swapping a downloaded file in for it. See `nk_core::update`
//! for finding and checking the release.
use nk_core::update::Target;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub target: Target,
    /// The app can replace `file` itself; otherwise it only offers the release page.
    pub self_update: bool,
    /// What an update replaces.
    pub file: PathBuf,
}

/// `os` is `std::env::consts::OS`. `windows_installed`: this is the installed Windows copy.
pub fn detect(os: &str, exe: &Path, appimage: Option<&OsStr>, home: Option<&Path>, windows_installed: bool) -> Install {
    let here = |target, self_update| Install { target, self_update, file: exe.to_path_buf() };
    match os {
        "windows" => here(Target::Windows, windows_installed),
        "macos" => here(Target::Mac, false),
        _ => match appimage.filter(|a| !a.is_empty()) {
            Some(image) => Install { target: Target::AppImage, self_update: true, file: PathBuf::from(image) },
            None if home.is_some_and(|h| exe == h.join(".local/bin/neurokaraoke")) => here(Target::LinuxBinary, true),
            None => here(Target::LinuxPackage, false),
        },
    }
}

/// Flatpak and Nix packages declare the `neurokaraoke://` handler themselves; a per-user entry
/// written from inside them would not work (sandbox) or would go stale (store path).
pub fn package_handles_links(exe: &Path, flatpak: bool) -> bool {
    flatpak || exe.starts_with("/nix/store")
}

fn with_suffix(file: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(file.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Where the new file is downloaded: beside `file`, so renaming it over is one step.
pub fn staged_path(file: &Path) -> PathBuf {
    with_suffix(file, ".download")
}

/// Puts `staged` where `file` is. The old one is renamed aside first (Windows lets a running exe
/// be renamed, not overwritten) and put back if the new one can't take its place.
pub fn swap(staged: &Path, file: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("couldn't replace the app: {e}");
    if !staged.is_file() {
        return Err("the downloaded file is missing".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    let old = with_suffix(file, ".old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(file, &old).map_err(fail)?;
    std::fs::rename(staged, file).map_err(|e| {
        let _ = std::fs::rename(&old, file);
        fail(e)
    })
}

/// Removes what an earlier update left beside `file` (the old copy can only go once it has
/// stopped running).
pub fn cleanup(file: &Path) {
    for suffix in [".old", ".download", ".download.part"] {
        let _ = std::fs::remove_file(with_suffix(file, suffix));
    }
}
