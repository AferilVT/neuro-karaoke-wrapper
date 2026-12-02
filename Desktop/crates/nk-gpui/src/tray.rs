//! Native Windows notification-area (system tray) icon + Win32 window helpers
//! (`Always on top`, `Close to tray`, Show/Hide, taskbar title).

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

pub fn hwnd_from_window(window: &gpui::Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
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
    use super::{TrayCmd, TraySnapshot};
    use std::sync::mpsc::Sender;

    pub fn set_always_on_top(_hwnd: isize, _on: bool) {}
    pub fn hide_window(_hwnd: isize) {}
    pub fn show_window(_hwnd: isize) {}
    pub fn toggle_window(_hwnd: isize) {}
    pub fn set_window_title(_hwnd: isize, _title: &str) {}

    pub struct SystemTray;
    impl SystemTray {
        pub fn start(_initial: TraySnapshot, _tx: Sender<TrayCmd>) -> Result<Self, String> {
            Err("tray not supported on this platform".into())
        }
        pub fn update(&self, _snap: TraySnapshot) {}
    }
}

pub use imp::{hide_window, set_always_on_top, set_window_title, show_window, toggle_window, SystemTray};
