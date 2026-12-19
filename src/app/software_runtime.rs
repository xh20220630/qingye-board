//! Real software acquisition and local service process management.
//!
//! Installs use the URLs in the bundled Xboard catalogue: ZIP/7z/tar archives
//! are downloaded with curl.exe and extracted with Windows tar (with a
//! PowerShell fallback for zip); standalone EXEs are copied; Python uses the
//! official installer silently; npm:/ps: entries use those tools.
//!
//! Service start maps known software ids to local launch recipes. Children
//! are kept by the app and stopped via `taskkill /T /F`, so real processes are
//! created and terminated instead of changing display state only.

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden(command: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

fn now_nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default()
}

fn runtime_root() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("GXboard").join("soft-services").join("runtime")
}

pub(super) fn runtime_dir(sw_id: &str) -> PathBuf {
    runtime_root().join(sw_id)
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn run_capture(mut command: Command) -> Result<(bool, String), String> {
    hidden(&mut command);
    command
        .stdin(Stdio::null())
        .output()
        .map(|output| {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            if !output.stderr.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&String::from_utf8_lossy(&output.stderr));
            }
            (output.status.success(), text)
        })
        .map_err(|error| error.to_string())
}

#[derive(Default)]
pub struct Download {
    pub cancelled: std::sync::atomic::AtomicBool,
    pub bytes: std::sync::atomic::AtomicU64,
    pub installing: std::sync::atomic::AtomicBool,
}

fn download(url: &str, destination: &Path, job: &Download) -> Result<(), String> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let _ = fs::remove_file(destination);
    let mut command = Command::new("curl.exe");
    command
        .args([
            "--disable",
            "--proto",
            "=http,https",
            "--globoff",
            "-L",
            "--fail",
            "--retry",
            "2",
            "--retry-delay",
            "1",
            "--connect-timeout",
            "25",
            "--max-time",
            "3600",
            "--silent",
            "--show-error",
            "-o",
        ])
        .arg(destination)
        .arg("--")
        .arg(url);
    hidden(&mut command);
    let mut child = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    use std::sync::atomic::Ordering::Relaxed;
    loop {
        if job.cancelled.load(Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(destination);
            return Err("已取消下载".into());
        }
        job.bytes
            .store(fs::metadata(destination).map_or(0, |m| m.len()), Relaxed);
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                let _ = fs::remove_file(destination);
                return Err(format!("下载失败 · curl {status}"));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
    job.installing.store(true, Relaxed);
    let size = fs::metadata(destination).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("下载得到的文件大小为 0".to_string());
    }
    Ok(())
}

fn extract_archive(archive: &Path, destination: &Path, _sw_id: &str) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let name_lower = archive
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut tar = Command::new("tar.exe");
    tar.arg("-xf").arg(archive).arg("-C").arg(destination);
    let (tar_ok, _tar_text) = run_capture(tar)?;
    if tar_ok {
        return Ok(());
    }
    if name_lower.ends_with(".zip") {
        let script = format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            archive.to_string_lossy().replace('\'', "''"),
            destination.to_string_lossy().replace('\'', "''")
        );
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        let (ok, text) = run_capture(command)?;
        if ok {
            return Ok(());
        }
        return Err(format!("解压 zip 失败：{}", text.trim()));
    }
    // Try 7-Zip if it happens to be installed. The bundled tar handles 7z
    // on current Windows builds; this is a fallback for older ones.
    for seven in ["7z.exe", r"C:\Program Files\7-Zip\7z.exe"] {
        let mut command = Command::new(seven);
        command
            .arg("x")
            .arg(archive)
            .arg(format!("-o{}", destination.display()))
            .arg("-y");
        if let Ok((true, _)) = run_capture(command) {
            return Ok(());
        }
    }
    Err(format!(
        "无法解压 {}（tar 与可用回退工具均失败）",
        archive.display()
    ))
}

