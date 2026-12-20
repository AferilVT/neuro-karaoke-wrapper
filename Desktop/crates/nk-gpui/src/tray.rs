//! Native Windows notification-area (system tray) icon + Win32 window helpers
//! (`Always on top`, `Close to tray`, Show/Hide, taskbar title).

#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Debug, Clone, Copy)]
pub enum TrayCmd {
    ToggleWindow,
    PlayPause,
    Next,
    Previous,
    Sleep(u64),
    ToggleAlwaysOnTop,
    ToggleCloseToTray,
    Quit,
}

#[derive(Debug, Clone)]
pub struct TraySnapshot {
    pub tooltip: String,
    pub playing: bool,
    pub can_skip: bool,
    pub close_to_tray: bool,
    pub always_on_top: bool,
    pub sleep_left: Option<String>,
}

impl Default for TraySnapshot {
    fn default() -> Self {
        Self {
            tooltip: "NeuroKaraoke".to_owned(),
            playing: false,
            can_skip: true,
            close_to_tray: true,
            always_on_top: false,
            sleep_left: None,
        }
    }
}

/// One row of the tray menu, shared by the Linux and macOS trays (Windows builds its own
/// Win32 menu with the same rows).
#[derive(Debug, Clone, PartialEq)]
pub enum MenuEntry {
    Item { label: String, enabled: bool, checked: Option<bool>, cmd: TrayCmd },
    Submenu { label: String, items: Vec<MenuEntry> },
    Separator,
}

impl PartialEq for TrayCmd {
    fn eq(&self, other: &Self) -> bool {
        self.tag() == other.tag()
    }
}

