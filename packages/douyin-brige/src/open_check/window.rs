use std::{io::Write, path::Path, ptr, thread, time::Duration};

#[cfg(test)]
use crate::webview::engine::official;
pub(super) use crate::webview::engine::{SITE, controller, environment, navigate};
use tao::platform::windows::WindowExtWindows;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller;
use windows::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDNO, IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_YESNOCANCEL, MessageBoxW,
};

pub(super) fn report(message: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{message}");
}

fn dialog(text: &str, buttons: u32) -> i32 {
    let title: Vec<_> = "青野 · 抖音官网验证\0".encode_utf16().collect();
    let text: Vec<_> = text.encode_utf16().chain([0]).collect();
    // 两个 UTF-16 缓冲区在同步对话框返回前始终有效。
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            buttons | MB_ICONINFORMATION | MB_SETFOREGROUND,
        )
    }
}

pub(crate) fn persistent_directory() -> Result<std::path::PathBuf, &'static str> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("无法定位本机应用数据目录")?;
    profile_root(Path::new(&local))
}

fn profile_root(local: &Path) -> Result<std::path::PathBuf, &'static str> {
    use std::fs;
    let root = local.join("GXboard-dev").join("douyin").join("webview");
    fs::create_dir_all(&root).map_err(|_| "无法创建本机抖音档案")?;
    // 已登录的旧验证档案可原地保留，只记录由本应用生成的目录后缀。
    match fs::read_to_string(root.join("retained.id")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(root.join("default")),
        Err(_) => Err("无法读取抖音档案选择"),
        Ok(name) => {
            let id = name.trim();
            if id.len() != 6 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err("档案编号无效");
            }
            let dir = local.join(format!("qingye-webview-check-{id}"));
            let browser = dir.join("BrowserData");
            if !browser.is_dir() || dir.is_symlink() || browser.is_symlink() {
                return Err("已选择的抖音档案不可用，请检查本机目录");
            }
            Ok(dir)
        }
    }
}

fn resize(controller: &ICoreWebView2Controller, window: &tao::window::Window) {
    let size = window.inner_size();
    let bounds = RECT {
        left: 0,
        top: 0,
        right: size.width as i32,
        bottom: size.height as i32,
    };
    unsafe {
        let _ = controller.SetBounds(bounds);
    }
}

fn browse(
    events: &mut EventLoop<()>,
    dir: &Path,
    repeat: bool,
    smoke: bool,
) -> Result<(), &'static str> {
    let title = if repeat {
        "青野验证 2/2  ·  www.douyin.com  ·  请确认是否仍已登录，无需再扫码，查看后关闭窗口"
    } else {
        "青野验证 1/2  ·  www.douyin.com  ·  点击官网登录并扫码，看到本人头像后关闭此窗口"
    };
    let window = WindowBuilder::new()
        .with_visible(!smoke)
        .with_title(title)
        .with_inner_size(LogicalSize::new(1080., 720.))
        .build(events)
        .map_err(|_| "无法创建验证窗口")?;
    let env = environment(dir, || true).map_err(|e| {
        if let webview2_com::Error::WindowsError(error) = e {
            report(&format!("environment_error={:?}", error.code()));
        }
        "WebView2 环境初始化失败"
    })?;
    let control = controller(&env, HWND(window.hwnd() as _), || true).map_err(|e| {
        if let webview2_com::Error::WindowsError(error) = e {
            report(&format!("controller_error={:?}", error.code()));
        }
        "无法初始化 WebView2 控件"
    })?;
    if smoke {
        unsafe {
            control.Close().map_err(|_| "关闭 WebView2 失败")?;
        }
        return Ok(());
    }
    resize(&control, &window);
    navigate(&control, SITE, Default::default()).map_err(|e| {
        report(&format!("navigation_error={:?}", e.code()));
        "无法打开抖音官网"
    })?;
    report(if repeat {
        "second=opened"
    } else {
        "first=opened"
    });
    let id = window.id();
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            window_id, event, ..
        } = event
            && window_id == id
        {
            match event {
                WindowEvent::CloseRequested => *flow = ControlFlow::Exit,
                WindowEvent::Resized(_) => resize(&control, &window),
                _ => {}
            }
        }
    });
    unsafe {
        control.Close().map_err(|_| "关闭 WebView2 失败")?;
    }
    drop(control);
    drop(env);
    drop(window);
    report(if repeat {
        "second=closed"
    } else {
        "first=closed"
    });
    Ok(())
}

