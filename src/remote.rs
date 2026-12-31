use crate::{net::CommandResult, store::SshProfile};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

mod directory;
pub(crate) use directory::DirectorySession;
mod ssh_config;
pub use ssh_config::local_profiles;

#[derive(serde::Serialize, serde::Deserialize)]
struct Answer(#[serde(with = "crate::secrets")] String);

pub fn answer_prompt() -> bool {
    let Ok(token) = std::env::var("GXBOARD_ASKPASS") else {
        return false;
    };
    let question = std::env::args().nth(1).unwrap_or_default().to_lowercase();
    if (question.contains("password") || question.contains("passphrase"))
        && let Ok(Answer(secret)) = serde_json::from_str(&token)
    {
        let _ = writeln!(std::io::stdout().lock(), "{secret}");
    }
    true
}

fn ssh_command(sftp: bool) -> Result<Command, String> {
    let openssh =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到 Windows 目录")?)
            .join("System32/OpenSSH");
    let mut cmd = Command::new(openssh.join(if sftp { "sftp.exe" } else { "ssh.exe" }));
    cmd.creation_flags(0x08000000);
    if let Some(config) = ssh_config::override_path() {
        cmd.arg("-F").arg(config);
    }
    Ok(cmd)
}

fn start(p: &SshProfile, sftp: bool, interactive: bool) -> Result<Command, String> {
    if p.is_local_config() {
        if !ssh_config::valid_alias(&p.host) {
            return Err("本机 SSH 主机别名无效".into());
        }
        let mut cmd = ssh_command(sftp)?;
        if !interactive {
            cmd.args(["-o", "BatchMode=yes"]);
        }
        return Ok(cmd);
    }
    let host = p.host.trim();
    let user = p.username.trim();
    if !matches!(p.kind.as_str(), "ssh" | "" | "ssh-tunnel")
        || host.is_empty()
        || host.starts_with('-')
        || !host
            .chars()
            .all(|c| c.is_alphanumeric() || ".-_:[]%".contains(c))
        || user.is_empty()
        || user.starts_with('-')
        || !user
            .chars()
            .all(|c| c.is_alphanumeric() || "._-@\\".contains(c))
    {
        return Err("请检查 SSH 主机和用户名".into());
    }
    let val = |key: &str| p.options.get(key).map_or("", String::as_str);
    let port = if p.port.is_empty() {
        22
    } else {
        p.port
            .parse::<u16>()
            .ok()
            .filter(|x| *x != 0)
            .ok_or("SSH 端口无效")?
    };
    let mut cmd = ssh_command(sftp)?;
    cmd.arg(if sftp { "-P" } else { "-p" })
        .arg(port.to_string());
    let timeout = val("timeout").parse::<u16>().unwrap_or(15).clamp(1, 120);
    let beat = val("heartbeat").parse::<u16>().unwrap_or(0);
    cmd.arg("-o")
        .arg(format!("ConnectTimeout={timeout}"))
        .arg("-o")
        .arg(format!("ServerAliveInterval={beat}"));
    let jump = val("jump");
    if !jump.is_empty() {
        if jump.starts_with('-')
            || !jump
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_@:[]".contains(c))
        {
            return Err("跳板机地址格式无效".into());
        }
        cmd.arg("-J").arg(jump);
    }
    if !p.identity_file.is_empty() {
        cmd.arg("-i")
            .arg(&p.identity_file)
            .args(["-o", "IdentitiesOnly=yes"]);
    }
    if val("auth") == "3" {
        cmd.args(["-o", "PreferredAuthentications=none"]);
    }
    if !p.password.is_empty() && matches!(val("auth"), "0" | "1" | "") {
        if p.password.contains(['\0', '\r', '\n']) {
            return Err("密码和私钥口令应为单行".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        #[cfg(test)]
        let exe = std::env::var_os("GX_TEST_CLIENT")
            .map(std::path::PathBuf::from)
            .unwrap_or(exe);
        // OpenSSH inherits a DPAPI value and requests the secret through its askpass pipe.
        cmd.env(
            "GXBOARD_ASKPASS",
            serde_json::to_string(&Answer(p.password.clone())).map_err(|e| e.to_string())?,
        )
        .env("SSH_ASKPASS", exe)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env("DISPLAY", "gxboard")
        .args([
            "-o",
            "BatchMode=no",
            "-o",
            "NumberOfPasswordPrompts=1",
            "-o",
            "StrictHostKeyChecking=yes",
        ]);
        if p.identity_file.is_empty() {
            cmd.args([
                "-o",
                "PreferredAuthentications=password,keyboard-interactive",
            ]);
        }
    } else if !interactive {
        cmd.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=accept-new",
        ]);
    }
    Ok(cmd)
}

fn destination(cmd: &mut Command, profile: &SshProfile) {
    if !profile.is_local_config() {
        cmd.arg("-l").arg(&profile.username);
    }
    cmd.arg("--").arg(&profile.host);
}

pub fn console(p: &SshProfile, tunnel: bool) -> Result<Command, String> {
    console_with_directory(p, tunnel, None)
}

pub fn folder_console(p: &SshProfile, path: &str) -> Result<Command, String> {
    console_with_directory(p, false, Some(path))
}

fn directory_command(path: &str) -> Result<String, String> {
    if !path.starts_with('/') || path.chars().any(char::is_control) || path.len() > 4096 {
        return Err("请先打开有效的远程绝对目录".into());
    }
    // 路径来自远程文件名，只作为一个 POSIX 参数传递，绝不粘贴到已有终端中。
    let literal = path.replace('\'', "'\\''");
    Ok(format!(
        r#"cd '{literal}' || {{ printf '%s\n' '无法进入所选目录，请检查路径和权限' >&2; exit 1; }}; exec "${{SHELL:-/bin/sh}}" -i"#
    ))
}

fn console_with_directory(
    p: &SshProfile,
    tunnel: bool,
    path: Option<&str>,
) -> Result<Command, String> {
    let mut cmd = start(p, false, !tunnel)?;
    let val = |k: &str| p.options.get(k).map_or("", String::as_str);
    if val("x11") == "1" {
        cmd.arg("-X");
    }
    if tunnel || val("forward") == "1" {
        let target = val("target");
        let num = |s: &str| {
            s.parse::<u16>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("请检查转发端口")
        };
        if target.is_empty()
            || !target
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_:[]".contains(c))
        {
            return Err("转发目标无效".into());
        }
        cmd.arg("-L")
            .arg(format!(
                "127.0.0.1:{}:{target}:{}",
                num(val("local_port"))?,
                num(val("target_port"))?
            ))
            .args(["-o", "ExitOnForwardFailure=yes"]);
    }
    if tunnel {
        cmd.arg("-N");
    }
    for line in val("env").lines() {
        if let Some((k, v)) = line.split_once('=')
            && !k.is_empty()
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !v.contains(char::is_whitespace)
        {
            cmd.arg("-o").arg(format!("SetEnv={k}={v}"));
        }
    }
    if path.is_some() {
        cmd.arg("-tt");
    }
    destination(&mut cmd, p);
    if let Some(path) = path {
        cmd.arg(directory_command(path)?);
    }
    Ok(cmd)
}

fn drain(
    mut pipe: impl Read + Send + 'static,
    max_bytes: usize,
) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = [0; 8192];
        let mut out = Vec::new();
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n.min(max_bytes + 1 - out.len())]);
        }
        let mut text = String::from_utf8_lossy(&out[..out.len().min(max_bytes)]).to_string();
        if out.len() > max_bytes {
            text.push_str("\n… 输出已截断")
        }
        text
    })
}
fn invoke(cmd: Result<Command, String>, secs: u64, stdout_limit: usize) -> CommandResult {
    controlled(cmd, secs, stdout_limit, &Default::default())
}
fn controlled(
    cmd: Result<Command, String>,
    secs: u64,
    stdout_limit: usize,
    stop: &std::sync::atomic::AtomicBool,
) -> CommandResult {
    controlled_input(cmd, secs, stdout_limit, stop, None)
}

