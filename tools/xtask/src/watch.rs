//! 编译成功后才替换窗口。编译期间监听器继续收集保存事件，避免丢掉最后一次修改。
use crate::{cargo, process::Managed};
use anyhow::{Context, Result};
use notify::{Event, RecursiveMode, Watcher};
use std::{fs, path::Path, process::Command, sync::mpsc, time::Duration};

fn relevant(path: &Path) -> bool {
    // 不递归监听仓库根目录，避免 target 的大量构建事件淹没真实保存事件。
    // 主题 JSON 由进程内刷新，不能同时触发编译重启。
    if path.starts_with("assets/themes")
        || path.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("target" | ".git" | "node_modules")
            )
        })
    {
        return false;
    }
    if path.starts_with("assets") || path.starts_with("packages/quiet-md/assets") {
        return path.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            !name.starts_with('.') && !name.ends_with('~') && !name.ends_with(".tmp")
        });
    }
    if path.starts_with("packages/douyin-brige/src/webview")
        && path.extension().is_some_and(|ext| ext == "js")
    {
        return true;
    }
    if path.starts_with("packages/voice-studio") {
        return matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("js" | "html" | "css" | "py" | "json" | "bin" | "wav" | "svg" | "png")
        ) && !path.ends_with("install_models.py");
    }
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("rs" | "toml" | "lock" | "scm" | "json" | "svg" | "wgsl" | "hlsl" | "yml" | "yaml")
    )
}

fn subscribe(root: &Path) -> Result<(impl Watcher, mpsc::Receiver<()>)> {
    let (send, receive) = mpsc::channel();
    let base = root.to_owned();
    let mut watcher =
        notify::recommended_watcher(move |event: notify::Result<Event>| match event {
            Ok(event)
                if !event.kind.is_access()
                    && event
                        .paths
                        .iter()
                        .any(|p| p.strip_prefix(&base).is_ok_and(relevant)) =>
            {
                let _ = send.send(());
            }
            Err(err) => eprintln!("[dev] 文件监听错误：{err}"),
            _ => {}
        })?;
    watcher.watch(root, RecursiveMode::NonRecursive)?;
    for dir in ["src", "packages", "assets", ".cargo"] {
        watcher.watch(&root.join(dir), RecursiveMode::Recursive)?;
    }
    Ok((watcher, receive))
}

pub fn run(view: &str, root: &Path, target: &Path) -> Result<()> {
    let (_watcher, changes) = subscribe(root)?;
    let build = target.join("studio");
    // 部分工作区对可执行文件有目录权限限制，会导致 WebView2 创建控件失败。
    let dir = if cfg!(windows) && view == "dev" {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        target.hash(&mut hash);
        let path =
            std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").context("无法定位开发目录")?)
                .join("GXboard-dev")
                .join("bin")
                .join(format!("{:x}", hash.finish()));
        fs::create_dir_all(&path).context("无法创建开发程序目录")?;
        path
    } else {
        build.clone()
    };
    let mut running: Option<Managed> = None;
    let mut slot = 0;
    eprintln!("[{view}] 已开启监听，保存代码后自动重启，Ctrl+C 退出");
    loop {
        let success = cargo()
            .args([
                "build",
                "--profile",
                "studio",
                "-p",
                "gxboard",
                "--bin",
                "gxboard-studio",
                "--features",
                "dev-tools",
            ])
            .status()?
            .success();
        if success {
            // 开发窗口运行独立副本，Windows 才允许 Cargo 在旧窗口存活时链接新程序。
            // 交替使用两个固定文件，不随重启次数累积二进制。
            let binary = dir.join(format!("gxboard-{view}-{slot}.exe"));
            fs::copy(build.join("gxboard-studio.exe"), &binary).context("复制开发程序失败")?;
            if let Some(old) = running.take() {
                old.stop()?;
            }
            let new = Managed::start(Command::new(binary).env("GXBOARD_DEV_VIEW", view))?;
            eprintln!("[{view}] 已启动 PID {}", new.child.id());
            running = Some(new);
            slot ^= 1;
        } else {
            eprintln!("[{view}] 编译失败，保留现有窗口。修复并保存后会自动重试");
        }

        // 合并编辑器的创建、覆盖、重命名等连续事件。关闭窗口后仍可通过保存重新打开。
        changes.recv()?;
        while changes.recv_timeout(Duration::from_millis(300)).is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_code_and_compiled_assets_restart_the_app() {
        for path in [
            "Cargo.toml",
            "Cargo.lock",
            "build.rs",
            "src/app.rs",
            "packages/gpui/src/view.rs",
            "packages/douyin-brige/src/webview/search.js",
            "packages/voice-studio/web/extract.js",
            "packages/voice-studio/web/ui.css",
            "packages/voice-studio/web/recording.png",
            "packages/voice-studio/speakers.py",
            "assets/studio/glyph.svg",
            "packages/quiet-md/assets/fonts/font.ttf",
        ] {
            assert!(relevant(Path::new(path)), "{path}");
        }
        for path in [
            "assets/themes/light.json",
            "assets/themes/spacing.json",
            "target/debug/build.rs",
            "packages/quiet-md/target/out.rs",
            "packages/voice-studio/install_models.py",
            "packages/voice-studio/__pycache__/media.cpython-312.pyc",
            "src/file.rs~",
            ".git/index.lock",
            "README.md",
        ] {
            assert!(!relevant(Path::new(path)), "{path}");
        }
    }
}