fn normalize_extracted_root(destination: &Path) -> Result<(), String> {
    let entries: Vec<_> = fs::read_dir(destination)
        .map_err(|error| error.to_string())?
        .filter_map(|entry| entry.ok())
        .collect();
    if entries.len() == 1 {
        let only = &entries[0];
        if only.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            let inner = only.path();
            let children: Vec<_> = fs::read_dir(&inner)
                .map_err(|error| error.to_string())?
                .filter_map(|entry| entry.ok())
                .collect();
            for child in children {
                let target = destination.join(child.file_name());
                if target.exists() {
                    return Err("解压目标重名，已停止".into());
                }
                fs::rename(child.path(), target).map_err(|error| error.to_string())?;
            }
            let _ = fs::remove_dir(&inner);
        }
    }
    Ok(())
}

fn extract_from_url(
    url: &str,
    destination: &Path,
    sw_id: &str,
    job: &Download,
) -> Result<(), String> {
    let clean = url.split('?').next().unwrap_or(url);
    let lower = clean.to_lowercase();
    let extension = if lower.ends_with(".tar.gz") {
        "tar.gz"
    } else {
        lower.rsplit('.').next().unwrap_or("bin")
    };
    let temp_dir = std::env::temp_dir().join("GXboard-downloads");
    fs::create_dir_all(&temp_dir).map_err(|error| error.to_string())?;
    let archive = temp_dir.join(format!("{sw_id}-{}.{}", now_nonce(), extension));
    let result = (|| -> Result<(), String> {
        download(url, &archive, job)?;
        fs::create_dir_all(destination).map_err(|error| error.to_string())?;
        extract_archive(&archive, destination, sw_id)?;
        normalize_extracted_root(destination)?;
        Ok(())
    })();
    let _ = fs::remove_file(&archive);
    result
}

fn file_name_from_url(url: &str) -> String {
    let clean = url.split('?').next().unwrap_or(url);
    clean
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("download.bin")
        .to_string()
}

fn run_installer_exe(
    sw_id: &str,
    url: &str,
    install_dir: &Path,
    job: &Download,
) -> Result<String, String> {
    let temp_dir = std::env::temp_dir().join("GXboard-downloads");
    fs::create_dir_all(&temp_dir).map_err(|error| error.to_string())?;
    let installer = temp_dir.join(format!(
        "installer-{}-{}",
        now_nonce(),
        file_name_from_url(url)
    ));
    download(url, &installer, job)?;
    fs::create_dir_all(install_dir).map_err(|error| error.to_string())?;
    let result = if sw_id == "python" {
        if install_dir.join("python.exe").exists() {
            let _ = fs::remove_file(&installer);
            Ok("Python 已在该目录中".to_string())
        } else {
            let target = format!("TargetDir={}", install_dir.display());
            let mut command = Command::new(&installer);
            command.args([
                "/quiet",
                "InstallAllUsers=0",
                "PrependPath=0",
                "Include_launcher=0",
                "Include_pip=1",
                "Include_test=0",
                "Include_doc=0",
                "Include_dev=0",
                "Include_symbols=0",
                "Shortcuts=0",
                "AssociateFiles=0",
                &target,
            ]);
            let (ok, text) = run_capture(command)?;
            if ok && install_dir.join("python.exe").exists() {
                Ok("Python 安装完成".to_string())
            } else {
                Err(format!("Python 安装器失败：{}", text.trim()))
            }
        }
    } else if sw_id == "rust" {
        let mut command = Command::new(&installer);
        command.args(["-y", "--no-modify-path", "--profile", "minimal"]);
        command.env("RUSTUP_HOME", install_dir.join("rustup"));
        command.env("CARGO_HOME", install_dir.join("cargo"));
        let (ok, text) = run_capture(command)?;
        if ok {
            Ok("Rustup 安装完成".to_string())
        } else {
            Err(format!("Rustup 安装失败：{}", text.trim()))
        }
    } else if sw_id == "http-serve" {
        fs::copy(&installer, install_dir.join("miniserve.exe"))
            .map_err(|error| error.to_string())?;
        Ok("miniserve 已安装".to_string())
    } else {
        let target = install_dir.join(file_name_from_url(url));
        fs::copy(&installer, target).map_err(|error| error.to_string())?;
        Ok("独立可执行文件已安装".to_string())
    };
    let _ = fs::remove_file(&installer);
    result
}

