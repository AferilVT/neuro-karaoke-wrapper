//! macOS and Linux: browser, clipboard, time zone and (Linux) the `neurokaraoke://` handler.
use std::io::Write;
use std::process::{Command, Stdio};

/// Seconds east of UTC right now, from the C library's local time (0 if it fails).
pub fn local_utc_offset_secs() -> i32 {
    // SAFETY: `time` and `localtime_r` only write to the values we pass.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        i32::try_from(tm.tm_gmtoff).unwrap_or(0)
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    let mut child = Command::new(program)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    // Reap it so no zombie is left behind.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Clipboard tools to try, in order.
fn clipboard_tools() -> Vec<(&'static str, &'static [&'static str])> {
    if cfg!(target_os = "macos") {
        return vec![("pbcopy", &[])];
    }
    let mut tools: Vec<(&'static str, &'static [&'static str])> = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        tools.push(("wl-copy", &[]));
    }
    tools.push(("xclip", &["-selection", "clipboard"]));
    tools.push(("xsel", &["--clipboard", "--input"]));
    tools
}

pub fn copy_text(text: &str) -> Result<(), String> {
    for (program, args) in clipboard_tools() {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let wrote = child.stdin.take().is_some_and(|mut s| s.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|st| st.success()) && wrote {
            return Ok(());
        }
    }
    Err("no clipboard tool found (install wl-clipboard or xclip)".into())
}

/// True when something on the session bus shows StatusNotifier tray icons.
#[cfg(target_os = "linux")]
pub fn tray_host_available() -> bool {
    let Ok(bus) = zbus::blocking::Connection::session() else { return false };
    let Ok(dbus) = zbus::blocking::fdo::DBusProxy::new(&bus) else { return false };
    let Ok(name) = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher") else { return false };
    dbus.name_has_owner(name).unwrap_or(false)
}

/// The app icon a desktop entry names (`Icon=neurokaraoke`).
#[cfg(target_os = "linux")]
const ICON_PNG: &[u8] = include_bytes!("../../../nk-gpui/assets/icon-256.png");

/// Writes the desktop entry and icon under `~/.local/share` and makes the entry the
/// `neurokaraoke://` handler. Skips the files that are already up to date.
#[cfg(target_os = "linux")]
pub fn register_link(entry: &str) -> Result<(), String> {
    let data = dirs::data_dir().ok_or("no home folder")?;
    let apps = data.join("applications");
    let icons = data.join("icons/hicolor/256x256/apps");
    let write_if_changed = |path: std::path::PathBuf, bytes: &[u8]| -> Result<bool, String> {
        if std::fs::read(&path).is_ok_and(|old| old == bytes) {
            return Ok(false);
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(true)
    };
    write_if_changed(icons.join("neurokaraoke.png"), ICON_PNG)?;
    let changed = write_if_changed(apps.join("neurokaraoke.desktop"), entry.as_bytes())?;
    let is_default = Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/neurokaraoke"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "neurokaraoke.desktop");
    if changed || !is_default {
        let _ = Command::new("update-desktop-database").arg(&apps).status();
        let set = Command::new("xdg-mime")
            .args(["default", "neurokaraoke.desktop", "x-scheme-handler/neurokaraoke"])
            .status()
            .map_err(|e| format!("xdg-mime: {e}"))?;
        if !set.success() {
            return Err("xdg-mime couldn't set the link handler".into());
        }
    }
    Ok(())
}

/// A small shell waits for this process to go, then becomes the new app. The path and pid are
/// arguments, never part of the script.
pub fn relaunch_after_exit(exe: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("sh")
        .args(["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; exec \"$0\""])
        .arg(exe)
        .arg(std::process::id().to_string())
        .spawn()
        .map(drop)
        .map_err(|e| format!("couldn't restart: {e}"))
}
