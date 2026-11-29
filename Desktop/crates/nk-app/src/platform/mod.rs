//! Per-OS bits: registering the `neurokaraoke://` link and opening pages in the browser.
use std::path::Path;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub mod installer;
pub mod media_controls;
#[cfg(unix)]
mod unix;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::listen_for_links;

/// Seconds east of UTC for the local time zone right now (0 where unknown).
pub fn local_utc_offset_secs() -> i32 {
    #[cfg(windows)]
    return windows::local_utc_offset_secs();
    #[cfg(unix)]
    return unix::local_utc_offset_secs();
    #[cfg(not(any(windows, unix)))]
    0
}

/// The freedesktop entry that makes `neurokaraoke://` links start `exe` (Linux).
/// `Exec` quoting follows the Desktop Entry spec: `"` `` ` `` `$` get a backslash, a backslash
/// gets one too, and then every backslash is escaped again as a string value.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn desktop_entry(exe: &Path) -> String {
    let mut quoted = String::new();
    for c in exe.display().to_string().chars() {
        match c {
            // `\"` by the quoting rule, its backslash escaped again: `\\"`.
            '"' | '`' | '$' => {
                quoted.push_str(r"\\");
                quoted.push(c);
            }
            // `\\` by the quoting rule, both escaped again: `\\\\`.
            '\\' => quoted.push_str(r"\\\\"),
            _ => quoted.push(c),
        }
    }
    format!(
        "[Desktop Entry]\nType=Application\nName=NeuroKaraoke\nComment=Neuro-sama karaoke player\n\
         Exec=\"{quoted}\" %u\nIcon=neurokaraoke\nTerminal=false\nCategories=AudioVideo;Audio;Player;\n\
         MimeType=x-scheme-handler/neurokaraoke;\nStartupWMClass=neurokaraoke\n"
    )
}

/// The program links should start: an AppImage runs from a temporary mount that is gone once it
/// quits, so the AppImage file itself (`$APPIMAGE`, set by its runtime) is what to register.
pub fn launcher(current_exe: &Path, appimage: Option<&std::ffi::OsStr>) -> std::path::PathBuf {
    match appimage {
        Some(image) if !image.is_empty() => std::path::PathBuf::from(image),
        _ => current_exe.to_path_buf(),
    }
}

/// The `shell\open\command` value that starts this exe with the link as its argument.
pub fn link_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

/// Makes `neurokaraoke://` links start `exe` (per user, HKCU). Does nothing if already so.
pub fn register_link(exe: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if crate::update::package_handles_links(exe, Path::new("/.flatpak-info").exists()) {
        return Ok(());
    }
    #[cfg(windows)]
    return windows::register_link(&link_command(exe));
    #[cfg(target_os = "linux")]
    return unix::register_link(&desktop_entry(exe));
    // macOS: the bundle's Info.plist declares the scheme, and the links arrive as Apple Events
    // (see `listen_for_links`).
    #[cfg(target_os = "macos")]
    return if macos::in_app_bundle(exe) { Ok(()) } else { Err("not started from the app bundle".into()) };
    #[cfg(not(any(windows, unix)))]
    {
        let _ = exe;
        Err("links aren't supported on this system yet".into())
    }
}

/// Linux (glibc): at most 2 malloc arenas instead of one per thread; about 15 MB less private
/// memory with the app's 16 threads. Call first thing in `main`.
pub fn tune_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only changes allocator tuning; called before other threads start.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

/// False when the desktop can't show a tray icon (Linux without a StatusNotifier host, such as
/// plain GNOME); the window must then quit on close instead of hiding.
pub fn tray_host_available() -> bool {
    #[cfg(target_os = "linux")]
    return unix::tray_host_available();
    #[cfg(not(target_os = "linux"))]
    true
}

/// Starts `exe` once this process has exited, so the single-instance check lets it run.
pub fn relaunch_after_exit(exe: &Path) -> Result<(), String> {
    #[cfg(windows)]
    return installer::launch_after_exit(exe);
    #[cfg(unix)]
    return unix::relaunch_after_exit(exe);
    #[cfg(not(any(windows, unix)))]
    {
        let _ = exe;
        Err("unsupported".into())
    }
}

/// Opens an `https://` page in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("only https pages are opened".into());
    }
    #[cfg(windows)]
    return windows::open_url(url);
    #[cfg(unix)]
    return unix::open_url(url);
    #[cfg(not(any(windows, unix)))]
    Err("unsupported".into())
}

/// Puts `text` on the clipboard.
pub fn copy_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    return windows::copy_text(text);
    #[cfg(unix)]
    return unix::copy_text(text);
    #[cfg(not(any(windows, unix)))]
    {
        let _ = text;
        Err("unsupported".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_appimage_registers_the_appimage_file_not_its_mount() {
        let exe = Path::new("/tmp/.mount_NeuroK1a2b/usr/bin/neurokaraoke");
        let image = std::ffi::OsStr::new("/home/a/Apps/NeuroKaraoke.AppImage");
        assert_eq!(launcher(exe, Some(image)), Path::new("/home/a/Apps/NeuroKaraoke.AppImage"));
        assert_eq!(launcher(exe, None), exe);
        assert_eq!(launcher(exe, Some(std::ffi::OsStr::new(""))), exe);
    }

    #[test]
    fn desktop_entry_handles_links_and_quotes_the_path() {
        let e = desktop_entry(Path::new("/home/a b/My \"NK\"/neurokaraoke"));
        assert!(e.starts_with("[Desktop Entry]\n"));
        assert!(e.contains("\nType=Application\n"));
        assert!(e.contains("\nName=NeuroKaraoke\n"));
        assert!(e.contains("\nExec=\"/home/a b/My \\\\\"NK\\\\\"/neurokaraoke\" %u\n"), "{e}");
        assert!(e.contains("\nMimeType=x-scheme-handler/neurokaraoke;\n"));
        assert!(e.contains("\nIcon=neurokaraoke\n"));
    }

    #[test]
    fn link_command_quotes_path_and_arg() {
        assert_eq!(
            link_command(Path::new(r"C:\Program Files\NK\neurokaraoke.exe")),
            r#""C:\Program Files\NK\neurokaraoke.exe" "%1""#
        );
    }
}
