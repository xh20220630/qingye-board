use crate::store::PersistentState;
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use uuid::Uuid;

const DEFAULT_PORT: u16 = 17864;

macro_rules! bundled {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_bytes!(concat!("../../../packages/voice-studio/", $file)) as &[u8])),*]
    };
}

// 开发副本和发布程序都从自身加载同一版 UI 与服务，不依赖启动目录。
const FILES: &[(&str, &[u8])] = bundled![
    "server.py",
    "editing.py",
    "reference_asr.py",
    "assistant_asr.py",
    "reply_voice.py",
    "catalog.py",
    "media.py",
    "speech.py",
    "breeze.py",
    "kokoro.py",
    "realtime.py",
    "sources.py",
    "platform_media.py",
    "tracks.py",
    "speakers.py",
    "web/index.html",
    "web/app.js",
    "web/editing.js",
    "web/editing.css",
    "web/workbench.js",
    "web/ui.css",
    "web/mark.svg",
    "web/recording.png",
    "web/film.png",
    "web/extract.js",
    "assets/lin.wav",
    "assets/yuan.wav",
    "assets/tokenizer.json",
    "assets/af_heart.bin",
    "assets/am_michael.bin",
    "assets/zf_xiaoxiao.bin",
    "assets/zm_yunxi.bin",
];

pub(super) fn home() -> PathBuf {
    PersistentState::store_dir().join("voice")
}

#[derive(serde::Deserialize)]
pub(in crate::app) struct ReplyVoice {
    pub voice: String,
    pub name: String,
}

pub(in crate::app) fn assistant_voice() -> Option<ReplyVoice> {
    let data = fs::read(home().join("assistant-voice.json")).ok()?;
    let selected: ReplyVoice = serde_json::from_slice(&data).ok()?;
    (!selected.voice.is_empty()).then_some(selected)
}

pub(in crate::app) fn reset_assistant_voice() -> bool {
    match fs::remove_file(home().join("assistant-voice.json")) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

pub(super) struct Service {
    process: Option<(Child, tempfile::TempDir)>,
    pub(super) session: String,
    pub(super) port: u16,
}

impl Service {
    pub(super) fn start() -> Result<Self> {
        let (mut command, code) = studio_command("server.py", "studio-", |_| true)?;
        let session = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let mut child = command
            .args(["--port", &DEFAULT_PORT.to_string(), "--stdio"])
            .env("QINGYE_VOICE_SESSION", &session)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .context("无法启动本机语音服务")?;
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut service = Self {
            process: Some((child, code)),
            session,
            port: DEFAULT_PORT,
        };
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            let _ = tx.send(line);
        });
        let ready = rx
            .recv_timeout(Duration::from_secs(25))
            .context("语音服务启动超时")?;
        // 只从本次启动的子进程取得端口，不能把会话交给恰好占用默认端口的程序。
        service.port = ready
            .trim_end()
            .strip_prefix("READY http://127.0.0.1:")
            .and_then(|port| port.parse::<u16>().ok())
            .filter(|port| *port > 0)
            .context("本机语音服务启动失败，请检查运行环境和语音目录的写入权限。")?;
        Ok(service)
    }

    pub(super) fn page(&self, dark: bool) -> String {
        let theme = if dark { "dark" } else { "light" };
        format!("http://127.0.0.1:{}/?theme={theme}", self.port)
    }

    pub(super) fn exited(&mut self) -> bool {
        self.process
            .as_mut()
            .is_none_or(|(child, _)| !matches!(child.try_wait(), Ok(None)))
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // 关闭独占管道让 Python 清理临时音轨与推理进程，窗口线程不等待退出。
        let Some((mut child, code)) = self.process.take() else {
            return;
        };
        drop(child.stdin.take());
        thread::spawn(move || {
            for _ in 0..100 {
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            drop(code);
        });
    }
}

fn studio_command(
    entry: &str,
    prefix: &str,
    include: impl Fn(&str) -> bool,
) -> Result<(Command, tempfile::TempDir)> {
    let runtime = std::env::var_os("QINGYE_VOICE_RUNTIME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PersistentState::store_dir()
                .with_file_name("GXboard")
                .join("voice-runtime")
        });
    let python = runtime.join("py312/Scripts/python.exe");
    if !python.is_file() {
        bail!("请先运行 tools/install-voice.ps1 安装本机语音环境，再重新打开工作室。");
    }
    let home = home();
    fs::create_dir_all(&home)?;
    let code = tempfile::Builder::new().prefix(prefix).tempdir_in(&home)?;
    for (file, contents) in FILES {
        if include(file) {
            let path = code.path().join(file);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, contents)?;
        }
    }
    let mut command = Command::new(python);
    let sibling = PathBuf::from(env!("CARGO_MANIFEST_DIR")).with_file_name("声笺");
    if std::env::var_os("SHENGJIAN_HOME").is_none() && sibling.is_dir() {
        command.env("SHENGJIAN_HOME", sibling.join("data"));
    }
    command
        .args(["-B", "-s", "-E", "-X", "utf8", entry])
        .current_dir(code.path())
        .env("QINGYE_VOICE_HOME", home)
        .env("QINGYE_VOICE_MODELS", runtime.join("models"));
    Ok((command, code))
}

pub(in crate::app) fn reply_command() -> Result<(Command, tempfile::TempDir)> {
    studio_command("reply_voice.py", "reply-", |name| {
        name.starts_with("assets/")
            || matches!(
                name,
                "reply_voice.py"
                    | "catalog.py"
                    | "speech.py"
                    | "media.py"
                    | "breeze.py"
                    | "kokoro.py"
            )
    })
}