impl TrayCmd {
    /// A number that stands for this command, for menus that carry an integer per item.
    pub fn tag(self) -> isize {
        match self {
            TrayCmd::PlayPause => 1,
            TrayCmd::Next => 2,
            TrayCmd::Previous => 3,
            TrayCmd::ToggleWindow => 4,
            TrayCmd::ToggleAlwaysOnTop => 5,
            TrayCmd::ToggleCloseToTray => 6,
            TrayCmd::Quit => 7,
            TrayCmd::Sleep(mins) => 1000 + mins as isize,
        }
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn from_tag(tag: isize) -> Option<Self> {
        Some(match tag {
            1 => TrayCmd::PlayPause,
            2 => TrayCmd::Next,
            3 => TrayCmd::Previous,
            4 => TrayCmd::ToggleWindow,
            5 => TrayCmd::ToggleAlwaysOnTop,
            6 => TrayCmd::ToggleCloseToTray,
            7 => TrayCmd::Quit,
            t if t >= 1000 => TrayCmd::Sleep((t - 1000) as u64),
            _ => return None,
        })
    }
}

/// The tray menu for this state. `always_on_top` is false where the window can't be kept on top.
#[cfg_attr(windows, allow(dead_code))]
pub fn menu_model(snap: &TraySnapshot, always_on_top: bool) -> Vec<MenuEntry> {
    let item = |label: &str, enabled: bool, cmd| MenuEntry::Item { label: label.to_owned(), enabled, checked: None, cmd };
    let check = |label: &str, on: bool, cmd| MenuEntry::Item { label: label.to_owned(), enabled: true, checked: Some(on), cmd };
    let mut sleep: Vec<MenuEntry> = [(5, "5 minutes"), (10, "10 minutes"), (15, "15 minutes"), (30, "30 minutes"), (45, "45 minutes"), (60, "1 hour"), (120, "2 hours")]
        .into_iter()
        .map(|(mins, label)| item(label, true, TrayCmd::Sleep(mins)))
        .collect();
    sleep.push(MenuEntry::Separator);
    sleep.push(item("Cancel timer", snap.sleep_left.is_some(), TrayCmd::Sleep(0)));
    let sleep_title = match &snap.sleep_left {
        Some(left) => format!("Sleep timer ({left} left)"),
        None => "Sleep timer".to_owned(),
    };
    let mut menu = vec![
        item(if snap.playing { "Pause" } else { "Play" }, true, TrayCmd::PlayPause),
        item("Next", snap.can_skip, TrayCmd::Next),
        item("Previous", snap.can_skip, TrayCmd::Previous),
        MenuEntry::Separator,
        MenuEntry::Submenu { label: sleep_title, items: sleep },
        MenuEntry::Separator,
        item("Show/Hide window", true, TrayCmd::ToggleWindow),
    ];
    if always_on_top {
        menu.push(check("Always on top", snap.always_on_top, TrayCmd::ToggleAlwaysOnTop));
    }
    menu.push(check("Close to tray", snap.close_to_tray, TrayCmd::ToggleCloseToTray));
    menu.push(MenuEntry::Separator);
    menu.push(item("Quit", true, TrayCmd::Quit));
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(menu: &[MenuEntry]) -> Vec<String> {
        menu.iter()
            .map(|e| match e {
                MenuEntry::Item { label, .. } | MenuEntry::Submenu { label, .. } => label.clone(),
                MenuEntry::Separator => "-".to_owned(),
            })
            .collect()
    }

    #[test]
    fn menu_matches_the_windows_tray() {
        let snap = TraySnapshot { always_on_top: true, ..TraySnapshot::default() };
        let menu = menu_model(&snap, true);
        assert_eq!(
            labels(&menu),
            ["Play", "Next", "Previous", "-", "Sleep timer", "-", "Show/Hide window", "Always on top", "Close to tray", "-", "Quit"]
        );
        assert!(menu.contains(&MenuEntry::Item { label: "Always on top".into(), enabled: true, checked: Some(true), cmd: TrayCmd::ToggleAlwaysOnTop }));
        assert!(menu.contains(&MenuEntry::Item { label: "Close to tray".into(), enabled: true, checked: Some(true), cmd: TrayCmd::ToggleCloseToTray }));
    }

    #[test]
    fn menu_reflects_playback_and_sleep_timer() {
        let snap = TraySnapshot { playing: true, can_skip: false, sleep_left: Some("4:59".into()), ..TraySnapshot::default() };
        let menu = menu_model(&snap, false);
        assert_eq!(menu[0], MenuEntry::Item { label: "Pause".into(), enabled: true, checked: None, cmd: TrayCmd::PlayPause });
        assert_eq!(menu[1], MenuEntry::Item { label: "Next".into(), enabled: false, checked: None, cmd: TrayCmd::Next });
        assert!(!labels(&menu).contains(&"Always on top".to_owned()));
        let MenuEntry::Submenu { label, items } = &menu[4] else { panic!("sleep submenu") };
        assert_eq!(label, "Sleep timer (4:59 left)");
        assert_eq!(items.len(), 9);
        assert_eq!(items[8], MenuEntry::Item { label: "Cancel timer".into(), enabled: true, checked: None, cmd: TrayCmd::Sleep(0) });
        let idle = menu_model(&TraySnapshot::default(), false);
        let MenuEntry::Submenu { items, .. } = &idle[4] else { panic!("sleep submenu") };
        assert_eq!(items[8], MenuEntry::Item { label: "Cancel timer".into(), enabled: false, checked: None, cmd: TrayCmd::Sleep(0) });
    }

    #[test]
    fn command_tags_round_trip() {
        for cmd in [
            TrayCmd::PlayPause, TrayCmd::Next, TrayCmd::Previous, TrayCmd::ToggleWindow,
            TrayCmd::ToggleAlwaysOnTop, TrayCmd::ToggleCloseToTray, TrayCmd::Quit,
            TrayCmd::Sleep(0), TrayCmd::Sleep(5), TrayCmd::Sleep(120),
        ] {
            assert_eq!(TrayCmd::from_tag(cmd.tag()), Some(cmd));
        }
        assert_eq!(TrayCmd::from_tag(0), None);
    }
}

#[cfg(windows)]
pub fn hwnd_from_window(window: &gpui::Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// There is no HWND elsewhere, and asking is not harmless: GPUI panics for X11 windows.
#[cfg(not(windows))]
pub fn hwnd_from_window(_window: &gpui::Window) -> Option<isize> {
    None
}

#[cfg(windows)]
mod imp {
    use super::{TrayCmd, TraySnapshot};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IsIconic, IsWindowVisible,
        LoadIconW, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TrackPopupMenuEx,
        TranslateMessage, GWLP_USERDATA, HICON, HMENU, HWND_NOTOPMOST, HWND_TOPMOST, IDI_APPLICATION, IMAGE_ICON,
        LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON, SM_CYSMICON,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_NONOTIFY, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
    };

    const WM_TRAY_ICON: u32 = WM_APP + 1;
    const WM_TRAY_UPDATE: u32 = WM_APP + 2;
    const TRAY_UID: u32 = 1;

    const ID_PLAY_PAUSE: usize = 1001;
    const ID_NEXT: usize = 1002;
    const ID_PREV: usize = 1003;
    const ID_SLEEP_5: usize = 1010;
    const ID_SLEEP_10: usize = 1011;
    const ID_SLEEP_15: usize = 1012;
    const ID_SLEEP_30: usize = 1013;
    const ID_SLEEP_45: usize = 1014;
    const ID_SLEEP_60: usize = 1015;
    const ID_SLEEP_120: usize = 1016;
    const ID_SLEEP_CANCEL: usize = 1017;
    const ID_TOGGLE_WIN: usize = 1020;
    const ID_ON_TOP: usize = 1021;
    const ID_CLOSE_TO_TRAY: usize = 1022;
    const ID_QUIT: usize = 1099;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn set_always_on_top(hwnd: isize, on: bool) {
        let insert_after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            SetWindowPos(
                hwnd as HWND,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn hide_window(hwnd: isize) {
        unsafe {
            ShowWindow(hwnd as HWND, SW_HIDE);
        }
    }

    pub fn show_window(hwnd: isize) {
        let h = hwnd as HWND;
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            } else {
                ShowWindow(h, SW_SHOW);
            }
            SetForegroundWindow(h);
        }
    }

    pub fn toggle_window(hwnd: isize) {
        let h = hwnd as HWND;
        unsafe {
            if IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
                ShowWindow(h, SW_HIDE);
            } else {
                show_window(hwnd);
            }
        }
    }