fn verify(
    dir: &Path,
    smoke: bool,
    check: impl FnOnce() -> Result<String, &'static str>,
) -> Result<(), &'static str> {
    let mut events = EventLoop::new();
    browse(&mut events, dir, false, smoke)?;
    if smoke {
        return browse(&mut events, dir, true, smoke);
    }
    match dialog(
        "刚才的抖音官网是否已显示本人登录后的头像？\n\n是　已登录，执行 Rust 开放平台搜索对照\n否　未登录，结束验证\n取消　无法确定，结束验证\n\n不会读取或转交网页凭证。",
        MB_YESNOCANCEL,
    ) {
        IDYES => report("login=user_confirmed"),
        IDNO => {
            report("login=user_denied");
            return Ok(());
        }
        _ => {
            report("login=unknown");
            return Ok(());
        }
    }
    let outcome = check().unwrap_or_else(|e| {
        report(e);
        e.into()
    });
    report("feed=no_documented_video_api");
    if dialog(
        &format!(
            "{outcome}\n短视频个性化推荐缺少对应的开放接口，未请求。\n\n要重开官网确认登录状态吗？关闭窗口后仍保留本机登录，退出账号请在官网操作。"
        ),
        MB_YESNOCANCEL,
    ) != IDYES
    {
        report("persistence=skipped");
        return Ok(());
    }
    browse(&mut events, dir, true, false)?;
    report(
        match dialog("重开后是否无需再次扫码就能看到本人头像？", MB_YESNOCANCEL)
        {
            IDYES => "persistence=user_confirmed",
            IDNO => "persistence=user_denied",
            _ => "persistence=unknown",
        },
    );
    Ok(())
}

/// 交互验证复用本机档案，空白窗口测试单独建档。
pub fn run(
    smoke: bool,
    check: impl FnOnce() -> Result<String, &'static str>,
) -> Result<(), &'static str> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    let temp = if smoke {
        let local = std::env::var_os("LOCALAPPDATA").ok_or("无法定位本机应用数据目录")?;
        Some(
            tempfile::Builder::new()
                .prefix("qingye-smoke-")
                .tempdir_in(local)
                .map_err(|_| "临时档案创建失败")?,
        )
    } else {
        None
    };
    let profile = match &temp {
        Some(dir) => dir.path().to_owned(),
        None => persistent_directory()?,
    };
    // COM 初始化与两个 WebView2 窗口共享同一主线程。
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| "无法初始化 COM")?;
    }
    let result = verify(&profile, smoke, check);
    unsafe {
        CoUninitialize();
    }
    if let Some(dir) = temp {
        cleanup(dir)?;
    }
    result
}

pub(crate) fn cleanup(profile: tempfile::TempDir) -> Result<(), &'static str> {
    // WebView2 退出后可能需要片刻才会释放档案中的文件。
    let data = profile.path().join("BrowserData");
    for _ in 0..32 {
        if !data.exists() || std::fs::remove_dir_all(&data).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }
    if profile
        .close()
        .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
    {
        report("cleanup=failed");
        return Err("临时档案清理失败");
    }
    report("cleanup=ok");
    Ok(())
}

#[test]
fn persistent_profiles_survive_reopen_and_reject_untrusted_locations() {
    let local = tempfile::tempdir().unwrap();
    let root = profile_root(local.path()).unwrap();
    assert_eq!(profile_root(local.path()).unwrap(), root);
    std::fs::create_dir_all(root.join("BrowserData")).unwrap();
    let selection = root.parent().unwrap().join("retained.id");
    std::fs::write(&selection, "../bad").unwrap();
    assert!(profile_root(local.path()).is_err());
    std::fs::write(&selection, "Ab4X89").unwrap();
    assert!(profile_root(local.path()).is_err());
    let dir = local.path().join("qingye-webview-check-Ab4X89");
    std::fs::create_dir_all(dir.join("BrowserData")).unwrap();
    assert_eq!(profile_root(local.path()).unwrap(), dir);
    assert!(root.join("BrowserData").is_dir());
}

#[test]
fn only_https_douyin_pages_can_be_opened() {
    assert!(official(SITE));
    assert!(!official("https://douyin.com.example.org"));
    assert!(!official("http://www.douyin.com"));
    assert!(!official("file:///tmp/example"));
    assert!(!official("https://visitor@www.douyin.com"));
}