/// Downloads/extracts/installs one catalogue version. Returns a human-readable
/// progress summary; the caller updates the catalogue and persists state after
/// this blocking function completes successfully.
pub fn install_version(
    sw_id: &str,
    version: &str,
    url: &str,
    install_dir: &str,
    job: &Download,
) -> Result<String, String> {
    let url = url.trim();
    let install_dir = if install_dir.trim().is_empty() {
        return Err("目录缺少安装路径".to_string());
    } else {
        PathBuf::from(install_dir)
    };
    if url.is_empty() {
        return Err("该条目是本机已有版本，无需下载".to_string());
    }
    if url.starts_with("npm:") || url.starts_with("ps:") {
        job.installing
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(package) = url.strip_prefix("npm:") {
        fs::create_dir_all(&install_dir).map_err(|error| error.to_string())?;
        let mut command = Command::new("npm.cmd");
        command
            .args([
                "install",
                "--prefix",
                &install_dir.to_string_lossy(),
                "--no-audit",
                "--no-fund",
                "--loglevel=error",
                package,
            ])
            .env("npm_config_update_notifier", "false");
        let (ok, text) = run_capture(command)?;
        return if ok {
            Ok(format!("{package} npm 安装完成"))
        } else {
            Err(format!("npm 安装失败：{}", text.trim()))
        };
    }
    if let Some(script) = url.strip_prefix("ps:") {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ]);
        let (ok, text) = run_capture(command)?;
        return if ok {
            Ok("PowerShell 安装脚本执行完成".to_string())
        } else {
            Err(format!("PowerShell 安装脚本失败：{}", text.trim()))
        };
    }
    let clean = url.split('?').next().unwrap_or(url).to_lowercase();
    if clean.ends_with(".zip")
        || clean.ends_with(".7z")
        || clean.ends_with(".tar.gz")
        || clean.ends_with(".tgz")
    {
        extract_from_url(url, &install_dir, sw_id, job)?;
        return Ok(format!("{version} 已下载并解压"));
    }
    if clean.ends_with(".exe") {
        return run_installer_exe(sw_id, url, &install_dir, job);
    }
    Err(format!("不支持的下载类型：{url}"))
}

pub(super) fn candidates_for(sw_id: &str) -> &'static [&'static str] {
    match sw_id {
        "node" => &["node.exe"],
        "java" => &["java.exe"],
        "python" => &["python.exe"],
        "git" => &["git.exe"],
        "golang" => &["go.exe"],
        "php" => &["php.exe"],
        "perl" => &["perl.exe"],
        "ruby" => &["ruby.exe"],
        "zig" => &["zig.exe"],
        "gradle" => &["gradle.bat"],
        "erlang" => &["erl.exe"],
        "bun" => &["bun.exe"],
        "deno" => &["deno.exe"],
        "dotnet" => &["dotnet.exe"],
        "rust" => &["rustc.exe"],
        "flutter" => &["flutter.bat"],
        "claude-code" => &["claude.exe", "claude.cmd"],
        "copilot-cli" => &["copilot.cmd", "copilot.exe"],
        "codex" => &["codex.cmd", "codex.exe"],
        "kimi" => &["kimi.exe", "kimi.cmd"],
        "opencode" => &["opencode.cmd", "opencode.exe"],
        "antigravity" => &["antigravity.cmd", "agy.cmd"],
        "nginx" => &["nginx.exe"],
        "caddy" => &["caddy.exe"],
        "frankenphp" => &["frankenphp.exe"],
        "http-serve" => &["miniserve.exe"],
        "apache" => &["httpd.exe"],
        "mysql" | "mariadb" => &["mysqld.exe"],
        "postgresql" => &["postgres.exe"],
        "mongodb" => &["mongod.exe"],
        "redis" => &["redis-server.exe"],
        "memcached" => &["memcached.exe"],
        "qdrant" => &["qdrant.exe"],
        "minio" => &["minio.exe", "silo.exe"],
        "rustfs" => &["rustfs.exe"],
        "neo4j" => &["neo4j.bat"],
        "tomcat" => &["catalina.bat", "startup.bat"],
        "rabbitmq" => &["rabbitmq-server.bat"],
        _ => &[],
    }
}

