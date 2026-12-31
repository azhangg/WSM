//! Windows platform glue: elevation, clipboard, hit testing, dialogs.

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GetWindowRect, IsZoomed, SetWindowLongPtrW, GWLP_WNDPROC, SW_SHOWNORMAL,
    WM_NCHITTEST,
};

const HTCLIENT: LRESULT = 1;
const HTCAPTION: LRESULT = 2;
const HTLEFT: LRESULT = 10;
const HTRIGHT: LRESULT = 11;
const HTTOP: LRESULT = 12;
const HTTOPLEFT: LRESULT = 13;
const HTTOPRIGHT: LRESULT = 14;
const HTBOTTOM: LRESULT = 15;
const HTBOTTOMLEFT: LRESULT = 16;
const HTBOTTOMRIGHT: LRESULT = 17;

static OLD_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static SCALE_BITS: AtomicU32 = AtomicU32::new(0x3f800000); // 1.0f32

pub fn is_admin() -> bool {
    wsm_core::scm::is_admin()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Relaunch the current executable with the "runas" verb (UAC). Returns true when the
/// elevated instance was launched successfully; the caller should then exit.
pub fn relaunch_elevated(params: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let exe_w = wide(&exe.to_string_lossy());
    let verb = wide("runas");
    let params_w = wide(params);
    unsafe {
        let r = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe_w.as_ptr(),
            params_w.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        (r as isize) > 32
    }
}

pub fn show_error_box(title: &str, text: &str) {
    let t = wide(title);
    let m = wide(text);
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            m.as_ptr(),
            t.as_ptr(),
            0x0000_0010,
        );
    }
}

// ---------------------------------------------------------------------------
// Application icon (window / taskbar; the exe icon is embedded by build.rs)
// ---------------------------------------------------------------------------
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon/wsm-256.png");

pub fn app_icon() -> Option<winit::window::Icon> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(APP_ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    let rgba = buf[..info.buffer_size()].to_vec();
    winit::window::Icon::from_rgba(rgba, info.width, info.height).ok()
}

// ---------------------------------------------------------------------------
// Clipboard (arboard)
// ---------------------------------------------------------------------------
pub fn clipboard_get() -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    cb.get_text().ok()
}

pub fn clipboard_set(s: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(s.to_string());
    }
}

// ---------------------------------------------------------------------------
// Explorer
// ---------------------------------------------------------------------------
pub fn open_in_explorer(path: &str) {
    let p = std::path::Path::new(path);
    if p.is_file() {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", p.to_string_lossy()))
            .spawn();
    } else if p.exists() {
        let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
    } else if let Some(parent) = p.parent() {
        if parent.exists() {
            let _ = std::process::Command::new("explorer.exe").arg(parent).spawn();
        }
    }
}

// ---------------------------------------------------------------------------
// Borderless window hit testing (native drag, double-click maximize, snap, resize)
// ---------------------------------------------------------------------------

pub fn set_hit_scale(scale: f32) {
    SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
}

/// Windows' configured double-click interval in seconds.
pub fn double_click_secs() -> f64 {
    let ms = unsafe { GetDoubleClickTime() };
    (ms.max(200) as f64) / 1000.0
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut rect);
        let w = (rect.right - rect.left).max(1) as f32;
        let h = (rect.bottom - rect.top).max(1) as f32;
        let sx = (lparam & 0xFFFF) as i16 as f32;
        let sy = ((lparam >> 16) & 0xFFFF) as i16 as f32;
        let x = sx - rect.left as f32;
        let y = sy - rect.top as f32;
        if IsZoomed(hwnd) == 0 {
            let scale = f32::from_bits(SCALE_BITS.load(Ordering::Relaxed));
            let e = (7.0 * scale).max(5.0);
            let left = x < e;
            let right = x > w - e;
            let top = y < e;
            let bottom = y > h - e;
            if top && left {
                return HTTOPLEFT;
            }
            if top && right {
                return HTTOPRIGHT;
            }
            if bottom && left {
                return HTBOTTOMLEFT;
            }
            if bottom && right {
                return HTBOTTOMRIGHT;
            }
            if left {
                return HTLEFT;
            }
            if right {
                return HTRIGHT;
            }
            if top {
                return HTTOP;
            }
            if bottom {
                return HTBOTTOM;
            }
        }
        let scale = f32::from_bits(SCALE_BITS.load(Ordering::Relaxed));
        let title_h = crate::theme::TITLEBAR_H * scale;
        let buttons_w = 3.0 * crate::theme::TITLEBAR_H * scale;
        if y < title_h && x < w - buttons_w {
            return HTCAPTION;
        }
        return HTCLIENT;
    }
    let old = OLD_WNDPROC.load(Ordering::Acquire);
    if old != 0 {
        let f: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = std::mem::transmute(old);
        return CallWindowProcW(Some(f), hwnd, msg, wparam, lparam);
    }
    windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn hwnd_from_window(window: &winit::window::Window) -> HWND {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(h) = window.window_handle() {
        if let RawWindowHandle::Win32(w) = h.as_raw() {
            return w.hwnd.get() as HWND;
        }
    }
    std::ptr::null_mut()
}

/// Show the borderless window and bring it to the foreground (used on first reveal).
pub fn bring_to_front(window: &winit::window::Window) {
    let hwnd = hwnd_from_window(window);
    if hwnd.is_null() {
        return;
    }
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd,
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW,
        );
        windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
    }
}

pub fn install_hittest(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let proc_ptr: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = wndproc;
        let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc_ptr as usize as isize);
        OLD_WNDPROC.store(old, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// Console attach for CLI mode of the windows-subsystem binary
// ---------------------------------------------------------------------------
extern "C" {
    fn freopen(filename: *const i8, mode: *const i8, stream: *mut c_void) -> *mut c_void;
    fn __acrt_iob_func(index: u32) -> *mut c_void;
}

pub fn attach_parent_console() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_UNKNOWN};
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    unsafe {
        // If stdout is already redirected (pipe / file) or is a valid console handle,
        // leave it alone: re-opening CONOUT$ would hijack the caller's pipe.
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let ty = if h.is_null() || h == INVALID_HANDLE_VALUE {
            FILE_TYPE_UNKNOWN
        } else {
            GetFileType(h)
        };
        if ty != FILE_TYPE_UNKNOWN {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            let out = b"CONOUT$\0";
            let mode = b"w\0";
            freopen(out.as_ptr() as *const i8, mode.as_ptr() as *const i8, __acrt_iob_func(1));
            let err = b"CONOUT$\0";
            let mode2 = b"w\0";
            freopen(err.as_ptr() as *const i8, mode2.as_ptr() as *const i8, __acrt_iob_func(2));
        }
    }
}