    pub fn set_window_title(hwnd: isize, title: &str) {
        let w = wide(title);
        unsafe {
            SetWindowTextW(hwnd as HWND, w.as_ptr());
        }
    }

    struct WndCtx {
        state: Arc<Mutex<TraySnapshot>>,
        tx: Sender<TrayCmd>,
        icon: HICON,
        taskbar_created_msg: u32,
    }

    fn fill_tip(nid: &mut NOTIFYICONDATAW, text: &str) {
        nid.szTip.fill(0);
        for (slot, ch) in nid.szTip.iter_mut().take(127).zip(OsStr::new(text).encode_wide()) {
            *slot = ch;
        }
    }

    unsafe fn add_icon(hwnd: HWND, icon: HICON, tip: &str) -> bool {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = icon;
        fill_tip(&mut nid, tip);
        Shell_NotifyIconW(NIM_ADD, &nid) != 0
    }

    unsafe fn update_tip(hwnd: HWND, tip: &str) {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid.uFlags = NIF_TIP;
        fill_tip(&mut nid, tip);
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }

    unsafe fn delete_icon(hwnd: HWND) {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    unsafe fn append_item(menu: HMENU, flags: u32, id: usize, label: &str) {
        let w = wide(label);
        AppendMenuW(menu, flags, id, w.as_ptr());
    }

    unsafe fn show_context_menu(hwnd: HWND, ctx: &WndCtx) {
        let snap = ctx.state.lock().map(|g| g.clone()).unwrap_or_default();
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }

        let play_text = if snap.playing { "Pause" } else { "Play" };
        let skip_flags = if snap.can_skip { MF_STRING } else { MF_STRING | MF_GRAYED };
        append_item(menu, MF_STRING, ID_PLAY_PAUSE, play_text);
        append_item(menu, skip_flags, ID_NEXT, "Next");
        append_item(menu, skip_flags, ID_PREV, "Previous");
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        // Sleep timer submenu
        let sleep_menu = CreatePopupMenu();
        if !sleep_menu.is_null() {
            append_item(sleep_menu, MF_STRING, ID_SLEEP_5, "5 minutes");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_10, "10 minutes");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_15, "15 minutes");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_30, "30 minutes");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_45, "45 minutes");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_60, "1 hour");
            append_item(sleep_menu, MF_STRING, ID_SLEEP_120, "2 hours");
            AppendMenuW(sleep_menu, MF_SEPARATOR, 0, null());
            let cancel_flags = if snap.sleep_left.is_some() {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            append_item(sleep_menu, cancel_flags, ID_SLEEP_CANCEL, "Cancel timer");

            let sleep_title = match &snap.sleep_left {
                Some(l) => format!("Sleep timer ({l} left)"),
                None => "Sleep timer".to_owned(),
            };
            append_item(menu, MF_POPUP, sleep_menu as usize, &sleep_title);
        }

        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        append_item(menu, MF_STRING, ID_TOGGLE_WIN, "Show/Hide window");
        let top_flags = if snap.always_on_top { MF_STRING | MF_CHECKED } else { MF_STRING };
        append_item(menu, top_flags, ID_ON_TOP, "Always on top");
        let close_flags = if snap.close_to_tray { MF_STRING | MF_CHECKED } else { MF_STRING };
        append_item(menu, close_flags, ID_CLOSE_TO_TRAY, "Close to tray");
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        append_item(menu, MF_STRING, ID_QUIT, "Quit");

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            hwnd,
            null(),
        ) as usize;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        let cmd = match chosen {
            ID_PLAY_PAUSE => Some(TrayCmd::PlayPause),
            ID_NEXT => Some(TrayCmd::Next),
            ID_PREV => Some(TrayCmd::Previous),
            ID_SLEEP_5 => Some(TrayCmd::Sleep(5)),
            ID_SLEEP_10 => Some(TrayCmd::Sleep(10)),
            ID_SLEEP_15 => Some(TrayCmd::Sleep(15)),
            ID_SLEEP_30 => Some(TrayCmd::Sleep(30)),
            ID_SLEEP_45 => Some(TrayCmd::Sleep(45)),
            ID_SLEEP_60 => Some(TrayCmd::Sleep(60)),
            ID_SLEEP_120 => Some(TrayCmd::Sleep(120)),
            ID_SLEEP_CANCEL => Some(TrayCmd::Sleep(0)),
            ID_TOGGLE_WIN => Some(TrayCmd::ToggleWindow),
            ID_ON_TOP => Some(TrayCmd::ToggleAlwaysOnTop),
            ID_CLOSE_TO_TRAY => Some(TrayCmd::ToggleCloseToTray),
            ID_QUIT => Some(TrayCmd::Quit),
            _ => None,
        };
        if let Some(c) = cmd {
            let _ = ctx.tx.send(c);
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WndCtx;
        if !ptr.is_null() {
            let ctx = &*ptr;
            if msg == ctx.taskbar_created_msg && msg != 0 {
                let tip = ctx.state.lock().map(|g| g.tooltip.clone()).unwrap_or_else(|_| "NeuroKaraoke".into());
                let _ = add_icon(hwnd, ctx.icon, &tip);
                return 0;
            }
            match msg {
                WM_TRAY_ICON => {
                    let ev = (lparam & 0xFFFF) as u32;
                    match ev {
                        WM_LBUTTONUP => {
                            let _ = ctx.tx.send(TrayCmd::ToggleWindow);
                        }
                        WM_RBUTTONUP | WM_CONTEXTMENU => {
                            show_context_menu(hwnd, ctx);
                        }
                        _ => {}
                    }
                    return 0;
                }
                WM_TRAY_UPDATE => {
                    if let Ok(g) = ctx.state.lock() {
                        update_tip(hwnd, &g.tooltip);
                    }
                    return 0;
                }
                WM_CLOSE => {
                    delete_icon(hwnd);
                    DestroyWindow(hwnd);
                    return 0;
                }
                WM_DESTROY => {
                    delete_icon(hwnd);
                    PostQuitMessage(0);
                    return 0;
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub struct SystemTray {
        state: Arc<Mutex<TraySnapshot>>,
        tray_hwnd: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl SystemTray {
        pub fn start(initial: TraySnapshot, tx: Sender<TrayCmd>) -> Result<Self, String> {
            let state = Arc::new(Mutex::new(initial));
            let state_bg = state.clone();
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<isize, String>>(1);

            let thread = std::thread::Builder::new()
                .name("nk-gpui-tray".into())
                .spawn(move || unsafe {
                    let hinstance = GetModuleHandleW(null());
                    let class_name = wide("NeuroKaraokeGpuiTrayWnd");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinstance,
                        lpszClassName: class_name.as_ptr(),
                        ..std::mem::zeroed()
                    };
                    RegisterClassW(&wc);

                    let hwnd = CreateWindowExW(
                        0,
                        class_name.as_ptr(),
                        class_name.as_ptr(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        null_mut(),
                        null_mut(),
                        hinstance,
                        null(),
                    );
                    if hwnd.is_null() {
                        let err = GetLastError();
                        let _ = ready_tx.send(Err(format!("CreateWindowExW failed (err={err})")));
                        return;
                    }

                    // Load bundled resource 1 ICON (neurokaraoke.ico from app.rc) at small tray size for sharp HiDPI.
                    let cx_sm = GetSystemMetrics(SM_CXSMICON).max(16);
                    let cy_sm = GetSystemMetrics(SM_CYSMICON).max(16);
                    let loaded_icon = LoadImageW(
                        hinstance,
                        1usize as *const u16,
                        IMAGE_ICON,
                        cx_sm,
                        cy_sm,
                        LR_DEFAULTCOLOR,
                    ) as HICON;
                    let (icon, owns_icon) = if !loaded_icon.is_null() {
                        (loaded_icon, true)
                    } else {
                        let res_icon = LoadIconW(hinstance, 1usize as *const u16);
                        if !res_icon.is_null() {
                            (res_icon, false)
                        } else {
                            (LoadIconW(null_mut(), IDI_APPLICATION), false)
                        }
                    };

                    let taskbar_msg_name = wide("TaskbarCreated");
                    let taskbar_created_msg = RegisterWindowMessageW(taskbar_msg_name.as_ptr());

                    let ctx = Box::new(WndCtx {
                        state: state_bg.clone(),
                        tx,
                        icon,
                        taskbar_created_msg,
                    });
                    let ctx_ptr = Box::into_raw(ctx);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);

                    let tip = state_bg
                        .lock()
                        .map(|g| g.tooltip.clone())
                        .unwrap_or_else(|_| "NeuroKaraoke".into());
                    if !add_icon(hwnd, icon, &tip) {
                        let err = GetLastError();
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        drop(Box::from_raw(ctx_ptr));
                        DestroyWindow(hwnd);
                        if owns_icon {
                            DestroyIcon(icon);
                        }
                        let _ = ready_tx.send(Err(format!("Shell_NotifyIconW(NIM_ADD) failed (err={err})")));
                        return;
                    }

                    let _ = ready_tx.send(Ok(hwnd as isize));

                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ctx_ptr));
                    if owns_icon {
                        DestroyIcon(icon);
                    }
                })
                .map_err(|e| e.to_string())?;

            let tray_hwnd = ready_rx
                .recv()
                .map_err(|_| "tray thread exited early".to_owned())??;

            Ok(Self {
                state,
                tray_hwnd,
                thread: Some(thread),
            })
        }

        pub fn update(&self, snap: TraySnapshot) {
            let tip_changed = if let Ok(mut g) = self.state.lock() {
                let changed = g.tooltip != snap.tooltip;
                *g = snap;
                changed
            } else {
                false
            };
            if tip_changed && self.tray_hwnd != 0 {
                unsafe {
                    PostMessageW(self.tray_hwnd as HWND, WM_TRAY_UPDATE, 0, 0);
                }
            }
        }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            if self.tray_hwnd != 0 {
                unsafe {
                    PostMessageW(self.tray_hwnd as HWND, WM_CLOSE, 0, 0);
                }
                self.tray_hwnd = 0;
            }
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    // GPUI has no portable always-on-top or hide; the app minimizes (Linux) or hides itself
    // (macOS) through GPUI instead, see `NeuroApp::apply_window_act`.
    pub fn set_always_on_top(_hwnd: isize, _on: bool) {}
    pub fn hide_window(_hwnd: isize) {}
    pub fn show_window(_hwnd: isize) {}
    pub fn toggle_window(_hwnd: isize) {}
    pub fn set_window_title(_hwnd: isize, _title: &str) {}

    #[cfg(target_os = "linux")]
    pub use super::linux::SystemTray;
    #[cfg(target_os = "macos")]
    pub use super::macos::SystemTray;

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub struct SystemTray;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    impl SystemTray {
        pub fn start(_initial: super::TraySnapshot, _tx: std::sync::mpsc::Sender<super::TrayCmd>) -> Result<Self, String> {
            Err("tray not supported on this platform".into())
        }
        pub fn update(&self, _snap: super::TraySnapshot) {}
    }
}

/// StatusNotifierItem tray (KDE, Xfce, Cinnamon, GNOME with the AppIndicator extension…).
#[cfg(target_os = "linux")]
mod linux {
    use super::{menu_model, MenuEntry, TrayCmd, TraySnapshot};
    use ksni::blocking::TrayMethods;
    use std::sync::mpsc::Sender;

    struct Tray {
        snap: TraySnapshot,
        icons: Vec<ksni::Icon>,
        tx: Sender<TrayCmd>,
    }

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            "neurokaraoke".into()
        }
        fn title(&self) -> String {
            "Neuro Karaoke".into()
        }
        fn category(&self) -> ksni::Category {
            ksni::Category::ApplicationStatus
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icons.clone()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip { title: self.snap.tooltip.clone(), ..Default::default() }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.tx.send(TrayCmd::ToggleWindow);
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            menu_model(&self.snap, false).into_iter().map(to_ksni).collect()
        }
    }

    fn to_ksni(entry: MenuEntry) -> ksni::MenuItem<Tray> {
        match entry {
            MenuEntry::Separator => ksni::MenuItem::Separator,
            MenuEntry::Submenu { label, items } => ksni::menu::SubMenu {
                label,
                submenu: items.into_iter().map(to_ksni).collect(),
                ..Default::default()
            }
            .into(),
            MenuEntry::Item { label, enabled, checked: None, cmd } => ksni::menu::StandardItem {
                label,
                enabled,
                activate: Box::new(move |t: &mut Tray| {
                    let _ = t.tx.send(cmd);
                }),
                ..Default::default()
            }
            .into(),
            MenuEntry::Item { label, enabled, checked: Some(checked), cmd } => ksni::menu::CheckmarkItem {
                label,
                enabled,
                checked,
                activate: Box::new(move |t: &mut Tray| {
                    let _ = t.tx.send(cmd);
                }),
                ..Default::default()
            }
            .into(),
        }
    }

    /// StatusNotifierItem pixmaps are ARGB32 in network byte order.
    fn icon(png: &[u8]) -> Option<ksni::Icon> {
        let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.into_rgba8();
        let (width, height) = img.dimensions();
        let mut data = img.into_raw();
        for px in data.chunks_exact_mut(4) {
            px.rotate_right(1);
        }
        Some(ksni::Icon { width: width as i32, height: height as i32, data })
    }

    /// Flatpak and Snap need an extra permission to own the bus name the spec asks for, so
    /// skip it there (hosts still find the item through the watcher).
    fn in_sandbox() -> bool {
        std::path::Path::new("/.flatpak-info").exists()
            || std::fs::read_to_string("/proc/self/cgroup")
                .is_ok_and(|c| c.lines().any(|l| l.rsplit('/').next().is_some_and(|unit| unit.starts_with("snap."))))
    }

    pub struct SystemTray {
        handle: ksni::blocking::Handle<Tray>,
    }

    impl SystemTray {
        pub fn start(initial: TraySnapshot, tx: Sender<TrayCmd>) -> Result<Self, String> {
            let icons = [&include_bytes!("../assets/icon-64.png")[..], &include_bytes!("../assets/icon-256.png")[..]]
                .into_iter()
                .filter_map(icon)
                .collect();
            let tray = Tray { snap: initial, icons, tx };
            let handle = tray.disable_dbus_name(in_sandbox()).spawn().map_err(|e| e.to_string())?;
            Ok(Self { handle })
        }

        pub fn update(&self, snap: TraySnapshot) {
            self.handle.update(|t| t.snap = snap);
        }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            self.handle.shutdown().wait();
        }
    }

    /// Talks to the tray over D-Bus the way a desktop's tray host does.
    /// Run with `dbus-run-session -- cargo test -p nk-gpui -- --ignored tray`.
    #[cfg(test)]
    mod bus_tests {
        use super::*;
        use std::process::Command;
        use std::sync::mpsc;
        use std::time::Duration;

        fn gdbus(args: &[&str]) -> String {
            let out = Command::new("gdbus").arg("call").arg("--session").args(args).output().expect("run gdbus");
            assert!(out.status.success(), "gdbus {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        }

        fn tray_name() -> String {
            let prefix = format!("org.kde.StatusNotifierItem-{}-", std::process::id());
            for _ in 0..50 {
                let names = gdbus(&["--dest", "org.freedesktop.DBus", "--object-path", "/org/freedesktop/DBus", "--method", "org.freedesktop.DBus.ListNames"]);
                if let Some(start) = names.find(&prefix) {
                    let end = names[start..].find('\'').unwrap();
                    return names[start..start + end].to_owned();
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            panic!("the tray never appeared on the bus");
        }

        fn layout(name: &str) -> String {
            gdbus(&["--dest", name, "--object-path", "/MenuBar", "--method", "com.canonical.dbusmenu.GetLayout", "--", "0", "-1", "[]"])
        }

        /// The dbusmenu id of the item labelled `label`.
        fn item_id(layout: &str, label: &str) -> String {
            let at = layout.find(&format!("'label': <'{label}'>")).unwrap_or_else(|| panic!("no {label} in {layout}"));
            let open = layout[..at].rfind("<(").unwrap();
            layout[open + 2..].split(',').next().unwrap().to_owned()
        }

        #[test]
        #[ignore = "needs a D-Bus session bus"]
        fn tray_answers_clicks_and_menu_items_over_dbus() {
            let (tx, rx) = mpsc::channel();
            let snap = TraySnapshot { playing: true, ..TraySnapshot::default() };
            let tray = SystemTray::start(snap, tx).expect("start the tray");
            let name = tray_name();

            gdbus(&["--dest", &name, "--object-path", "/StatusNotifierItem", "--method", "org.kde.StatusNotifierItem.Activate", "0", "0"]);
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), TrayCmd::ToggleWindow);

            let menu = layout(&name);
            for label in ["Pause", "Next", "Previous", "Sleep timer", "Show/Hide window", "Close to tray", "Quit", "1 hour"] {
                assert!(menu.contains(&format!("'label': <'{label}'>")), "{label} missing from {menu}");
            }
            assert!(!menu.contains("Always on top"));

            let id = item_id(&menu, "30 minutes");
            gdbus(&["--dest", &name, "--object-path", "/MenuBar", "--method", "com.canonical.dbusmenu.Event", &id, "clicked", "<''>", "0"]);
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), TrayCmd::Sleep(30));

            tray.update(TraySnapshot { playing: false, sleep_left: Some("29:59".into()), ..TraySnapshot::default() });
            let menu = layout(&name);
            assert!(menu.contains("'label': <'Play'>"), "{menu}");
            assert!(menu.contains("'label': <'Sleep timer (29:59 left)'>"), "{menu}");

            let id = item_id(&menu, "Quit");
            gdbus(&["--dest", &name, "--object-path", "/MenuBar", "--method", "com.canonical.dbusmenu.Event", &id, "clicked", "<''>", "0"]);
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), TrayCmd::Quit);
            drop(tray);
        }
    }
}