// 远程请求含用户值，必须走标准输入而非命令行。写入和读取并发，
// 避免管道满后阻塞超时检查，终止本地 SSH 不代表已经撤销远端写入。
fn controlled_input(
    cmd: Result<Command, String>,
    secs: u64,
    stdout_limit: usize,
    stop: &std::sync::atomic::AtomicBool,
    input: Option<Vec<u8>>,
) -> CommandResult {
    let started = Instant::now();
    let mut res = CommandResult::default();
    let out = (|| -> Result<(), String> {
        let mut cmd = cmd?;
        let mut child = cmd
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("启动进程失败 · {e}"))?;
        if let (Some(mut pipe), Some(bytes)) = (child.stdin.take(), input) {
            std::thread::spawn(move || {
                let _ = pipe.write_all(&bytes);
            });
        }
        let stdout = drain(child.stdout.take().unwrap(), stdout_limit);
        let stderr = drain(child.stderr.take().unwrap(), 256 * 1024);
        let limit = Duration::from_secs(secs.clamp(1, 3600));
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    res.code = status.code();
                    break;
                }
                Ok(None) if stop.load(std::sync::atomic::Ordering::Relaxed) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("进程已中止，请核对已发生的操作".into());
                }
                Ok(None) if started.elapsed() < limit => {
                    std::thread::sleep(Duration::from_millis(35))
                }
                other => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(other
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "等待超时，已终止本地连接，请检查远端状态".into()));
                }
            }
        }
        res.stdout = stdout.join().unwrap_or_default();
        res.stderr = stderr.join().unwrap_or_default();
        if res.code != Some(0) && res.stderr.is_empty() {
            return Err(format!("远端操作退出码 {:?}", res.code));
        }
        Ok(())
    })();
    res.elapsed_ms = started.elapsed().as_millis();
    res.error = out.err();
    res
}
pub fn exec(p: &SshProfile, command: &str, secs: u64) -> CommandResult {
    run_remote(p, command, secs, &Default::default())
}
pub fn powershell(input: &str, stop: &std::sync::atomic::AtomicBool) -> CommandResult {
    let mut cmd = Command::new("powershell.exe");
    cmd.creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command"])
        .arg(format!("[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); $ErrorActionPreference='Stop';\n{input}"));
    if let Some(dir) = std::env::var_os("USERPROFILE") {
        cmd.current_dir(dir);
    }
    controlled(Ok(cmd), 90, 256 * 1024, stop)
}
pub fn run_remote(
    p: &SshProfile,
    command: &str,
    secs: u64,
    stop: &std::sync::atomic::AtomicBool,
) -> CommandResult {
    controlled(
        start(p, false, false).map(|mut c| {
            destination(&mut c, p);
            c.arg(command.trim());
            c
        }),
        secs,
        256 * 1024,
        stop,
    )
}

