//! Cargo 别名入口。由工作区解析工具依赖，开发机无需另外安装文件监听器。
#[cfg(windows)]
mod dx_args;
mod process;
mod watch;

use anyhow::{Context, Result, bail, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const HELP: &str = "cargo dev [--watch | --hot]    开发桌面应用
cargo ui  [--watch | --hot]    单独预览组件

  --watch    保存后增量编译，成功再重启（默认）
  --hot      通过 dx 0.7.10 尝试 Rust 热补丁（实验性）
两个模式都会直接刷新 assets/themes 中的主题。按 Ctrl+C 结束。";

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn target_dir() -> Result<PathBuf> {
    // 兼容 CARGO_TARGET_DIR 和 Cargo 自定义配置，不猜测用户的产物路径。
    let metadata = cargo()
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()?;
    ensure!(
        metadata.status.success(),
        "{}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&metadata.stdout)?;
    Ok(PathBuf::from(
        value["target_directory"]
            .as_str()
            .context("Cargo 未返回构建目录")?,
    ))
}

fn main() -> Result<()> {
    // Cargo 在热补丁构建中将此程序作为外层 rustc 包装器，不能递归启动开发服务。
    #[cfg(windows)]
    if env::var_os("GXBOARD_DX_WRAPPER").is_some()
        && !matches!(env::args().nth(1).as_deref(), Some("dev" | "ui"))
    {
        return dx_args::forward();
    }
    let args: Vec<_> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let Some(view @ ("dev" | "ui")) = args.first().map(String::as_str) else {
        bail!("{HELP}")
    };
    let mode = args.get(1).map(String::as_str).unwrap_or("--watch");
    ensure!(
        args.len() <= 2 && matches!(mode, "--watch" | "--hot"),
        "{HELP}"
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .context("工作区目录不存在")?;
    env::set_current_dir(root)?;
    let target = target_dir()?;
    fs::create_dir_all(&target)?;
    // 每种窗口只启动一个管理进程。文件锁随进程退出释放，异常退出也能重启。
    let lock = fs::File::create(target.join(format!("gxboard-{view}.lock")))?;
    lock.try_lock()
        .with_context(|| format!("cargo {view} 已在运行"))?;
    if mode == "--hot" {
        return hot(view, &target);
    }
    watch::run(view, root, &target)
}

fn hot(view: &str, target: &Path) -> Result<()> {
    // 两个入口指向同一二进制及补丁缓存，不能同时启动两套 dx 服务。
    let lock = fs::File::create(target.join("gxboard-hot.lock"))?;
    lock.try_lock()
        .context("已有热补丁服务在运行，请先结束它或改用 --watch")?;
    // 协议与本地 GPUI 的 subsecond 版本绑定。只信任明确安装的 CLI，
    // 服务仅监听本机，不在开发命令里静默下载或执行远端程序。
    let local = target.join("dev-tools/dx-0.7.10/dx.exe");
    let dx = if local.is_file() {
        local
    } else {
        PathBuf::from("dx")
    };
    let version = Command::new(&dx)
        .arg("--version")
        .output()
        .context("找不到 dx 0.7.10，请按 docs/DEVELOPMENT.md 安装，或使用 --watch")?;
    ensure!(
        version.status.success()
            && String::from_utf8_lossy(&version.stdout)
                .split_whitespace()
                .any(|s| s == "0.7.10"),
        "当前 GPUI 需要 dx 0.7.10，请检查 dx --version"
    );
    let mut command = Command::new(dx);
    #[cfg(windows)]
    {
        // dx 会重放 rustc 环境并直接调用 rust-lld。普通 PowerShell 没有开发者
        // 命令行的 LIB，因此仅给本地热补丁服务补齐 MSVC 和 Windows SDK 搜索路径。
        if env::var_os("LIB").is_none() {
            let tool = find_msvc_tools::find_tool("x86_64-pc-windows-msvc", "link.exe")
                .context("没有找到 Visual Studio C++ 工具链或 Windows SDK")?;
            for (key, value) in tool.env() {
                if key.eq_ignore_ascii_case("LIB") {
                    command.env(key, value);
                }
            }
        }
        // 每次服务启动都必须重新触发主程序链接，否则 dx 拿不到本次链接参数。
        // 只让应用 build.rs 跟踪该值，外部依赖仍可复用。
        command
            .env("RUSTC_WRAPPER", env::current_exe()?)
            .env("GXBOARD_DX_WRAPPER", std::process::id().to_string());
    }
    command.env("GXBOARD_DEV_VIEW", view).args([
        "serve",
        "--desktop",
        "--renderer",
        "native",
        "--hot-patch",
        "--rustc-args=-Cforce-frame-pointers=yes",
        "--package",
        "gxboard",
        "--bin",
        "gxboard-studio",
        "--features",
        "hot-reload",
        "--profile",
        "studio",
        "--addr",
        "127.0.0.1",
        "--always-on-top",
        "false",
        "--skip-assets",
    ]);
    let mut server = process::Managed::start(&mut command)?;
    ensure!(
        server.child.wait()?.success(),
        "dx 退出，使用 cargo {view} --watch 可切换为重启模式"
    );
    Ok(())
}