fn find_file_recursive(root: &Path, names: &[&str], depth: usize) -> Option<PathBuf> {
    if depth > 7 || !root.exists() {
        return None;
    }
    if let Ok(entries) = fs::read_dir(root) {
        let mut entries: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in &entries {
            let path = entry.path();
            if path.is_file() {
                let lower = entry.file_name().to_string_lossy().to_lowercase();
                if names.iter().any(|name| lower == *name) {
                    return Some(path);
                }
            }
        }
        for entry in &entries {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if let Some(found) = find_file_recursive(&path, names, depth + 1) {
                    return Some(found);
                }
            }
        }
    }
    None
}

pub fn find_binary(sw_id: &str, install_dir: &str, recorded_bin_path: &str) -> Option<PathBuf> {
    if !recorded_bin_path.is_empty() {
        let path = PathBuf::from(recorded_bin_path);
        if path.is_file() {
            return Some(path);
        }
    }
    let root = PathBuf::from(install_dir);
    let candidates = candidates_for(sw_id);
    if !candidates.is_empty() {
        if let Some(path) = find_file_recursive(&root, candidates, 0) {
            return Some(path);
        }
    }
    None
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaunchOptions {
    pub args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
}

fn launch_options(rt: &Path) -> Result<LaunchOptions, String> {
    let path = rt.join("launch.json");
    if !path.exists() {
        return Ok(LaunchOptions::default());
    }
    serde_json::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn save_defaults(conf: &Path, text: &str) -> Result<(), String> {
    let defaults = conf.with_extension("gx-default");
    let previous = fs::read_to_string(&defaults).ok();
    let existing = fs::read_to_string(conf).ok();
    if existing.is_none() || previous == existing {
        fs::write(conf, text).map_err(|e| e.to_string())?;
    }
    fs::write(defaults, text).map_err(|e| e.to_string())
}

pub fn config_path(sw: &crate::model::Software, advanced: bool) -> Result<PathBuf, String> {
    let root = runtime_dir(&sw.id);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    if !advanced
        && matches!(
            sw.id.as_str(),
            "nginx" | "apache" | "frankenphp" | "caddy" | "redis"
        )
    {
        let v = sw
            .versions
            .iter()
            .find(|v| v.installed && v.active)
            .ok_or("请先安装服务")?;
        return Ok(prepare_config(
            &sw.id,
            Path::new(&v.install_dir),
            sw.default_port.unwrap_or(8080),
            &root,
        )?
        .0);
    }
    let path = root.join("launch.json");
    save_defaults(&path, "{\n  \"args\": [],\n  \"env\": {}\n}")?;
    Ok(path)
}

fn prepare_config(
    sw_id: &str,
    install_dir: &Path,
    port: u16,
    rt: &Path,
) -> Result<(PathBuf, Vec<String>, Option<PathBuf>), String> {
    fs::create_dir_all(rt).map_err(|error| error.to_string())?;
    let logs = rt.join("logs");
    fs::create_dir_all(&logs).map_err(|error| error.to_string())?;
    match sw_id {
        "nginx" => {
            let conf = rt.join("gxboard.conf");
            let root = install_dir.join("html");
            let text = format!(
                "worker_processes 1;\nerror_log \"{}\" info;\npid \"{}\";\nevents {{ worker_connections 1024; }}\nhttp {{\n    include \"{}/conf/mime.types\";\n    default_type application/octet-stream;\n    access_log \"{}\";\n    sendfile on;\n    server {{ listen {}; server_name localhost; root \"{}\"; index index.html index.htm; }}\n}}\n",
                slash(&logs.join("error.log")),
                slash(&rt.join("nginx.pid")),
                slash(install_dir),
                slash(&logs.join("access.log")),
                port,
                slash(&root)
            );
            save_defaults(&conf, &text)?;
            let prefix = format!("{}/", slash(install_dir));
            let args = vec!["-p".into(), prefix, "-c".into(), slash(&conf)];
            Ok((conf, args, Some(install_dir.to_path_buf())))
        }
        "apache" => {
            let conf = rt.join("httpd.conf");
            let ht = rt.join("htdocs");
            fs::create_dir_all(&ht).map_err(|error| error.to_string())?;
            if !ht.join("index.html").exists() {
                let _ = fs::write(ht.join("index.html"), "<h1>GXboard Apache</h1>");
            }
            let root_s = slash(install_dir);
            let text = format!(
                "Define SRVROOT \"{root_s}\"\nServerRoot \"{root_s}\"\nDefaultRuntimeDir \"{}\"\nPidFile \"{}\"\nListen {port}\nServerName localhost:{port}\nDocumentRoot \"{}\"\n<Directory \"{}\">\n    Options Indexes FollowSymLinks\n    AllowOverride All\n    Require all granted\n</Directory>\nErrorLog \"{}\"\nLoadModule mpm_winnt_module \"modules/mod_mpm_winnt.so\"\nLoadModule authz_core_module \"modules/mod_authz_core.so\"\nLoadModule dir_module \"modules/mod_dir.so\"\nLoadModule log_config_module \"modules/mod_log_config.so\"\nLoadModule mime_module \"modules/mod_mime.so\"\nDirectoryIndex index.html\nTypesConfig conf/mime.types\n",
                slash(rt),
                slash(&rt.join("httpd.pid")),
                slash(&ht),
                slash(&ht),
                slash(&logs.join("error.log"))
            );
            save_defaults(&conf, &text)?;
            Ok((
                conf.clone(),
                vec!["-f".into(), slash(&conf)],
                Some(install_dir.to_path_buf()),
            ))
        }
        "caddy" | "frankenphp" => {
            let conf = rt.join("Caddyfile");
            let root = install_dir.join("html");
            fs::create_dir_all(&root).map_err(|error| error.to_string())?;
            if !root.join("index.html").exists() {
                let _ = fs::write(root.join("index.html"), "<h1>GXboard Caddy</h1>");
            }
            let text = format!(
                "{{\n    admin off\n}}\n:{} {{\n    root * \"{}\"\n    file_server\n}}\n",
                port,
                slash(&root)
            );
            save_defaults(&conf, &text)?;
            let args = if sw_id == "caddy" {
                vec![
                    "run".into(),
                    "--config".into(),
                    slash(&conf),
                    "--adapter".into(),
                    "caddyfile".into(),
                ]
            } else {
                vec![
                    "run".into(),
                    "--config".into(),
                    slash(&conf),
                    "--adapter".into(),
                    "caddyfile".into(),
                ]
            };
            Ok((conf, args, Some(install_dir.to_path_buf())))
        }
        "redis" => {
            let conf = rt.join("redis.conf");
            let data = rt.join("data");
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            let text = format!(
                "bind 127.0.0.1\nprotected-mode yes\nport {}\ndir \"{}\"\ndbfilename dump.rdb\nsave \"\"\nappendonly no\nlogfile \"{}\"\n",
                port,
                slash(&data),
                slash(&logs.join("redis.log"))
            );
            save_defaults(&conf, &text)?;
            Ok((
                conf.clone(),
                vec![slash(&conf)],
                Some(install_dir.to_path_buf()),
            ))
        }
        "mongodb" => {
            let data = rt.join("data");
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            Ok((
                data.clone(),
                vec![
                    "--dbpath".into(),
                    slash(&data),
                    "--port".into(),
                    port.to_string(),
                    "--bind_ip".into(),
                    "127.0.0.1".into(),
                ],
                Some(install_dir.to_path_buf()),
            ))
        }
        "memcached" => Ok((
            rt.join("no-config"),
            vec![
                "-p".into(),
                port.to_string(),
                "-l".into(),
                "127.0.0.1".into(),
            ],
            Some(install_dir.to_path_buf()),
        )),
        "http-serve" => {
            let root = install_dir.join("www");
            fs::create_dir_all(&root).map_err(|error| error.to_string())?;
            if !root.join("index.html").exists() {
                let _ = fs::write(root.join("index.html"), "<h1>GXboard http-serve</h1>");
            }
            Ok((
                root.clone(),
                vec![
                    "--port".into(),
                    port.to_string(),
                    "--interfaces".into(),
                    "127.0.0.1".into(),
                    slash(&root),
                ],
                Some(install_dir.to_path_buf()),
            ))
        }
        "minio" | "rustfs" => {
            let data = rt.join("data");
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            Ok((
                data.clone(),
                vec![
                    "server".into(),
                    "--address".into(),
                    format!("127.0.0.1:{port}"),
                    "--console-address".into(),
                    format!(
                        "127.0.0.1:{}",
                        port.checked_add(1).ok_or("控制台需要下一个可用端口")?
                    ),
                    slash(&data),
                ],
                Some(install_dir.to_path_buf()),
            ))
        }
        _ => Ok((
            rt.join("no-config"),
            Vec::new(),
            Some(install_dir.to_path_buf()),
        )),
    }
}

fn mysql_root(exe: &Path) -> &Path {
    let dir = exe.parent().unwrap_or(Path::new(""));
    if dir.ends_with("bin") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    }
}

fn configure_before_start(exe: &Path, sw_id: &str, rt: &Path) -> Result<(), String> {
    if sw_id == "postgresql" {
        let data = rt.join("data");
        if !data.join("PG_VERSION").exists() {
            let initdb = exe
                .parent()
                .map(|parent| parent.join("initdb.exe"))
                .filter(|path| path.exists())
                .or_else(|| {
                    exe.parent()
                        .and_then(|parent| find_file_recursive(parent, &["initdb.exe"], 0))
                })
                .ok_or_else(|| "未找到 initdb.exe".to_string())?;
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            let mut command = Command::new(initdb);
            command.arg("-D").arg(&data).args([
                "-U",
                "postgres",
                "-A",
                "trust",
                "--encoding=UTF8",
                "--no-locale",
            ]);
            let (ok, text) = run_capture(command)?;
            if !ok {
                return Err(format!("初始化 PostgreSQL 数据目录失败：{}", text.trim()));
            }
        }
    }
    if sw_id == "mysql" || sw_id == "mariadb" {
        let data = rt.join("data");
        let initialized = data.join("mysql").exists() || data.join("performance_schema").exists();
        if !initialized {
            if data.is_dir()
                && fs::read_dir(&data)
                    .map_err(|e| e.to_string())?
                    .next()
                    .is_some()
            {
                return Err("数据目录非空且未识别，已保留原文件。请先检查目录".into());
            }
            fs::create_dir_all(&data).map_err(|error| error.to_string())?;
            let mut command = Command::new(exe);
            command.args([
                "--initialize-insecure",
                &format!("--basedir={}", mysql_root(exe).display()),
                &format!("--datadir={}", data.display()),
            ]);
            let (ok, _text) = run_capture(command)?;
            if !ok {
                // MariaDB uses mysql_install_db.exe instead.
                let installer = exe
                    .parent()
                    .map(|parent| parent.join("mysql_install_db.exe"));
                if let Some(installer) = installer.filter(|path| path.exists()) {
                    let mut install = Command::new(installer);
                    install
                        .arg(format!("--datadir={}", data.display()))
                        .arg("--password=");
                    let (ok, text) = run_capture(install)?;
                    if !ok {
                        return Err(format!("初始化 MariaDB 数据目录失败：{}", text.trim()));
                    }
                } else {
                    return Err("初始化 MySQL/MariaDB 数据目录失败".to_string());
                }
            }
        }
    }
    Ok(())
}

/// Starts a real child process for a catalogue service and returns its handle.
pub fn start_service(
    sw_id: &str,
    install_dir: &str,
    recorded_bin_path: &str,
    default_port: Option<u16>,
    login: Option<crate::store::ServiceLogin>,
) -> Result<Child, String> {
    let exe = find_binary(sw_id, install_dir, recorded_bin_path)
        .ok_or_else(|| "未找到可执行文件，请先安装该版本".to_string())?;
    let rt = runtime_dir(sw_id);
    fs::create_dir_all(rt.join("logs")).map_err(|error| error.to_string())?;
    let port = default_port.unwrap_or(8080);
    let (_config, args, cwd) = prepare_config(sw_id, Path::new(install_dir), port, &rt)?;
    let options = launch_options(&rt)?;
    configure_before_start(&exe, sw_id, &rt)?;

    let stdout_path = rt.join("logs").join("stdout.log");
    let stderr_path = rt.join("logs").join("stderr.log");
    let stdout = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&stdout_path)
        .ok()
        .map(Stdio::from)
        .unwrap_or_else(Stdio::null);
    let stderr = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&stderr_path)
        .ok()
        .map(Stdio::from)
        .unwrap_or_else(Stdio::null);

    let extension = exe
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut command = if extension == "bat" || extension == "cmd" {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/C", &exe.to_string_lossy()]);
        for arg in &args {
            cmd.arg(arg);
        }
        cmd
    } else {
        let mut cmd = Command::new(&exe);
        cmd.args(&args);
        cmd
    };
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    if sw_id == "mysql" || sw_id == "mariadb" {
        let data = rt.join("data");
        let root = mysql_root(&exe);
        command
            .arg(format!("--basedir={}", slash(root)))
            .arg(format!("--datadir={}", slash(&data)))
            .arg(format!("--port={port}"))
            .arg("--bind-address=127.0.0.1")
            .arg("--console");
    }
    if sw_id == "postgresql" {
        let data = rt.join("data");
        command
            .arg("-D")
            .arg(&data)
            .arg("-p")
            .arg(port.to_string())
            .arg("-h")
            .arg("127.0.0.1");
    }
    if sw_id == "tomcat" || sw_id == "neo4j" || sw_id == "rabbitmq" {
        let run_env = std::env::var("JAVA_HOME").ok();
        if let Some(java) = run_env {
            command.env("JAVA_HOME", java);
        }
    }
    if sw_id == "tomcat" {
        command.arg("run");
    }
    if sw_id == "neo4j" {
        command.arg("console");
    }
    if sw_id == "qdrant" {
        command
            .env("QDRANT__SERVICE__HOST", "127.0.0.1")
            .env("QDRANT__SERVICE__HTTP_PORT", port.to_string());
    }
    if let Some(login) = login {
        if sw_id == "minio" {
            command
                .env("MINIO_ROOT_USER", login.username)
                .env("MINIO_ROOT_PASSWORD", login.password);
        } else if sw_id == "rustfs" {
            command
                .env("RUSTFS_ACCESS_KEY", login.username)
                .env("RUSTFS_SECRET_KEY", login.password);
        }
    }
    command.args(options.args).envs(options.env);
    command.stdout(stdout);
    command.stderr(stderr);
    let mut child = hidden_child_cmd(&mut command)?;
    // Catch immediate configuration errors (often exit within a few hundred ms).
    std::thread::sleep(Duration::from_millis(700));
    if let Ok(Some(status)) = child.try_wait() {
        let mut tail = String::new();
        if let Ok(mut file) = File::open(&stderr_path) {
            let mut text = String::new();
            let _ = file.read_to_string(&mut text);
            if !text.is_empty() {
                tail = text
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
        }
        return Err(format!(
            "服务进程启动后立即退出（{status}）{}",
            if tail.trim().is_empty() {
                String::new()
            } else {
                format!("：{tail}")
            }
        ));
    }
    Ok(child)
}

fn hidden_child_cmd(command: &mut Command) -> Result<Child, String> {
    command.stdin(Stdio::null());
    hidden(command);
    command
        .spawn()
        .map_err(|error| format!("无法启动进程：{error}"))
}

pub fn stop_process_tree(child: &mut Child) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
    let pid = child.id().to_string();
    let mut command = Command::new("taskkill.exe");
    command.args(["/PID", &pid, "/T", "/F"]);
    let _ = run_capture(command);
    if matches!(child.try_wait(), Ok(None)) && child.kill().is_ok() {
        let _ = child.wait();
    }
}
