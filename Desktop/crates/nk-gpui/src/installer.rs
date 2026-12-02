#![allow(dead_code)]
//! Windows per-user installer (`--uninstall`, Start Menu & Desktop shortcuts, Apps & features
//! registration, Electron app replacement) and in-app self-updater (download, SHA-256 verify,
//! atomic `.old` swap, relaunch after exit). Ported 1:1 from `nk-app`.
use nk_core::api::http::Client;
use nk_core::update::{self as release, Release, Target as UpdateTarget};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const EXE_NAME: &str = "NeuroKaraoke.exe";
pub const DISPLAY_NAME: &str = "Neuro Karaoke Player";
pub const UNINSTALL_KEY_NAME: &str = "NeuroKaraoke";
pub const PUBLISHER: &str = "NeuroKaraoke";

pub fn install_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join("Programs").join("NeuroKaraoke")
}

pub fn installed_exe(dir: &Path) -> PathBuf {
    dir.join(EXE_NAME)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Installed = 0,
    NotInstalled = 1,
    OtherCopy = 2,
    Unsupported = 3,
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

pub fn compute_state(current_exe: &Path, installed_exe: &Path, installed_exists: bool) -> InstallState {
    if same_path(current_exe, installed_exe) {
        InstallState::Installed
    } else if installed_exists {
        InstallState::OtherCopy
    } else {
        InstallState::NotInstalled
    }
}

pub fn can_install(state: InstallState) -> bool {
    matches!(state, InstallState::NotInstalled | InstallState::OtherCopy)
}

pub fn wants_uninstall(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a == "--uninstall")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegValue {
    Str(String),
    Dword(u32),
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallEntry {
    pub key: String,
    pub display_name: String,
    pub uninstall: String,
    pub quiet_uninstall: String,
}

pub fn find_replaceable(entries: &[UninstallEntry]) -> Option<&UninstallEntry> {
    let ours = |e: &UninstallEntry| {
        e.key.starts_with(UNINSTALL_KEY_NAME)
            || e.uninstall.contains("--uninstall")
            || e.quiet_uninstall.contains("--uninstall")
    };
    entries.iter().find(|e| {
        !ours(e)
            && e.display_name.starts_with(DISPLAY_NAME)
            && !(e.quiet_uninstall.is_empty() && e.uninstall.is_empty())
    })
}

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

pub fn removal_dirs(install_dir: &Path, data_dirs: &[PathBuf], remove_data: bool, test_mode: bool) -> Vec<PathBuf> {
    let mut dirs = vec![install_dir.to_path_buf()];
    if remove_data && !test_mode {
        dirs.extend(data_dirs.iter().cloned());
    }
    dirs
}

// ---- Self-update detection & atomic swap ------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInstall {
    pub target: UpdateTarget,
    pub self_update: bool,
    pub file: PathBuf,
}

pub fn detect_update_install() -> Option<UpdateInstall> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(windows)]
    let installed = target().is_some_and(|t| current_state(&t) == InstallState::Installed);
    #[cfg(not(windows))]
    let installed = false;
    let target = match std::env::consts::OS {
        "windows" => UpdateTarget::Windows,
        "macos" => UpdateTarget::Mac,
        _ => UpdateTarget::LinuxBinary,
    };
    Some(UpdateInstall { target, self_update: cfg!(windows) && installed, file: exe })
}

