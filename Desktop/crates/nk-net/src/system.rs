//! Reads the computer's proxy setting. Anything unreadable means "no proxy".
use crate::settings::{self, Found, Settings};
use std::time::Duration;

pub fn read() -> Settings {
    let found = find();
    let Some(script) = found.script else { return found.settings };
    match load(&script).and_then(|s| settings::from_script(&s)) {
        Some(proxy) => Settings { proxy: Some(proxy), bypass: found.settings.bypass },
        None => found.settings,
    }
}

fn load(url: &str) -> Option<String> {
    if let Some(path) = url.strip_prefix("file://") {
        return std::fs::read_to_string(path.trim_start_matches("localhost")).ok();
    }
    let agent: ureq::Agent =
        ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(3))).build().into();
    agent.get(url).call().ok()?.body_mut().read_to_string().ok()
}

#[cfg(windows)]
fn find() -> Found {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpGetIEProxyConfigForCurrentUser, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG,
    };
    /// Copies a string Windows allocated for us, and frees it.
    unsafe fn take(p: *mut u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        GlobalFree(p.cast());
        s
    }
    let mut c = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: `c` outlives the call; on success each string is null or a GlobalAlloc'd, 0-ended one.
    unsafe {
        if WinHttpGetIEProxyConfigForCurrentUser(&mut c) == 0 {
            return Found::default();
        }
        let (proxy, bypass, script) = (take(c.lpszProxy), take(c.lpszProxyBypass), take(c.lpszAutoConfigUrl));
        settings::windows(&proxy, &bypass, &script)
    }
}

#[cfg(not(windows))]
fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program).args(args).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn find() -> Found {
    output("/usr/sbin/scutil", &["--proxy"]).map(|t| settings::macos(&t)).unwrap_or_default()
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn find() -> Found {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if var("XDG_CURRENT_DESKTOP").is_some_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("kde"))) {
        let config = var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| format!("{h}/.config"))).unwrap_or_default();
        return std::fs::read_to_string(format!("{config}/kioslaverc")).map(|t| settings::kde(&t)).unwrap_or_default();
    }
    output("gsettings", &["list-recursively", "org.gnome.system.proxy"]).map(|t| settings::gnome(&t)).unwrap_or_default()
}
