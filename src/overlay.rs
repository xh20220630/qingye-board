use gpui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, IsIconic, MA_NOACTIVATE, SW_RESTORE,
            SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
            SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_MOUSEACTIVATE, WM_NCDESTROY,
            WS_EX_NOACTIVATE, WS_EX_TOPMOST,
        },
    },
};

fn hwnd(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

// GPUI 默认在 WM_MOUSEACTIVATE 激活窗口。悬浮栏保留原窗口焦点，并让原点击继续传递。
unsafe extern "system" fn bar_proc(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    unsafe {
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(window, Some(bar_proc), id);
        }
        DefSubclassProc(window, msg, w, l)
    }
}

pub(crate) fn keep_focus(window: &Window) -> bool {
    let Some(handle) = hwnd(window) else {
        return false;
    };
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        SetWindowLongPtrW(handle, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
        SetWindowSubclass(handle, Some(bar_proc), 1, 0) != 0
    }
}

pub(crate) fn pin(window: &Window) -> bool {
    hwnd(window).is_some_and(|handle| unsafe {
        let required = (WS_EX_TOPMOST | WS_EX_NOACTIVATE) as isize;
        SetWindowPos(
            handle,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        ) != 0
            && GetWindowLongPtrW(handle, GWL_EXSTYLE) & required == required
    })
}

pub(crate) fn options(window: &Window, extent: Size<Pixels>, top: f32, cx: &App) -> WindowOptions {
    let display = window.display(cx);
    let bounds = if let Some(d) = &display {
        let area = d.visible_bounds();
        Bounds::new(
            point(
                (area.right() - extent.width - px(24.)).max(area.origin.x),
                area.origin.y + px(top),
            ),
            extent,
        )
    } else {
        Bounds::centered(None, extent, cx)
    };
    WindowOptions {
        kind: WindowKind::PopUp,
        titlebar: None,
        focus: false,
        show: true,
        display_id: display.as_ref().map(|d| d.id()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        is_resizable: false,
        is_minimizable: false,
        is_movable: true,
        ..Default::default()
    }
}

pub(crate) fn show_main(main: AnyWindowHandle, cx: &mut App) {
    let _ = main.update(cx, |_, window, _| {
        if let Some(handle) = hwnd(window) {
            unsafe {
                ShowWindow(
                    handle,
                    if IsIconic(handle) != 0 {
                        SW_RESTORE
                    } else {
                        SW_SHOW
                    },
                );
                SetForegroundWindow(handle);
            }
        }
    });
}