fn with_suffix(file: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(file.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

pub fn staged_path(file: &Path) -> PathBuf {
    with_suffix(file, ".download")
}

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

pub fn cleanup(file: &Path) {
    for suffix in [".old", ".download", ".download.part"] {
        let _ = std::fs::remove_file(with_suffix(file, suffix));
    }
}

pub fn download_and_swap(
    client: &Client,
    install: &UpdateInstall,
    found: &Release,
    on_progress: &mut dyn FnMut(u32),
) -> Result<(), String> {
    let sums_url = found.sums_url.as_deref().ok_or("the release has no SHA256SUMS")?;
    let sums = client.get_bytes(sums_url).map_err(|e| e.to_string())?;
    let expected = release::expected_sha256(&String::from_utf8_lossy(&sums), &found.asset_name)
        .ok_or("SHA256SUMS doesn't list this file")?;
    let staged = staged_path(&install.file);
    let mut shown = 0u32;
    release::download_verified(client, &found.asset_url, &staged, &expected, &mut |done, total| {
        let pct = total.filter(|t| *t > 0).map_or(0, |t| (done * 100 / t) as u32);
        if pct != shown {
            shown = pct;
            on_progress(pct);
        }
    })
    .map_err(|e| e.to_string())?;
    swap(&staged, &install.file)?;
    #[cfg(windows)]
    if let Some(t) = target() {
        let _ = write_version(&t, &found.version.to_string());
    }
    Ok(())
}

// ---- Windows platform implementation ----------------------------------------

#[derive(Debug, Clone)]
pub struct Target {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub key: String,
    pub test_root: Option<PathBuf>,
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, KEY_WRITE, REG_DWORD,
        REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    };

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const LINK_ROOT: &str = r"Software\Classes\neurokaraoke";
    const LINK_COMMAND: &str = r"Software\Classes\neurokaraoke\shell\open\command";
    const UNINSTALL_ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn read_value(subkey: &str, name: Option<&str>) -> Option<String> {
        let (subkey, name) = (wide(subkey), name.map(wide));
        let name_ptr = name.as_ref().map_or(null(), |n| n.as_ptr());
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                name_ptr,
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let len = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
    }

    fn read_value_in(root: HKEY, subkey: &str, name: &str, flags: u32) -> Option<String> {
        let (subkey, name) = (wide(subkey), wide(name));
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegGetValueW(
                root,
                subkey.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ | flags,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        (rc == ERROR_SUCCESS).then(|| {
            let len = (size as usize / 2).saturating_sub(1);
            String::from_utf16_lossy(&buf[..len.min(buf.len())])
        })
    }

    fn write_value(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        let subkey_w = wide(subkey);
        let mut key: HKEY = null_mut();
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                null(),
                &mut key,
                null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("couldn't open {subkey} ({rc})"));
        }
        let name = name.map(wide);
        let data = wide(value);
        let rc = unsafe {
            RegSetValueExW(
                key,
                name.as_ref().map_or(null(), |n| n.as_ptr()),
                0,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        };
        unsafe { RegCloseKey(key) };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("couldn't write {subkey} ({rc})"))
        }
    }

    fn write_dword(subkey: &str, name: &str, value: u32) -> Result<(), String> {
        let subkey_w = wide(subkey);
        let mut key: HKEY = null_mut();
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                null(),
                &mut key,
                null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("couldn't open {subkey} ({rc})"));
        }
        let (name, data) = (wide(name), value.to_le_bytes());
        let rc = unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_DWORD, data.as_ptr(), 4) };
        unsafe { RegCloseKey(key) };
        if rc == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("couldn't write {subkey} ({rc})"))
        }
    }

    fn delete_key(subkey: &str) {
        let w = wide(subkey);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
    }

    pub fn link_command(exe: &Path) -> String {
        format!("\"{}\" \"%1\"", exe.display())
    }

    pub fn register_link(exe: &Path) -> Result<(), String> {
        let cmd = link_command(exe);
        if read_value(LINK_COMMAND, None).as_deref() == Some(cmd.as_str()) {
            return Ok(());
        }
        write_value(LINK_ROOT, None, "URL:NeuroKaraoke")?;
        write_value(LINK_ROOT, Some("URL Protocol"), "")?;
        write_value(LINK_COMMAND, None, &cmd)
    }

    pub fn unregister_link_if(command: &str) {
        if read_value(LINK_COMMAND, None).as_deref() == Some(command) {
            delete_key(LINK_ROOT);
        }
    }

    pub fn uninstall_entries() -> Vec<UninstallEntry> {
        let mut out = Vec::new();
        for (root, view) in [
            (HKEY_CURRENT_USER, 0),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        ] {
            let mut key: HKEY = null_mut();
            let path = wide(UNINSTALL_ROOT);
            if unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ | view, &mut key) } != ERROR_SUCCESS {
                continue;
            }
            let mut names = Vec::new();
            for i in 0.. {
                let mut buf = [0u16; 256];
                let mut len = buf.len() as u32;
                let rc = unsafe {
                    RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut())
                };
                if rc != ERROR_SUCCESS {
                    break;
                }
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            unsafe { RegCloseKey(key) };
            let flags = match view {
                KEY_WOW64_64KEY => 0x0001_0000,
                KEY_WOW64_32KEY => 0x0002_0000,
                _ => 0,
            };
            for name in names {
                let sub = format!(r"{UNINSTALL_ROOT}\{name}");
                let Some(display_name) = read_value_in(root, &sub, "DisplayName", flags) else { continue };
                out.push(UninstallEntry {
                    display_name,
                    uninstall: read_value_in(root, &sub, "UninstallString", flags).unwrap_or_default(),
                    quiet_uninstall: read_value_in(root, &sub, "QuietUninstallString", flags).unwrap_or_default(),
                    key: name,
                });
            }
        }
        out
    }

    pub fn uninstall_entry_exists(key: &str) -> bool {
        uninstall_entries().iter().any(|e| e.key == key)
    }

    pub fn write_uninstall_entry(key: &str, values: &[(&str, RegValue)]) -> Result<(), String> {
        let sub = format!(r"{UNINSTALL_ROOT}\{key}");
        for (name, value) in values {
            match value {
                RegValue::Str(s) => write_value(&sub, Some(name), s)?,
                RegValue::Dword(d) => write_dword(&sub, name, *d)?,
            }
        }
        Ok(())
    }

    pub fn delete_uninstall_entry(key: &str) {
        delete_key(&format!(r"{UNINSTALL_ROOT}\{key}"));
    }

    pub fn message_box(text: &str, title: &str, question: bool) -> bool {
        let (t, c) = (wide(text), wide(title));
        let style = if question { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
        unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), style | MB_SETFOREGROUND | MB_TOPMOST) == IDYES }
    }

    fn powershell(script: &str, env: &[(&str, &str)]) -> Result<(), String> {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", script])
            .creation_flags(CREATE_NO_WINDOW);
        for (k, v) in env {
            c.env(k, v);
        }
        let out = c.output().map_err(|e| format!("couldn't run PowerShell: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr)
                .lines()
                .next()
                .unwrap_or("PowerShell failed")
                .to_owned())
        }
    }

    fn link_dirs(t: &Target) -> (&'static str, String) {
        match &t.test_root {
            Some(r) => ("@($env:NK_LNK_DIR)", r.join("Shortcuts").display().to_string()),
            None => (
                "@([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))",
                String::new(),
            ),
        }
    }

    pub fn create_shortcuts(t: &Target) -> Result<(), String> {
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
        powershell(
            &script,
            &[("NK_NAME", DISPLAY_NAME), ("NK_TARGET", &target), ("NK_LNK_DIR", &lnk_dir)],
        )
    }

    pub fn remove_shortcuts(t: &Target) -> Result<(), String> {
        let (dirs, lnk_dir) = link_dirs(t);
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; \
             foreach ($d in {dirs}) {{ $p = Join-Path $d ($env:NK_NAME + '.lnk'); \
             if ((Test-Path -LiteralPath $p) -and ($ws.CreateShortcut($p).TargetPath -eq $env:NK_TARGET)) \
             {{ Remove-Item -LiteralPath $p -Force }} }}"
        );
        let target = t.exe.display().to_string();
        powershell(
            &script,
            &[("NK_NAME", DISPLAY_NAME), ("NK_TARGET", &target), ("NK_LNK_DIR", &lnk_dir)],
        )
    }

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
                        "Close the installed Neuro Karaoke Player (and its tray icon) first, then try again."
                            .to_owned()
                    }
                    _ => format!("couldn't replace the installed copy: {e}"),
                })
            });
        if result.is_err() {
            let _ = std::fs::remove_file(&staged);
        }
        result
    }

    pub fn wait_unlocked(exe: &Path, timeout: Duration) -> bool {
        let until = Instant::now() + timeout;
        loop {
            if !exe.exists()
                || std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(exe)
                    .is_ok()
            {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn remove_replaced(e: &UninstallEntry, timeout: Duration) -> Result<(), String> {
        let line = if e.quiet_uninstall.is_empty() { &e.uninstall } else { &e.quiet_uninstall };
        let (prog, args) = split_command(line).ok_or("its uninstaller can't be found")?;
        Command::new(&prog).args(&args).spawn().map_err(|err| {
            if err.raw_os_error() == Some(740) {
                "it was installed for all users and needs an administrator to remove. Remove it from Windows' Installed apps first."
                    .to_owned()
            } else {
                format!("couldn't start its uninstaller: {err}")
            }
        })?;
        let until = Instant::now() + timeout;
        while Instant::now() < until {
            if !uninstall_entries().iter().any(|x| x.key == e.key) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err("its uninstaller didn't finish".into())
    }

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
        c.args(["-NoProfile", "-NonInteractive", "-Command", &wait])
            .creation_flags(CREATE_NO_WINDOW);
        for (k, v) in env {
            c.env(k, v);
        }
        c.spawn().map(|_| ()).map_err(|e| e.to_string())
    }

    pub fn remove_after_exit(dirs: &[PathBuf]) -> Result<(), String> {
        let dirs: Vec<String> = dirs
            .iter()
            .filter(|d| deletable(d))
            .map(|d| d.display().to_string())
            .collect();
        if dirs.is_empty() {
            return Ok(());
        }
        after_exit(
            "foreach ($d in ($env:NK_DIRS -split '\\|')) { Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue }",
            &[("NK_DIRS", dirs.join("|"))],
        )
    }

    pub fn launch_after_exit(exe: &Path) -> Result<(), String> {
        after_exit(
            "Start-Process -FilePath $env:NK_EXE",
            &[("NK_EXE", exe.display().to_string())],
        )
    }
}

#[cfg(windows)]
pub fn target() -> Option<Target> {
    if let Some(root) = std::env::var_os("NK_INSTALL_ROOT").filter(|r| !r.is_empty()).map(PathBuf::from) {
        let dir = install_dir(&root);
        return Some(Target {
            exe: installed_exe(&dir),
            dir,
            key: format!("{UNINSTALL_KEY_NAME}Test"),
            test_root: Some(root),
        });
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let dir = install_dir(&local);
    Some(Target { exe: installed_exe(&dir), dir, key: UNINSTALL_KEY_NAME.to_owned(), test_root: None })
}

#[cfg(not(windows))]
pub fn target() -> Option<Target> {
    None
}

#[cfg(windows)]
pub fn current_state(t: &Target) -> InstallState {
    let Ok(current) = std::env::current_exe() else { return InstallState::NotInstalled };
    compute_state(&current, &t.exe, t.exe.exists() && win::uninstall_entry_exists(&t.key))
}

#[cfg(not(windows))]
pub fn current_state(_t: &Target) -> InstallState {
    InstallState::Unsupported
}

pub fn install_status() -> (InstallState, String) {
    #[cfg(windows)]
    {
        let Some(t) = target() else {
            return (InstallState::Unsupported, String::new());
        };
        let state = current_state(&t);
        let msg = match state {
            InstallState::Installed => format!("In {}. Remove it from Windows' Installed apps.", t.dir.display()),
            InstallState::NotInstalled => {
                "Adds Neuro Karaoke Player to the Start menu and the desktop, and replaces the older app of the same name."
                    .to_owned()
            }
            InstallState::OtherCopy => {
                format!("The installed copy is in {}. Install this one to replace it.", t.dir.display())
            }
            InstallState::Unsupported => String::new(),
        };
        (state, msg)
    }
    #[cfg(not(windows))]
    {
        (InstallState::Unsupported, String::new())
    }
}

#[cfg(windows)]
pub fn replaceable() -> Option<UninstallEntry> {
    find_replaceable(&win::uninstall_entries()).cloned()
}

#[cfg(windows)]
pub fn stage_and_finish(t: &Target, src: &Path, replace: Option<UninstallEntry>) -> Result<(), String> {
    std::fs::create_dir_all(&t.dir).map_err(|e| format!("couldn't create {}: {e}", t.dir.display()))?;
    win::install_file(src, &t.exe)?;
    if let Some(old) = replace {
        win::remove_replaced(&old, std::time::Duration::from_secs(120))
            .map_err(|e| format!("Couldn't remove the older app: {e}"))?;
    }
    let size = std::fs::metadata(&t.exe).map(|m| m.len()).unwrap_or(0);
    win::write_uninstall_entry(&t.key, &uninstall_values(&t.exe, env!("CARGO_PKG_VERSION"), size))?;
    win::create_shortcuts(t)?;
    if t.test_root.is_none() {
        win::register_link(&t.exe)?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn write_version(t: &Target, version: &str) -> Result<(), String> {
    let size = std::fs::metadata(&t.exe).map(|m| m.len()).unwrap_or(0);
    win::write_uninstall_entry(&t.key, &uninstall_values(&t.exe, version, size))
}

#[cfg(windows)]
pub fn launch_after_exit(exe: &Path) -> Result<(), String> {
    win::launch_after_exit(exe)
}

#[cfg(not(windows))]
pub fn launch_after_exit(_exe: &Path) -> Result<(), String> {
    Err("relaunch unsupported on this platform".into())
}

#[cfg(windows)]
pub fn message_box(text: &str, title: &str, question: bool) -> bool {
    win::message_box(text, title, question)
}

#[cfg(not(windows))]
pub fn message_box(_text: &str, _title: &str, _question: bool) -> bool {
    false
}

#[cfg(windows)]
pub fn run_uninstall() {
    use nk_core::paths::{self, DirKind};
    const TITLE: &str = "Uninstall Neuro Karaoke Player";
    let Some(t) = target() else { return };
    if !win::message_box("Remove Neuro Karaoke Player from this PC?", TITLE, true) {
        return;
    }
    let test_mode = t.test_root.is_some();
    let remove_data =
        !test_mode && win::message_box("Also remove your settings, sign-in and saved song lists?", TITLE, true);
    if !test_mode {
        if let Some(file) = paths::instance_file() {
            nk_core::instance::forward(&file, &nk_core::instance::Message::Quit);
        }
    }
    if !win::wait_unlocked(&t.exe, std::time::Duration::from_secs(10)) {
        win::message_box(
            "Neuro Karaoke Player is still running. Close it (and its tray icon), then uninstall again.",
            TITLE,
            false,
        );
        return;
    }
    let shortcuts = win::remove_shortcuts(&t);
    win::delete_uninstall_entry(&t.key);
    if t.test_root.is_none() {
        win::unregister_link_if(&win::link_command(&t.exe));
    }
    let data: Vec<_> = [paths::data_dir(DirKind::Config), paths::data_dir(DirKind::Cache)]
        .into_iter()
        .flatten()
        .collect();
    let removal = win::remove_after_exit(&removal_dirs(&t.dir, &data, remove_data, test_mode));
    match shortcuts.and(removal) {
        Ok(()) => win::message_box("Neuro Karaoke Player was removed.", TITLE, false),
        Err(e) => win::message_box(&format!("Neuro Karaoke Player was removed, but: {e}"), TITLE, false),
    };
}

#[cfg(not(windows))]
pub fn run_uninstall() {}

pub fn hand_over(file: &Path, message: &nk_core::instance::Message) -> bool {
    use nk_core::instance;
    #[cfg(windows)]
    if *message == instance::Message::Show && instance::alive(file) {
        if let (Some(other), Ok(current)) = (instance::running_exe(file), std::env::current_exe()) {
            if !same_path(&other, &current)
                && win::message_box(
                    &format!(
                        "Neuro Karaoke Player is already running from\n{}\n\nClose it and start this copy instead?",
                        other.display()
                    ),
                    "Neuro Karaoke Player",
                    true,
                )
            {
                instance::forward(file, &instance::Message::Quit);
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while instance::alive(file) && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                return false;
            }
        }
    }
    instance::forward(file, message)
}
