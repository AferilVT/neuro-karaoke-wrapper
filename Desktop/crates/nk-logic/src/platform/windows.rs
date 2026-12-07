//! Win32: the per-user `neurokaraoke://` link registration and opening pages in the browser.
//! Plain registry API calls under HKCU (no admin, no `reg.exe`).
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const ROOT: &str = r"Software\Classes\neurokaraoke";
const COMMAND: &str = r"Software\Classes\neurokaraoke\shell\open\command";

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// A `REG_SZ` value under HKCU, or `None` if it is missing.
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

pub fn register_link(command: &str) -> Result<(), String> {
    if read_value(COMMAND, None).as_deref() == Some(command) {
        return Ok(());
    }
    write_value(ROOT, None, "URL:NeuroKaraoke")?;
    write_value(ROOT, Some("URL Protocol"), "")?;
    write_value(COMMAND, None, command)
}

pub fn open_url(url: &str) -> Result<(), String> {
    let (verb, file) = (wide("open"), wide(url));
    let rc = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // ShellExecute reports success as a value greater than 32.
    if rc as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecute failed ({})", rc as isize))
    }
}

// ---- install -------------------------------------------------------------------------------

use crate::install::{RegValue, UninstallEntry};
use windows_sys::Win32::System::Registry::{
    RegDeleteTreeW, RegEnumKeyExW, RegOpenKeyExW, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    REG_DWORD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
};

pub const UNINSTALL_ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

fn read_value_in(root: HKEY, subkey: &str, name: &str, flags: u32) -> Option<String> {
    let (subkey, name) = (wide(subkey), wide(name));
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(root, subkey.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ | flags, null_mut(), buf.as_mut_ptr().cast(), &mut size)
    };
    (rc == ERROR_SUCCESS).then(|| {
        let len = (size as usize / 2).saturating_sub(1);
        String::from_utf16_lossy(&buf[..len.min(buf.len())])
    })
}

/// Every Apps & features entry of this user and of the machine (both registry views).
pub fn uninstall_entries() -> Vec<UninstallEntry> {
    let mut out = Vec::new();
    for (root, view) in [(HKEY_CURRENT_USER, 0), (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY)] {
        let mut key: HKEY = null_mut();
        let path = wide(UNINSTALL_ROOT);
        if unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_READ | view, &mut key) } != ERROR_SUCCESS {
            continue;
        }
        let mut names = Vec::new();
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let rc = unsafe { RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) };
            if rc != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        unsafe { RegCloseKey(key) };
        // RRF_SUBKEY_WOW6464KEY / WOW6432KEY carry the view into RegGetValueW.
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

/// Writes HKCU `...\Uninstall\<key>`.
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

fn write_dword(subkey: &str, name: &str, value: u32) -> Result<(), String> {
    let subkey_w = wide(subkey);
    let mut key: HKEY = null_mut();
    let rc = unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, null(), &mut key, null_mut())
    };
    if rc != ERROR_SUCCESS {
        return Err(format!("couldn't open {subkey} ({rc})"));
    }
    let (name, data) = (wide(name), value.to_le_bytes());
    let rc = unsafe { RegSetValueExW(key, name.as_ptr(), 0, REG_DWORD, data.as_ptr(), 4) };
    unsafe { RegCloseKey(key) };
    if rc == ERROR_SUCCESS { Ok(()) } else { Err(format!("couldn't write {subkey} ({rc})")) }
}

/// Removes an HKCU key and everything under it (missing is fine).
pub fn delete_key(subkey: &str) {
    let w = wide(subkey);
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr()) };
}

pub fn delete_uninstall_entry(key: &str) {
    delete_key(&format!(r"{UNINSTALL_ROOT}\{key}"));
}

/// The link registration, if it still starts `exe`.
pub fn unregister_link_if(command: &str) {
    if read_value(COMMAND, None).as_deref() == Some(command) {
        delete_key(ROOT);
    }
}

pub fn message_box(text: &str, title: &str, question: bool) -> bool {
    let (t, c) = (wide(text), wide(title));
    let style = if question { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
    // Topmost: the player may be set to stay above other windows.
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), style | MB_SETFOREGROUND | MB_TOPMOST) == IDYES }
}

/// Unicode text onto the clipboard (Win32 directly; no extra crate).
pub fn copy_text(text: &str) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(owner: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalLock(mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(mem: *mut c_void) -> i32;
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;
    let wide = wide(text);
    let bytes = wide.len() * 2;
    // SAFETY: plain Win32 clipboard calls. The buffer is sized for `wide` (NUL included); on
    // success the clipboard owns the memory, on failure it is freed here.
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return Err("the clipboard is busy".into());
        }
        let result = (|| {
            EmptyClipboard();
            let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if mem.is_null() {
                return Err("out of memory".to_owned());
            }
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                GlobalFree(mem);
                return Err("out of memory".to_owned());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            GlobalUnlock(mem);
            if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
                GlobalFree(mem);
                return Err("couldn't set the clipboard".to_owned());
            }
            Ok(())
        })();
        CloseClipboard();
        result
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::copy_text;
    use std::ffi::c_void;
    use std::ptr::null_mut;

    /// The clipboard's text, if it holds any.
    fn read_text() -> Option<String> {
        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(owner: *mut c_void) -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
        }
        // SAFETY: read-only clipboard access; the locked buffer is NUL-terminated UTF-16.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let mem = GetClipboardData(13);
            let text = (!mem.is_null()).then(|| {
                let p = GlobalLock(mem) as *const u16;
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalUnlock(mem);
                s
            });
            CloseClipboard();
            text
        }
    }

    /// Uses the real clipboard (restores its text afterwards), so it only runs on request:
    /// `cargo test -p nk-app --lib -- --ignored clipboard`
    #[test]
    #[ignore]
    fn copy_link_puts_the_text_on_the_clipboard() {
        let saved = read_text();
        let link = "https://www.neurokaraoke.com/song/ab%20c — ünïcode";
        let result = copy_text(link);
        let got = read_text();
        if let Some(s) = &saved {
            let _ = copy_text(s);
        }
        assert_eq!(result, Ok(()));
        assert_eq!(got.as_deref(), Some(link));
    }
}

/// Seconds east of UTC, daylight saving included.
pub fn local_utc_offset_secs() -> i32 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    // SAFETY: a zeroed TIME_ZONE_INFORMATION is valid, and the call only writes into it.
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    // Bias is minutes west: UTC = local + bias. 1 = standard time, 2 = daylight time.
    let bias = match id {
        1 => tz.Bias + tz.StandardBias,
        2 => tz.Bias + tz.DaylightBias,
        u32::MAX => return 0,
        _ => tz.Bias,
    };
    -bias * 60
}
