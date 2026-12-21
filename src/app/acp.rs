use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(super) struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    pub adapter: &'static str,
    pub args: &'static [&'static str],
    pub package: &'static str,
}
pub(super) const AGENTS: [Agent; 4] = [
    Agent {
        id: "codex",
        name: "Codex",
        adapter: "codex-acp",
        args: &[],
        package: "@agentclientprotocol/codex-acp",
    },
    Agent {
        id: "claude",
        name: "Claude Code",
        adapter: "claude-agent-acp",
        args: &[],
        package: "@agentclientprotocol/claude-agent-acp",
    },
    Agent {
        id: "opencode",
        name: "OpenCode",
        adapter: "opencode",
        args: &["acp"],
        package: "opencode-ai",
    },
    Agent {
        id: "gemini",
        name: "Gemini CLI",
        adapter: "gemini",
        args: &["--acp"],
        package: "@google/gemini-cli",
    },
];
pub(super) fn agent(id: &str) -> Option<Agent> {
    AGENTS.iter().copied().find(|a| a.id == id)
}

fn locate(name: &str) -> Option<PathBuf> {
    let mut dirs = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.is_absolute())
        .collect::<Vec<_>>();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        for dir in [".local/bin", ".opencode/bin", ".bun/bin", ".cargo/bin"] {
            dirs.push(PathBuf::from(&home).join(dir))
        }
    }
    if let Some(app) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(app).join("npm"))
    }
    dirs.iter()
        .flat_map(|d| ["exe", "cmd", "bat"].map(|ext| d.join(format!("{name}.{ext}"))))
        .find(|p| p.is_file())
}

fn adapter_root() -> PathBuf {
    crate::store::PersistentState::store_dir().join("acp")
}

fn bridge(agent: Agent) -> Option<PathBuf> {
    let path = adapter_root()
        .join(agent.adapter)
        .join(format!("{}.cmd", agent.adapter));
    if path.is_file() {
        Some(path)
    } else {
        locate(agent.adapter)
    }
}

pub(super) fn install(agent: Agent) -> Result<(), String> {
    if bridge(agent).is_some() {
        return Ok(());
    }
    let npm = locate("npm").ok_or("未找到 npm，请安装 Node.js 22 或更高版本后重试")?;
    install_to(agent, &npm, &adapter_root())
}

fn install_to(agent: Agent, npm: &std::path::Path, root: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("无法创建安装目录 · {e}"))?;
    // Publish the shim and its dependencies together only after npm succeeds.
    let stage = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    let log = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    let mut child = Command::new(npm)
        .args(["install", "--global", "--prefix"])
        .arg(stage.path())
        .args([
            "--no-audit",
            "--no-fund",
            "--engine-strict",
            "--fetch-retries=1",
            "--loglevel=error",
            agent.package,
        ])
        .env("npm_config_prefix", stage.path())
        .current_dir(stage.path())
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.reopen().map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| format!("无法启动 npm · {e}"))?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(180) => {
                std::thread::sleep(Duration::from_millis(150))
            }
            _ => {
                super::software_runtime::stop_process_tree(&mut child);
                return Err("安装超时或 npm 已中断，请检查网络后重试".into());
            }
        }
    };
    if !status.success() {
        let detail = std::fs::read_to_string(log.path()).unwrap_or_default();
        let code = detail
            .split_whitespace()
            .find(|s| {
                s.starts_with('E')
                    && s.len() <= 24
                    && s.chars()
                        .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
            })
            .unwrap_or("");
        return Err(match code {
            "EBADENGINE" => "Node.js 版本不兼容，请更新到 22 或更高版本".into(),
            "EPERM" | "EACCES" => "没有写入权限，请检查用户目录和 npm 缓存".into(),
            "ETIMEDOUT" | "ENOTFOUND" | "ECONNRESET" | "EAI_AGAIN" => {
                "无法连接 npm，请检查网络或代理".into()
            }
            _ => format!(
                "npm 安装失败 {code} · 退出码 {}",
                status.code().unwrap_or(-1)
            ),
        });
    }
    if !stage
        .path()
        .join(format!("{}.cmd", agent.adapter))
        .is_file()
    {
        return Err("npm 未生成启动文件，请检查 bin-links 设置".into());
    }
    let target = root.join(agent.adapter);
    if target.is_dir() && !target.join(format!("{}.cmd", agent.adapter)).exists() {
        std::fs::rename(
            &target,
            root.join(format!(
                "{}-backup-{}",
                agent.adapter,
                stage.path().file_name().unwrap().to_string_lossy()
            )),
        )
        .map_err(|e| e.to_string())?;
    }
    std::fs::rename(stage.path(), target).map_err(|e| format!("无法写入适配器 · {e}"))
}

