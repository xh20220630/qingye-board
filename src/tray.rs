//! Windows system tray integration and close/minimize-to-tray helpers.
//!
//! GPUI does not expose a cross-platform tray API, so GXboard registers a
//! Shell_NotifyIconW icon on a dedicated Win32 window and thread.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, IDI_APPLICATION, LoadIconW, MF_STRING, MSG,
    MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT, RegisterClassW,
    SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, UnregisterClassW, WM_APP, WM_CLOSE, WM_LBUTTONUP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_POPUP,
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
        let show = wide("显示");
        let exit = wide("退出");
        AppendMenuW(menu, MF_STRING, 1, show.as_ptr());
        AppendMenuW(menu, MF_STRING, 2, exit.as_ptr());
        let mut point: POINT = std::mem::zeroed();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        let _ = PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if command == 1 {
            show_main_window();
        } else if command == 2 {
            request_exit();
        }
    }
}

unsafe extern "system" fn tray_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == TRAY_CALLBACK_MESSAGE {
            match lparam as u32 {
                WM_LBUTTONUP => show_main_window(),
                WM_RBUTTONUP => show_tray_menu(hwnd),
                _ => {}
            }
            return 0;
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

unsafe fn tray_thread() {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("GXboardTrayWindow");
        let class = WNDCLASSW {
            lpfnWndProc: Some(tray_window_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            STARTED.store(false, Ordering::SeqCst);
            return;
        }

        // TrackPopupMenu needs a top-level window that can take foreground focus.
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            UnregisterClassW(class_name.as_ptr(), instance);
            STARTED.store(false, Ordering::SeqCst);
            return;
        }
        let icon = LoadIconW(instance, 1usize as *const u16);
        let hicon = if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        };
        let mut added = false;
        loop {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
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
            MsgWaitForMultipleObjects(0, null(), 0, 160, QS_ALLINPUT);
        }
        DestroyWindow(hwnd);
        UnregisterClassW(class_name.as_ptr(), instance);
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
