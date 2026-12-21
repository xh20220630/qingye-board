//! Windows system tray integration and close/minimize-to-tray helpers.
//!
//! GPUI does not expose a cross-platform tray API, so GXboard owns a tiny
//! message-only Win32 window and registers a Shell_NotifyIconW icon from a
//! background thread. The main window is found by its title and shown/hidden
//! with user32. Settings are synchronized through atomics.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, FindWindowW, GetCursorPos,
    IDI_APPLICATION, LoadIconW, MF_STRING, MSG, PeekMessageW, PostMessageW, SW_HIDE, SW_RESTORE,
    SW_SHOW, SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, WM_APP,
    WM_CLOSE, WM_LBUTTONDBLCLK, WM_RBUTTONUP,
};

static STARTED: AtomicBool = AtomicBool::new(false);
// 组件预览不实例化主工作区，不会调用 configure，默认状态也要禁用托盘拦截。
static ENABLED: AtomicBool = AtomicBool::new(!crate::DEVELOPMENT);
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static MINIMIZE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

pub const TITLE: &str = concat!("qingye_board ", env!("CARGO_PKG_VERSION"));
const TRAY_CALLBACK_MESSAGE: u32 = WM_APP + 1;

pub fn configure(tray_enabled: bool, close_to_tray: bool, minimize_to_tray: bool) {
    // 设置页和助手都会重新配置托盘，开发进程始终允许关闭且不会隐藏。
    ENABLED.store(tray_enabled && !crate::DEVELOPMENT, Ordering::Relaxed);
    CLOSE_TO_TRAY.store(close_to_tray, Ordering::Relaxed);
    MINIMIZE_TO_TRAY.store(minimize_to_tray, Ordering::Relaxed);
}

pub fn should_intercept_close() -> bool {
    !EXIT_REQUESTED.load(Ordering::Relaxed)
        && ENABLED.load(Ordering::Relaxed)
        && CLOSE_TO_TRAY.load(Ordering::Relaxed)
}

pub fn minimize_to_tray() -> bool {
    !EXIT_REQUESTED.load(Ordering::Relaxed)
        && ENABLED.load(Ordering::Relaxed)
        && MINIMIZE_TO_TRAY.load(Ordering::Relaxed)
}

#[allow(dead_code)]
pub fn exit_requested() -> bool {
    EXIT_REQUESTED.load(Ordering::Relaxed)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn find_main_window() -> HWND {
    let title = wide(TITLE);
    unsafe { FindWindowW(null(), title.as_ptr()) }
}

/// Hides the real GPUI window while leaving its process and event loop alive.
pub fn hide_main_window() {
    let hwnd = find_main_window();
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

pub fn show_main_window() {
    let hwnd = find_main_window();
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn request_exit() {
    EXIT_REQUESTED.store(true, Ordering::Relaxed);
    let hwnd = find_main_window();
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
}

pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let result = std::thread::Builder::new()
        .name("gxboard-tray".to_string())
        .spawn(|| unsafe { tray_thread() });
    if result.is_err() {
        STARTED.store(false, Ordering::SeqCst);
    }
}

fn make_nid(hwnd: HWND, hicon: *mut c_void) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = TRAY_CALLBACK_MESSAGE;
    nid.hIcon = hicon;
    let tip = wide("qingye_board · 青也的个人工作台");
    for (slot, unit) in nid.szTip.iter_mut().zip(tip.into_iter()) {
        *slot = unit;
    }
    nid
}

unsafe fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let show = wide("显示 qingye_board");
        let exit = wide("退出 qingye_board");
        AppendMenuW(menu, MF_STRING, 1, show.as_ptr());
        AppendMenuW(menu, MF_STRING, 2, exit.as_ptr());
        let mut point: POINT = std::mem::zeroed();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        let _ = PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(menu);
        if command == 1 {
            show_main_window();
        } else if command == 2 {
            request_exit();
        }
    }
}

unsafe fn tray_thread() {
    unsafe {
        let class_name = wide("STATIC");
        let window_name = wide("GXboardTrayMessageWindow");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            window_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            windows_sys::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            STARTED.store(false, Ordering::SeqCst);
            return;
        }
        let icon = LoadIconW(GetModuleHandleW(null()), 1usize as *const u16);
        let hicon = if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        };
        let mut added = false;
        loop {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, 1) != 0 {
                if msg.message == TRAY_CALLBACK_MESSAGE {
                    let event = (msg.lParam as usize & 0xffff) as u32;
                    if event == WM_LBUTTONDBLCLK {
                        show_main_window();
                    } else if event == WM_RBUTTONUP {
                        show_tray_menu(hwnd);
                    }
                }
            }
            let want = ENABLED.load(Ordering::Relaxed) && !EXIT_REQUESTED.load(Ordering::Relaxed);
            if want != added {
                let nid = make_nid(hwnd, hicon);
                let message = if want { NIM_ADD } else { NIM_DELETE };
                if Shell_NotifyIconW(message, &nid) != 0 {
                    added = want;
                }
            }
            if EXIT_REQUESTED.load(Ordering::Relaxed) && !added {
                break;
            }
            std::thread::sleep(Duration::from_millis(160));
        }
    }
}

/// 保留旧的 Run 值名，升级后的程序覆盖同一条启动路径，避免重复启动。
pub fn set_launch_at_startup(enabled: bool) {
    // 防止调试偏好覆盖或删除正式客户端的系统启动项。
    if crate::DEVELOPMENT {
        return;
    }
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg.exe");
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        command
            .args(["add", key, "/v", "GXboard", "/t", "REG_SZ", "/d"])
            .arg(format!("\"{}\"", exe.display()))
            .arg("/f");
    } else {
        command.args(["delete", key, "/v", "GXboard", "/f"]);
    }
    let _ = command.output();
}