pub(super) struct Detection {
    pub agent: Agent,
    pub cli: Option<PathBuf>,
    pub bridge: Option<PathBuf>,
}
pub(super) fn scan() -> Vec<Detection> {
    AGENTS
        .iter()
        .map(|&agent| Detection {
            agent,
            cli: locate(agent.id),
            bridge: bridge(agent),
        })
        .collect()
}

fn send(output: &mut impl Write, msg: Value) -> Result<(), String> {
    writeln!(output, "{msg}")
        .and_then(|_| output.flush())
        .map_err(|_| "ACP 输入管道已关闭".into())
}

fn exchange(
    mut input: impl BufRead,
    mut output: impl Write,
    cwd: &str,
    prompt: Option<String>,
    update: impl Fn(&str),
) -> Result<String, String> {
    send(
        &mut output,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"gxboard","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    let mut phase = 1;
    let mut session = String::new();
    let mut text = String::new();
    loop {
        let mut line = String::new();
        let n = (&mut input)
            .take(4 * 1024 * 1024)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("ACP 进程已退出，请检查适配器版本和 CLI 登录状态".into());
        }
        if !line.ends_with('\n') {
            return Err("ACP 消息过长或不完整".into());
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(method) = msg["method"].as_str() {
            if let Some(id) = msg.get("id") {
                // Never delegate file access, terminal execution or permission decisions to the client.
                let reply = if method == "session/request_permission" {
                    json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})
                } else {
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported client method"}})
                };
                send(&mut output, reply)?;
            } else if phase == 3
                && method == "session/update"
                && msg["params"]["sessionId"] == session
            {
                let u = &msg["params"]["update"];
                if u["sessionUpdate"] == "agent_message_chunk"
                    && u["content"]["type"] == "text"
                    && let Some(chunk) = u["content"]["text"].as_str()
                {
                    if text.len() + chunk.len() > 4 * 1024 * 1024 {
                        return Err("ACP 回复过长".into());
                    }
                    text.push_str(chunk);
                    update(chunk)
                }
            }
            continue;
        }
        if msg["id"] != phase {
            continue;
        }
        if let Some(e) = msg.get("error") {
            return Err(if e["code"] == -32000 {
                "请先在本地 CLI 登录后重试".into()
            } else {
                format!(
                    "ACP 请求失败 · {}",
                    e["message"]
                        .as_str()
                        .unwrap_or("未知错误")
                        .chars()
                        .take(300)
                        .collect::<String>()
                )
            });
        }
        let r = &msg["result"];
        match phase {
            1 => {
                if r["protocolVersion"] != 1 {
                    return Err("该适配器不支持 ACP v1".into());
                }
                phase = 2;
                send(
                    &mut output,
                    json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":cwd,"mcpServers":[]}}),
                )?;
            }
            2 => {
                session = r["sessionId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("ACP 未返回会话 ID")?
                    .to_owned();
                let Some(ref prompt) = prompt else {
                    return Ok("ACP 握手和会话创建成功".into());
                };
                phase = 3;
                send(
                    &mut output,
                    json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":session,"prompt":[{"type":"text","text":prompt}]}}),
                )?;
            }
            _ => {
                if r["stopReason"] != "end_turn" {
                    return Err(format!("ACP 会话中断 · {}", r["stopReason"]));
                }
                return if text.trim().is_empty() {
                    Err("ACP 未返回文本，请检查 CLI 登录和模型设置".into())
                } else {
                    Ok(text)
                };
            }
        }
    }
}

