use reqwest::Url;
use std::path::Path;
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, DownloadStartingEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::HWND,
    core::{BOOL, HSTRING, Interface, PWSTR},
};

pub(crate) const SITE: &str = "https://www.douyin.com/";

pub(crate) fn official(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https"
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.host_str()
                .is_some_and(|h| h == "douyin.com" || h.ends_with(".douyin.com"))
    })
}

pub(super) fn pump_messages(ms: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let mut message = MSG::default();
        for _ in 0..128 {
            if PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) == 0 {
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    ms,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                break;
            }
            if message.message == WM_QUIT {
                return false;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

fn wait<T>(rx: std::sync::mpsc::Receiver<T>, active: impl Fn() -> bool) -> webview2_com::Result<T> {
    let stop = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while active() && std::time::Instant::now() < stop && pump_messages(35) {
        match rx.try_recv() {
            Ok(value) => return Ok(value),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => break,
        }
    }
    Err(webview2_com::Error::TaskCanceled)
}

pub(crate) fn environment(
    dir: &Path,
    active: impl Fn() -> bool,
) -> webview2_com::Result<ICoreWebView2Environment> {
    use webview2_com::CreateCoreWebView2EnvironmentCompletedHandler;
    use windows::core::PCWSTR;

    let (tx, rx) = std::sync::mpsc::channel();
    let data = HSTRING::from(dir.join("BrowserData").as_path());
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
            let _ = tx.send((status, env));
            Ok(())
        }));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, None, &handler)?;
    }
    let (status, env) = wait(rx, active)?;
    status?;
    env.ok_or(webview2_com::Error::TaskCanceled)
}

pub(crate) fn controller(
    env: &ICoreWebView2Environment,
    parent: HWND,
    active: impl Fn() -> bool,
) -> webview2_com::Result<ICoreWebView2Controller> {
    let (tx, rx) = std::sync::mpsc::channel();
    let callback = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |status, controller| {
            let _ = tx.send((status, controller));
            Ok(())
        },
    ));
    unsafe {
        env.CreateCoreWebView2Controller(parent, &callback)?;
    }
    let (status, control) = wait(rx, active)?;
    status?;
    control.ok_or(webview2_com::Error::TaskCanceled)
}

pub(crate) fn navigate(
    controller: &ICoreWebView2Controller,
    url: &str,
    status: std::rc::Rc<std::cell::Cell<Option<i32>>>,
) -> windows::core::Result<()> {
    let pending = status.clone();
    let mut token = 0;
    unsafe {
        let view = controller.CoreWebView2()?;
        let settings = view.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let allowed = official(&take_pwstr(uri));
                    if allowed {
                        pending.set(None);
                    }
                    args.SetCancel(!allowed)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut ok = BOOL::default();
                    args.IsSuccess(&mut ok)?;
                    let mut http = 0;
                    if let Ok(info) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        let _ = info.HttpStatusCode(&mut http);
                    }
                    let code = if !ok.as_bool() && http < 400 {
                        -1
                    } else {
                        http
                    };
                    status.set(Some(code));
                }
                Ok(())
            })),
            &mut token,
        )?;
        controller.SetIsVisible(true)?;
        view.Navigate(&HSTRING::from(url))
    }
}
