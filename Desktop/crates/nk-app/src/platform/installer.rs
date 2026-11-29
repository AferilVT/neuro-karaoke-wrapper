//! Windows install / uninstall of this exe for the current user. `NK_INSTALL_ROOT` (tests and
//! manual checks) moves everything (folder, shortcuts, Apps & features key) into that folder
//! and a separate key, and never touches the browser link or another app.
use super::windows as win;
use crate::install::{self, InstallState, UninstallEntry};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct Target {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub key: String,
    /// Test mode: shortcuts go here instead of the Start menu and the desktop.
    pub test_root: Option<PathBuf>,
}

pub fn target() -> Option<Target> {
    if let Some(root) = std::env::var_os("NK_INSTALL_ROOT").filter(|r| !r.is_empty()).map(PathBuf::from) {
        let dir = install::install_dir(&root);
        return Some(Target {
            exe: install::installed_exe(&dir),
            dir,
            key: format!("{}Test", install::UNINSTALL_KEY_NAME),
            test_root: Some(root),
        });
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let dir = install::install_dir(&local);
    Some(Target { exe: install::installed_exe(&dir), dir, key: install::UNINSTALL_KEY_NAME.to_owned(), test_root: None })
}

pub fn state(t: &Target) -> InstallState {
    let Ok(current) = std::env::current_exe() else { return InstallState::NotInstalled };
    install::state(&current, &t.exe, t.exe.exists() && win::uninstall_entry_exists(&t.key))
}

/// The Electron app this replaces, if it is installed.
pub fn replaceable() -> Option<UninstallEntry> {
    install::find_replaceable(&win::uninstall_entries()).cloned()
}

/// Runs the Electron app's silent uninstaller and waits (up to `timeout`) until its Apps &
/// features entry is gone. Its desktop shortcut shares our name, so this runs before ours exist.
pub fn remove_replaced(e: &UninstallEntry, timeout: Duration) -> Result<(), String> {
    let line = if e.quiet_uninstall.is_empty() { &e.uninstall } else { &e.quiet_uninstall };
    let (prog, args) = install::split_command(line).ok_or("its uninstaller can't be found")?;
    Command::new(&prog).args(&args).spawn().map_err(|err| start_error(&err))?;
    let until = Instant::now() + timeout;
    while Instant::now() < until {
        if !win::uninstall_entries().iter().any(|x| x.key == e.key) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("its uninstaller didn't finish".into())
}

/// Why the older app's uninstaller didn't start, in words the user can act on.
pub fn start_error(e: &std::io::Error) -> String {
    const ERROR_ELEVATION_REQUIRED: i32 = 740;
    if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) {
        "it was installed for all users and needs an administrator to remove. Remove it from          Windows' Installed apps first"
            .to_owned()
    } else {
        format!("couldn't start its uninstaller: {e}")
    }
}

/// Copies `src` over `dst` whole: into `<dst>.new` first, then renamed over `dst`, so a failure
/// never leaves a cut-off exe. A running copy holds `dst`; that gets a plain message.
pub fn install_file(src: &Path, dst: &Path) -> Result<(), String> {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let mut staged = dst.as_os_str().to_owned();
    staged.push(".new");
    let staged = PathBuf::from(staged);
    let result = std::fs::copy(src, &staged)
        .map_err(|e| format!("couldn't copy the app: {e}"))
        .and_then(|_| {
            std::fs::rename(&staged, dst).map_err(|e| match e.raw_os_error() {
                Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION) => {
                    "Close the installed Neuro Karaoke Player (and its tray icon) first, then try again.".to_owned()
                }
                _ => format!("couldn't replace the installed copy: {e}"),
            })
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

/// Waits (up to `timeout`) until nothing holds `exe` (a running copy does). True once it's free
/// or gone.
pub fn wait_unlocked(exe: &Path, timeout: Duration) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    let until = Instant::now() + timeout;
    loop {
        if !exe.exists() || std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(exe).is_ok() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn powershell(script: &str, env: &[(&str, &str)]) -> Result<(), String> {
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        c.env(k, v);
    }
    let out = c.output().map_err(|e| format!("couldn't run PowerShell: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("PowerShell failed").to_owned())
    }
}

/// Where shortcuts go: the test root, or the Start menu and the desktop (resolved by
/// PowerShell, so a redirected desktop works). Returns (PowerShell array, NK_LNK_DIR).
fn link_dirs(t: &Target) -> (&'static str, String) {
    match &t.test_root {
        Some(r) => ("@($env:NK_LNK_DIR)", r.join("Shortcuts").display().to_string()),
        None => ("@([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))", String::new()),
    }
}

fn create_shortcuts(t: &Target) -> Result<(), String> {
    let (dirs, lnk_dir) = link_dirs(t);
    if !lnk_dir.is_empty() {
        std::fs::create_dir_all(&lnk_dir).map_err(|e| e.to_string())?;
    }
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $ws = New-Object -ComObject WScript.Shell; \
         foreach ($d in {dirs}) {{ $s = $ws.CreateShortcut((Join-Path $d ($env:NK_NAME + '.lnk'))); \
         $s.TargetPath = $env:NK_TARGET; $s.WorkingDirectory = (Split-Path $env:NK_TARGET); \
         $s.IconLocation = $env:NK_TARGET + ',0'; $s.Save() }}"
    );
    let target = t.exe.display().to_string();
    powershell(&script, &[("NK_NAME", install::DISPLAY_NAME), ("NK_TARGET", &target), ("NK_LNK_DIR", &lnk_dir)])
}

/// Removes our shortcuts: only those that still point at our exe.
fn remove_shortcuts(t: &Target) -> Result<(), String> {
    let (dirs, lnk_dir) = link_dirs(t);
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         foreach ($d in {dirs}) {{ $p = Join-Path $d ($env:NK_NAME + '.lnk'); \
         if ((Test-Path -LiteralPath $p) -and ($ws.CreateShortcut($p).TargetPath -eq $env:NK_TARGET)) \
         {{ Remove-Item -LiteralPath $p -Force }} }}"
    );
    let target = t.exe.display().to_string();
    powershell(&script, &[("NK_NAME", install::DISPLAY_NAME), ("NK_TARGET", &target), ("NK_LNK_DIR", &lnk_dir)])
}

/// Copies `src` in, then the Apps & features entry, shortcuts and (not in test mode) the
/// `neurokaraoke://` link.
pub fn install(t: &Target, src: &Path) -> Result<(), String> {
    stage(t, src)?;
    finish(t)
}

/// Step one: the exe into the install folder (replacing an older installed copy).
pub fn stage(t: &Target, src: &Path) -> Result<(), String> {
    std::fs::create_dir_all(&t.dir).map_err(|e| format!("couldn't create {}: {e}", t.dir.display()))?;
    install_file(src, &t.exe)
}

/// Step two, once the older app is gone: Apps & features entry, shortcuts, link.
pub fn finish(t: &Target) -> Result<(), String> {
    let size = std::fs::metadata(&t.exe).map(|m| m.len()).unwrap_or(0);
    win::write_uninstall_entry(&t.key, &install::uninstall_values(&t.exe, env!("CARGO_PKG_VERSION"), size))?;
    create_shortcuts(t)?;
    if t.test_root.is_none() {
        super::register_link(&t.exe)?;
    }
    Ok(())
}

/// After an update swapped the installed exe: Apps & features shows the new version.
pub fn write_version(t: &Target, version: &str) -> Result<(), String> {
    let size = std::fs::metadata(&t.exe).map(|m| m.len()).unwrap_or(0);
    win::write_uninstall_entry(&t.key, &install::uninstall_values(&t.exe, version, size))
}

/// Removes shortcuts, the Apps & features entry and the link (if it is ours). The folder goes
/// once this process exits (`remove_after_exit`).
pub fn uninstall(t: &Target) -> Result<(), String> {
    let shortcuts = remove_shortcuts(t);
    win::delete_uninstall_entry(&t.key);
    if t.test_root.is_none() {
        win::unregister_link_if(&super::link_command(&t.exe));
    }
    shortcuts
}

/// Only our own folders are ever deleted recursively.
fn deletable(dir: &Path) -> bool {
    let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase());
    dir.is_absolute() && matches!(name.as_deref(), Some("neurokaraoke") | Some("nk-desktop"))
}

fn after_exit(script: &str, env: &[(&str, String)]) -> Result<(), String> {
    let wait = format!(
        "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 300; {script}",
        std::process::id()
    );
    let mut c = Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command", &wait]).creation_flags(CREATE_NO_WINDOW);
    for (k, v) in env {
        c.env(k, v);
    }
    c.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Deletes these folders once this process has exited (a running exe can't delete itself).
pub fn remove_after_exit(dirs: &[PathBuf]) -> Result<(), String> {
    let dirs: Vec<String> = dirs.iter().filter(|d| deletable(d)).map(|d| d.display().to_string()).collect();
    if dirs.is_empty() {
        return Ok(());
    }
    after_exit(
        "foreach ($d in ($env:NK_DIRS -split '\\|')) { Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue }",
        &[("NK_DIRS", dirs.join("|"))],
    )
}

/// Starts `exe` once this process has exited (so the single-instance check lets it run).
pub fn launch_after_exit(exe: &Path) -> Result<(), String> {
    after_exit("Start-Process -FilePath $env:NK_EXE", &[("NK_EXE", exe.display().to_string())])
}

pub fn message_box(text: &str, title: &str, question: bool) -> bool {
    win::message_box(text, title, question)
}

#[cfg(test)]
mod tests {
    use super::deletable;
    use std::path::Path;

    #[test]
    fn only_our_folders_are_deletable() {
        assert!(deletable(Path::new(r"C:\Users\A\AppData\Local\Programs\NeuroKaraoke")));
        assert!(deletable(Path::new(r"C:\Users\A\AppData\Roaming\nk-desktop")));
        assert!(!deletable(Path::new(r"C:\Users\A\AppData\Local\Programs")));
        assert!(!deletable(Path::new(r"C:\")));
        assert!(!deletable(Path::new(r"Programs\NeuroKaraoke")), "a relative path never");
    }
}
