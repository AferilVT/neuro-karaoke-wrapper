//! Installing this exe per user (no admin): where it goes, the Apps & features entry, and
//! finding the Electron app it replaces. The Windows side effects live in `platform`.
use std::path::{Path, PathBuf};

pub const EXE_NAME: &str = "NeuroKaraoke.exe";
pub const DISPLAY_NAME: &str = "Neuro Karaoke Player";
/// Our key under `...\CurrentVersion\Uninstall` (HKCU).
pub const UNINSTALL_KEY_NAME: &str = "NeuroKaraoke";
pub const PUBLISHER: &str = "NeuroKaraoke";

/// `%LOCALAPPDATA%\Programs\NeuroKaraoke`.
pub fn install_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join("Programs").join("NeuroKaraoke")
}

pub fn installed_exe(dir: &Path) -> PathBuf {
    dir.join(EXE_NAME)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    /// This is the installed copy.
    Installed = 0,
    NotInstalled = 1,
    /// Installed, but this is another copy (a download or a dev build).
    OtherCopy = 2,
    /// Not a platform the installer supports.
    Unsupported = 3,
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Same file path, ignoring case and slash style (Windows).
pub fn same_path(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

pub fn state(current_exe: &Path, installed_exe: &Path, installed_exists: bool) -> InstallState {
    if same_path(current_exe, installed_exe) {
        InstallState::Installed
    } else if installed_exists {
        InstallState::OtherCopy
    } else {
        InstallState::NotInstalled
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
}

/// The values of our Apps & features entry.
pub fn uninstall_values(exe: &Path, version: &str, exe_bytes: u64) -> Vec<(&'static str, RegValue)> {
    let exe_s = exe.display().to_string();
    let kb = exe_bytes.div_ceil(1024).min(u32::MAX as u64) as u32;
    vec![
        ("DisplayName", RegValue::Str(DISPLAY_NAME.into())),
        ("DisplayVersion", RegValue::Str(version.into())),
        ("Publisher", RegValue::Str(PUBLISHER.into())),
        ("DisplayIcon", RegValue::Str(exe_s.clone())),
        ("InstallLocation", RegValue::Str(exe.parent().map(|p| p.display().to_string()).unwrap_or_default())),
        ("UninstallString", RegValue::Str(format!("\"{exe_s}\" --uninstall"))),
        ("EstimatedSize", RegValue::Dword(kb)),
        ("NoModify", RegValue::Dword(1)),
        ("NoRepair", RegValue::Dword(1)),
    ]
}

/// One `...\Uninstall\<key>` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallEntry {
    pub key: String,
    pub display_name: String,
    pub uninstall: String,
    pub quiet_uninstall: String,
}

/// The Electron "Neuro Karaoke Player" (any version), never one of ours: not our key (nor the
/// test key) and not an entry that runs one of our exes' `--uninstall`.
pub fn find_replaceable(entries: &[UninstallEntry]) -> Option<&UninstallEntry> {
    let ours = |e: &UninstallEntry| {
        e.key.starts_with(UNINSTALL_KEY_NAME) || e.uninstall.contains("--uninstall") || e.quiet_uninstall.contains("--uninstall")
    };
    entries.iter().find(|e| {
        !ours(e)
            && e.display_name.starts_with(DISPLAY_NAME)
            && !(e.quiet_uninstall.is_empty() && e.uninstall.is_empty())
    })
}

/// `"C:\a b\x.exe" /S` -> (`C:\a b\x.exe`, [`/S`]). None for an empty or broken line.
pub fn split_command(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    let (prog, rest) = if let Some(inner) = line.strip_prefix('"') {
        let end = inner.find('"')?;
        (inner[..end].to_owned(), &inner[end + 1..])
    } else {
        let end = line.find(' ').unwrap_or(line.len());
        (line[..end].to_owned(), &line[end..])
    };
    if prog.is_empty() {
        return None;
    }
    Some((prog, rest.split_whitespace().map(str::to_owned).collect()))
}

/// Apps & features starts us with `--uninstall`.
pub fn wants_uninstall(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a == "--uninstall")
}

/// Install (or replace the installed copy with this one): not from the installed copy itself.
pub fn can_install(state: InstallState) -> bool {
    matches!(state, InstallState::NotInstalled | InstallState::OtherCopy)
}

/// Folders `--uninstall` deletes: the install folder, plus the data folders when asked. A test
/// install (`NK_INSTALL_ROOT`) never touches the real data folders.
pub fn removal_dirs(install_dir: &Path, data_dirs: &[PathBuf], remove_data: bool, test_mode: bool) -> Vec<PathBuf> {
    let mut dirs = vec![install_dir.to_path_buf()];
    if remove_data && !test_mode {
        dirs.extend(data_dirs.iter().cloned());
    }
    dirs
}