/// Menu-bar status item. Everything here runs on the main thread, where GPUI runs the app.
#[cfg(target_os = "macos")]
mod macos {
    use super::{menu_model, MenuEntry, TrayCmd, TraySnapshot};
    use objc2::rc::Retained;
    use objc2::{define_class, msg_send, sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
    use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSSize, NSString};
    use std::sync::mpsc::Sender;

    struct Ivars {
        tx: Sender<TrayCmd>,
    }

    define_class!(
        #[unsafe(super = NSObject)]
        #[thread_kind = MainThreadOnly]
        #[ivars = Ivars]
        struct MenuTarget;

        unsafe impl NSObjectProtocol for MenuTarget {}

        impl MenuTarget {
            #[unsafe(method(activated:))]
            fn activated(&self, sender: &NSMenuItem) {
                if let Some(cmd) = TrayCmd::from_tag(sender.tag()) {
                    let _ = self.ivars().tx.send(cmd);
                }
            }
        }
    );

    impl MenuTarget {
        fn new(mtm: MainThreadMarker, tx: Sender<TrayCmd>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(Ivars { tx });
            unsafe { msg_send![super(this), init] }
        }
    }

    fn build_menu(entries: Vec<MenuEntry>, target: &MenuTarget, mtm: MainThreadMarker) -> Retained<NSMenu> {
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        for entry in entries {
            let item = match entry {
                MenuEntry::Separator => NSMenuItem::separatorItem(mtm),
                MenuEntry::Submenu { label, items } => {
                    let item = NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(&label));
                    item.setSubmenu(Some(&build_menu(items, target, mtm)));
                    item
                }
                MenuEntry::Item { label, enabled, checked, cmd } => {
                    let item = NSMenuItem::new(mtm);
                    item.setTitle(&NSString::from_str(&label));
                    item.setEnabled(enabled);
                    item.setTag(cmd.tag());
                    if let Some(on) = checked {
                        item.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
                    }
                    unsafe {
                        item.setTarget(Some(target));
                        item.setAction(Some(sel!(activated:)));
                    }
                    item
                }
            };
            menu.addItem(&item);
        }
        menu
    }

    pub struct SystemTray {
        item: Retained<NSStatusItem>,
        target: Retained<MenuTarget>,
        mtm: MainThreadMarker,
    }

    impl SystemTray {
        pub fn start(initial: TraySnapshot, tx: Sender<TrayCmd>) -> Result<Self, String> {
            let mtm = MainThreadMarker::new().ok_or("the tray must be created on the main thread")?;
            let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            let target = MenuTarget::new(mtm, tx);
            if let Some(button) = item.button(mtm) {
                let data = NSData::with_bytes(include_bytes!("../assets/icon-64.png"));
                if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                    image.setSize(NSSize { width: 18.0, height: 18.0 });
                    button.setImage(Some(&image));
                }
            }
            let tray = Self { item, target, mtm };
            tray.update(initial);
            Ok(tray)
        }

        pub fn update(&self, snap: TraySnapshot) {
            if let Some(button) = self.item.button(self.mtm) {
                button.setToolTip(Some(&NSString::from_str(&snap.tooltip)));
            }
            let menu = build_menu(menu_model(&snap, false), &self.target, self.mtm);
            self.item.setMenu(Some(&menu));
        }
    }

    impl Drop for SystemTray {
        fn drop(&mut self) {
            NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
        }
    }
}

pub use imp::{hide_window, set_always_on_top, set_window_title, show_window, toggle_window, SystemTray};
