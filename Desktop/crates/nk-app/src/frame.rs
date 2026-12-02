//! Window frame handling: custom title bar dragging/close on Windows and macOS, plus Windows
//! shadow and Win11 rounded corners (Linux keeps the native OS frame for compositor corners and
//! shadows). Minimise, maximise and edge resizing use the Slint window's own properties (see app.slint).
use crate::app::with_app;
use crate::AppWindow;
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;

pub fn install(window: &AppWindow) {
    let theme = window.global::<crate::Theme>();
    theme.set_is_macos(cfg!(target_os = "macos"));
    theme.set_is_linux(cfg!(target_os = "linux"));
    let weak = window.as_weak();
    window.on_win_drag(move || {
        let Some(w) = weak.upgrade() else { return };
        w.window().with_winit_window(|ww| ww.drag_window().ok());
        // Windows sends the button release when the OS move ends. Elsewhere it never arrives,
        // so the bar would keep the mouse grab and take the next click: release it here.
        #[cfg(not(windows))]
        w.window().dispatch_event(slint::platform::WindowEvent::PointerReleased {
            position: slint::LogicalPosition::default(),
            button: slint::platform::PointerEventButton::Left,
        });
    });
    let weak = window.as_weak();
    window.on_win_close(move || {
        // What the OS close button did: to the tray, or quit.
        with_app(|a| a.close_requested());
        if let Some(w) = weak.upgrade() {
            let _ = w.hide();
        }
    });
    style(window);
}

/// The shadow and (Windows 11) rounded corners, once the OS window exists (the backend creates
/// it after the event loop starts).
fn style(window: &AppWindow) {
    let weak = window.as_weak();
    let _ = slint::spawn_local(async move {
        let Some(w) = weak.upgrade() else { return };
        let Ok(ww) = w.window().winit_window().await else { return };
        #[cfg(windows)]
        {
            use slint::winit_030::winit::platform::windows::WindowExtWindows;
            ww.set_undecorated_shadow(true);
            round_corners(&ww);
            keep_caption_hidden(&ww);
        }
        // Holding the winit window past a hide would keep it on screen: let it go now.
        drop(ww);
    });
}

#[cfg(windows)]
fn round_corners(ww: &slint::winit_030::winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    let Ok(handle) = ww.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let pref = DWMWCP_ROUND;
    // Windows 10 doesn't know the attribute and returns an error; nothing to do there.
    unsafe {
        DwmSetWindowAttribute(
            h.hwnd.get() as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const pref).cast(),
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// The window keeps its caption style (for the shadow and snapping) but draws its own title bar
/// over the whole window. Windows still paints the old caption on top of it when the window is
/// activated or deactivated, and when the title changes (every new song): stop both.
#[cfg(windows)]
fn keep_caption_hidden(ww: &slint::winit_030::winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    let Ok(handle) = ww.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    unsafe {
        SetWindowSubclass(h.hwnd.get() as _, Some(caption_proc), 1, 0);
    }
}

#[cfg(windows)]
unsafe extern "system" fn caption_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::Shell::DefSubclassProc;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_STYLE, WM_NCACTIVATE, WM_SETTEXT, WS_VISIBLE,
    };
    unsafe {
        match msg {
            // -1: "don't repaint the non-client area" (winit still sees the activation).
            WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wparam, -1),
            // Setting the text repaints the caption of a visible window: hide the style bit for
            // the call (the window itself doesn't disappear).
            WM_SETTEXT => {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let visible = style & WS_VISIBLE as isize != 0;
                if visible {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_VISIBLE as isize));
                }
                let r = DefSubclassProc(hwnd, msg, wparam, lparam);
                if visible {
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style);
                }
                r
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}
