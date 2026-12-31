use crate::app::GxboardApp;
use gpui::{App, Entity, Window};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
};

const REQUESTS: &[&str] = &["--cast", "--logic-canvas", "--voice-studio", ""];

// 只有调试构建允许换一个实例名，用来和正在运行的正式窗口并排验证界面。
#[cfg(all(debug_assertions, feature = "dev-tools"))]
fn namespace() -> String {
    std::env::var("QINGYE_INSTANCE").unwrap_or_default()
}

#[cfg(not(all(debug_assertions, feature = "dev-tools")))]
fn namespace() -> String {
    String::new()
}

pub struct Instance(Vec<OwnedHandle>);

impl Instance {
    pub fn claim() -> io::Result<Option<Self>> {
        let mut handles = Vec::new();
        let mut running = false;
        // 最后一个事件是实例标记。先建立所有入口，保证主窗口还在初始化时也能收到第二次启动请求。
        for command in REQUESTS {
            let name: Vec<u16> = format!("Local\\QingyeBoard.Desktop{command}{}", namespace())
                .encode_utf16()
                .chain([0])
                .collect();
            let raw = unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            running = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            handles.push(unsafe { OwnedHandle::from_raw_handle(raw) });
        }
        if running {
            let arg = argument();
            let i = REQUESTS
                .iter()
                .position(|s| *s == arg)
                .unwrap_or(REQUESTS.len() - 1);
            if unsafe { SetEvent(handles[i].as_raw_handle()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(None);
        }
        Ok(Some(Self(handles)))
    }

    pub fn connect(self, owner: &Entity<GxboardApp>, window: &mut Window, cx: &mut App) {
        let startup = argument();
        let app = owner.downgrade();
        if !startup.is_empty() {
            let handle = app.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |app, cx| open(&startup, app, cx));
            });
        }
        window
            .spawn(cx, async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    for (i, event) in self.0.iter().enumerate() {
                        if unsafe { WaitForSingleObject(event.as_raw_handle(), 0) } != WAIT_OBJECT_0
                        {
                            continue;
                        }
                        if app
                            .update_in(cx, |app, window, cx| {
                                if !crate::DEVELOPMENT {
                                    crate::tray::show_main_window();
                                }
                                window.activate_window();
                                open(REQUESTS[i], app, cx);
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            })
            .detach();
    }
}

fn argument() -> String {
    std::env::args_os()
        .nth(1)
        .and_then(|arg| arg.into_string().ok())
        .unwrap_or_default()
}

fn open(command: &str, app: &mut GxboardApp, cx: &mut gpui::Context<GxboardApp>) {
    match command {
        "--cast" => app.open_cast(cx),
        "--logic-canvas" => app.open_logic_canvas(cx),
        "--voice-studio" => app.open_voice_studio(cx),
        _ => {}
    }
}