pub fn sftp(p: &SshProfile, commands: &str, secs: u64) -> CommandResult {
    let dir = match tempfile::tempdir() {
        Ok(f) => f,
        Err(e) => {
            return CommandResult {
                error: Some(e.to_string()),
                ..Default::default()
            };
        }
    };
    let cmd = start(p, true, false).and_then(|mut c| {
        if p.options.get("sftp").is_some_and(|s| s == "0") {
            return Err("该连接未开启 SFTP".into());
        }
        let batch = dir.path().join("sftp.batch");
        std::fs::write(&batch, commands.as_bytes()).map_err(|e| e.to_string())?;
        let host = if p.host.contains(':') && !p.host.starts_with('[') {
            format!("[{}]", p.host)
        } else {
            p.host.clone()
        };
        let target = if p.is_local_config() {
            host
        } else {
            format!("{}@{host}", p.username)
        };
        c.arg("-b").arg(&batch).arg(target);
        Ok(c)
    });
    // Directory listings need more room than command diagnostics.
    invoke(cmd, secs, 8 * 1024 * 1024)
}

pub struct Forward(std::process::Child);
impl Forward {
    pub fn begin(p: &SshProfile) -> Result<Self, String> {
        console(p, true)?
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(Self)
            .map_err(|e| e.to_string())
    }
    pub fn running(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(None))
    }
}
impl Drop for Forward {
    fn drop(&mut self) {
        if self.running() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_shell_preserves_a_single_remote_path_and_stops_on_failure() {
        let command = directory_command("/srv/青野 John's $(date); staging").unwrap();
        assert!(command.starts_with(r#"cd '/srv/青野 John'\''s $(date); staging' ||"#));
        assert!(command.ends_with(r#"exit 1; }; exec "${SHELL:-/bin/sh}" -i"#));
        for path in ["", ".", "folder", "-opt", "/a\nb", "/test\0"] {
            assert!(directory_command(path).is_err());
        }
    }

    pub(super) fn fixture() -> SshProfile {
        let mut p = SshProfile {
            kind: "ssh".into(),
            host: "127.0.0.1".into(),
            port: "56392".into(),
            username: "gxqa".into(),
            identity_file: std::env::var("GX_TEST_KEY").unwrap(),
            ..Default::default()
        };
        p.options.insert("auth".into(), "1".into());
        p
    }

    #[tokio::test]
    #[ignore = "loopback SSH and SFTP test service"]
    async fn persistent_directory_session() {
        let mut profile = fixture();
        let session = DirectorySession::new(profile.clone()).unwrap();
        let (root, _) = session.read(".".into()).await.unwrap();
        assert_eq!(root, "/");
        assert!(session.read("/missing".into()).await.is_err());
        assert_eq!(sftp(&profile, "mkdir \"cache test\"\n", 10).code, Some(0));
        let (_, mut files) = session.read(root).await.unwrap();
        assert!(files.any(|f| f.file_name() == "cache test" && f.file_type().is_dir()));
        let (_, entries) = session.read("/cache test".into()).await.unwrap();
        assert_eq!(entries.count(), 0);
        assert_eq!(sftp(&profile, "rmdir \"cache test\"\n", 10).code, Some(0));
        let alias = DirectorySession::new(SshProfile {
            kind: SshProfile::LOCAL_CONFIG.into(),
            host: "gx-local-test".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(alias.read(".".into()).await.unwrap().0, "/");
        profile
            .options
            .insert("jump".into(), "gxjump@127.0.0.1:56393".into());
        let jump = DirectorySession::new(profile).unwrap();
        assert_eq!(jump.read(".".into()).await.unwrap().0, "/");
    }

    #[test]
    fn disabled_sftp_cannot_start_directory_session() {
        let mut profile = SshProfile::default();
        profile.options.insert("sftp".into(), "0".into());
        assert!(DirectorySession::new(profile).is_err());
    }

    #[test]
    fn refuses_invalid_profiles() {
        let p = SshProfile {
            host: "-bad".into(),
            username: "developer".into(),
            ..Default::default()
        };
        assert!(console(&p, false).is_err());
    }

    #[test]
    fn uses_local_config_without_overriding_connection_settings() {
        let p = SshProfile {
            kind: SshProfile::LOCAL_CONFIG.into(),
            host: "dev-alias".into(),
            ..Default::default()
        };
        let command = console(&p, false).unwrap();
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>();
        assert!(args.ends_with(&["--".into(), "dev-alias".into()]));
        assert!(
            !args
                .iter()
                .any(|arg| matches!(arg.as_ref(), "-l" | "-p" | "-i" | "-o"))
        );
    }

    #[test]
    #[ignore = "loopback SSH and SFTP test service"]
    fn remote_workflows() {
        let mut p = fixture();
        let res = exec(&p, "echo GXBOARD_OK", 8);
        assert_eq!(res.code, Some(0), "{res:?}");
        assert!(res.stdout.contains("GXBOARD_OK"));
        let temp = tempfile::tempdir().unwrap();
        let local = temp.path().join("deploy files");
        std::fs::create_dir(&local).unwrap();
        let file = local.join("hello.txt");
        let dest = temp.path().join("received.txt");
        let text = "GXboard 数据传输 ✓";
        std::fs::write(&file, text).unwrap();
        let path = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
        let batch = format!(
            "put \"{}\" note.txt\nrename note.txt done.txt\nget done.txt \"{}\"\nls -la\nrm done.txt\n",
            path(&file),
            path(&dest)
        );
        let res = sftp(&p, &batch, 12);
        assert_eq!(res.code, Some(0), "{res:?}");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), text);
        let batch = crate::app::deployment_batch(&local.to_string_lossy(), "/www").unwrap();
        let res = sftp(&p, &batch, 12);
        assert_eq!(res.code, Some(0), "{res:?}");
        let res = sftp(
            &p,
            &format!("get \"/www/deploy files/hello.txt\" \"{}\"\n", path(&dest)),
            12,
        );
        assert_eq!(res.code, Some(0), "{res:?}");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), text);
        let uploaded = "/www/deploy files/hello.txt";
        assert_eq!(crate::app::remote_text(&p, uploaded, None).unwrap(), text);
        assert_eq!(
            crate::app::remote_text(&p, uploaded, Some((text, "中文修订"))).unwrap(),
            "中文修订"
        );
        assert!(crate::app::remote_text(&p, uploaded, Some((text, "stale"))).is_err());
        assert_eq!(
            crate::app::remote_text(&p, uploaded, None).unwrap(),
            "中文修订"
        );
        p.options
            .insert("jump".into(), "gxjump@127.0.0.1:56393".into());
        let res = exec(&p, "echo GXBOARD_OK", 12);
        assert_eq!(res.code, Some(0), "{res:?}");
        assert_eq!(sftp(&p, "ls -la\n", 12).code, Some(0));
        p.options.insert("target".into(), "127.0.0.1".into());
        p.options.insert("target_port".into(), "56392".into());
        p.options.insert("local_port".into(), "56394".into());
        let mut forward = Forward::begin(&p).unwrap();
        let mut ready = false;
        for _ in 0..75 {
            std::thread::sleep(Duration::from_millis(80));
            if let Ok(mut s) = std::net::TcpStream::connect("127.0.0.1:56394") {
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut b = [0; 4];
                s.read_exact(&mut b).unwrap();
                assert_eq!(&b, b"SSH-");
                ready = true;
                break;
            }
        }
        assert!(forward.running() && ready);
    }

    #[tokio::test]
    #[ignore = "built GUI askpass and loopback SSH"]
    async fn password_and_sftp() {
        let mut p = fixture();
        p.identity_file.clear();
        p.password = std::env::var("GX_TEST_SSH_PASSWORD").unwrap();
        p.options.insert("auth".into(), "0".into());
        let r = exec(&p, "echo GXBOARD_OK", 10);
        assert_eq!(r.code, Some(0), "{r:?}");
        let session = DirectorySession::new(p.clone()).unwrap();
        assert_eq!(session.read(".".into()).await.unwrap().0, "/");
        let files = sftp(&p, "ls -la\n", 10);
        assert_eq!(files.code, Some(0), "{files:?}");
        p.options.insert("auth".into(), "1".into());
        p.identity_file = std::env::var("GX_TEST_PROTECTED").unwrap();
        let key = exec(&p, "echo GXBOARD_OK", 10);
        assert_eq!(key.code, Some(0), "{key:?}");
    }
}

// 固定远端入口，隔离 Python 启动环境；业务参数只经 JSON 和 Base64 解码。
pub fn environment(
    p: &SshProfile,
    request: serde_json::Value,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    python_request(p, include_str!("remote/environment.py"), request, stop)
}

pub(crate) fn python_request(
    p: &SshProfile,
    source: &'static str,
    request: serde_json::Value,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    python_request_timeout(p, source, request, stop, 45)
}

pub(crate) fn python_request_timeout(
    p: &SshProfile,
    source: &'static str,
    request: serde_json::Value,
    stop: &std::sync::atomic::AtomicBool,
    timeout: u64,
) -> Result<String, String> {
    let cmd = start(p, false, false).map(|mut c| {
        destination(&mut c, p);
        c.arg("python3 -I -S -");
        c
    });
    let encoded = data_encoding::BASE64.encode(request.to_string().as_bytes());
    let script =
        format!("{source}\nimport base64\nmain(json.loads(base64.b64decode('{encoded}')))\n");
    let result = controlled_input(cmd, timeout, 8 * 1024 * 1024, stop, Some(script.into_bytes()));
    if let Some(e) = result.error {
        return Err(e);
    }
    if result.code != Some(0) {
        return Err("无法采集，请检查 SSH 与远端 Python 3.8+ 环境".into());
    }
    Ok(result.stdout)
}
