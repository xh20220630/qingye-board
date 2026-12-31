#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("本验证仅支持 Windows WebView2");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use douyin_brige::open_check::window;
    let arg = std::env::args().nth(1);
    let result = match arg.as_deref() {
        Some("--search-only") => check().map(|message| report(&message)),
        Some("--smoke") => window::run(true, check),
        None => window::run(false, check),
        _ => Err("无法识别的验证选项"),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            report(&format!("error={error}"));
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn report(message: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout().lock(), "{message}");
}

#[cfg(windows)]
fn check() -> Result<String, &'static str> {
    let token = std::env::var("DOUYIN_OPEN_CLIENT_TOKEN").ok();
    let id = std::env::var("DOUYIN_OPEN_DEVICE_ID").ok();
    let app = match (&token, &id) {
        (Some(token), Some(id)) => {
            Some((token.as_str(), id.parse().map_err(|_| "应用设备参数无效")?))
        }
        (None, None) => None,
        _ => return Err("应用授权参数不完整"),
    };
    report(if app.is_some() {
        "search=open_platform_app"
    } else {
        "search=unsigned_control"
    });
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法启动查询")?
        .block_on(douyin_brige::open_check::search(app))?;
    report(&format!(
        "http={} code={:?} videos={:?}",
        result.status, result.code, result.videos
    ));
    let code = result.code.map_or("未知".into(), |n| n.to_string());
    let count = result.videos.map_or("未取得视频列表".into(), |n| {
        format!("收到 {n} 条视频")
    });
    let mode = if app.is_some() {
        "已提供开放平台应用参数"
    } else {
        "未配置开放平台应用凭证和设备 ID，仅做无凭据对照"
    };
    Ok(format!(
        "{mode}。\n搜索返回 HTTP {}，业务码 {code}，{count}。",
        result.status
    ))
}