pub(super) fn run(
    id: &str,
    messages: Option<Value>,
    stop: &AtomicBool,
    update: impl Fn(&str) + Send + 'static,
) -> Result<String, String> {
    let agent = agent(id).ok_or("未知的 ACP 客户端")?;
    let path =
        bridge(agent).ok_or_else(|| format!("未发现 {}，请在设置中重新检测", agent.adapter))?;
    let cwd = tempfile::Builder::new()
        .prefix("gxboard-acp-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let dir = cwd.path().to_string_lossy().into_owned();
    let timeout = if messages.is_some() { 180 } else { 30 };
    let prompt=messages.map(|m|format!("Respond to the final user message using the following conversation. Reply in text only. Do not use tools, files or commands.\n{m}"));
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let mut child = Command::new(path)
        .args(agent.args)
        .creation_flags(0x08000000)
        .current_dir(cwd.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 {} · {e}", agent.adapter))?;
    let input = BufReader::new(child.stdout.take().unwrap());
    let output = child.stdin.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(exchange(input, output, &dir, prompt, update));
    });
    let start = Instant::now();
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Err("已停止 ACP 请求".into());
        }
        if start.elapsed() > Duration::from_secs(timeout) {
            break Err("ACP 响应超时，请检查本地 CLI 和登录状态".into());
        }
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(r) => break r,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("ACP 连接中断".into()),
            Err(_) => {}
        }
    };
    super::software_runtime::stop_process_tree(&mut child);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_install_is_not_published_and_can_be_retried() {
        let root = tempfile::tempdir().unwrap();
        let npm = root.path().join("npm.cmd");
        let agent = AGENTS[0];
        let target = root.path().join(agent.adapter);
        std::fs::write(&npm,"@echo off\r\necho partial > codex-acp.cmd\r\necho npm error code EBADENGINE 1>&2\r\nexit /b 1\r\n").unwrap();
        assert!(
            install_to(agent, &npm, root.path())
                .unwrap_err()
                .contains("Node.js")
        );
        assert!(!target.exists());
        std::fs::write(
            &npm,
            "@echo off\r\necho complete > codex-acp.cmd\r\nexit /b 0\r\n",
        )
        .unwrap();
        install_to(agent, &npm, root.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("codex-acp.cmd"))
                .unwrap()
                .trim(),
            "complete"
        );
    }
    #[test]
    fn protocol_round_trip() {
        let stream=[
json!({"id":1,"result":{"protocolVersion":1}}),
json!({"id":2,"result":{"sessionId":"abc"}}),
json!({"id":21,"method":"session/request_permission"}),
json!({"method":"session/update","params":{"sessionId":"abc","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"你好"}}}}),
json!({"id":3,"result":{"stopReason":"end_turn"}})
].map(|v|format!("{v}\n")).concat();
        let mut output = vec![];
        assert_eq!(
            exchange(
                stream.as_bytes(),
                &mut output,
                "D:/",
                Some("hi".into()),
                |_| {}
            )
            .unwrap(),
            "你好"
        );
        let sent = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(sent[2]["params"]["sessionId"], "abc");
        assert_eq!(sent[3]["result"]["outcome"]["outcome"], "cancelled");
    }
    #[test]
    fn unsupported_version() {
        assert!(
            exchange(
                b"{\"id\":1,\"result\":{\"protocolVersion\":2}}\n".as_slice(),
                vec![],
                "D:/",
                None,
                |_| {}
            )
            .is_err()
        )
    }
}
