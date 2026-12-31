//! 识别与朗读分别持有本轮会话的模型，界面只收事件、发控制消息，不等待设备或进程退出。
use crate::{app::voice_studio::service, store::PersistentState};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{ChildExt, CommandExt},
    },
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    ptr,
    sync::{
        OnceLock,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    },
    Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED, ResumeThread},
};

const PYTHON: &str = include_str!("../../../packages/voice-studio/assistant_asr.py");
const POWERSHELL: &str = include_str!("../../../packages/voice-studio/assistant_speech.ps1");
const MODEL_FILES: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
const START_ERROR: &str = "无法启动本机语音组件，请检查运行环境后重试。";
const PIPE_ERROR: &str = "本机语音组件已中断，请重试。";

#[derive(Debug, PartialEq)]
pub(super) enum Event {
    Ready,
    Partial { text: String, level: f32 },
    Final(String),
    Spoken,
    Error(String),
}

enum Signal {
    Resume,
    Finish,
    Cancel,
    Input(ChildStdin),
    Message(Event),
    End,
}

pub(super) struct Job {
    events: Receiver<Event>,
    control: Sender<Signal>,
    replies: OnceLock<Sender<Reply>>,
}

pub(super) fn listen() -> Job {
    Job::start(true, || command(None))
}

pub(super) fn speak(text: String) -> Job {
    Reply::enqueue(&reply_queue(), text)
}

impl Job {
    fn channels() -> (Self, Receiver<Signal>, Sender<Event>) {
        let (control, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        (
            Self {
                events,
                control,
                replies: OnceLock::new(),
            },
            rx,
            tx,
        )
    }

    fn start(
        listening: bool,
        prepare: impl FnOnce() -> (Command, Option<String>) + Send + 'static,
    ) -> Self {
        let (job, rx, tx) = Self::channels();
        let messages = job.control.clone();
        let output = tx.clone();
        let worker = thread::Builder::new()
            .name("voice-control".into())
            .spawn(move || {
                if let Err(message) = run(listening, prepare(), messages, rx, &output) {
                    let _ = output.send(Event::Error(message.into()));
                }
            });
        if worker.is_err() {
            let _ = tx.send(Event::Error(START_ERROR.into()));
        }
        job
    }

    pub(super) fn speak(&self, text: String) -> Self {
        Reply::enqueue(self.replies.get_or_init(reply_queue), text)
    }

    pub(super) fn try_recv(&self) -> Result<Event, TryRecvError> {
        self.events.try_recv()
    }

    pub(super) fn resume(&self) {
        let _ = self.control.send(Signal::Resume);
    }

    pub(super) fn finish(&self) {
        let _ = self.control.send(Signal::Finish);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = self.control.send(Signal::Cancel);
    }
}

struct Reply {
    text: String,
    signals: Sender<Signal>,
    control: Receiver<Signal>,
    output: Sender<Event>,
}

impl Reply {
    fn enqueue(queue: &Sender<Self>, text: String) -> Job {
        let (job, control, output) = Job::channels();
        let request = Self {
            text,
            signals: job.control.clone(),
            control,
            output,
        };
        if let Err(mpsc::SendError(request)) = queue.send(request) {
            let _ = request.output.send(Event::Error(START_ERROR.into()));
        }
        job
    }

    fn play(self, cached: &mut Option<Studio>) -> Result<(), &'static str> {
        if self.control.try_iter().any(|s| matches!(s, Signal::Cancel)) {
            return Ok(());
        }
        if service::assistant_voice().is_none() {
            *cached = None;
            return run(
                false,
                command(Some(self.text)),
                self.signals,
                self.control,
                &self.output,
            );
        }
        let mut studio = if let Some(mut studio) = cached.take()
            && matches!(studio.child.try_wait(), Ok(None))
        {
            studio
        } else {
            Studio::start()?
        };
        if let Some(event) = studio.play(self.text, self.signals, self.control)? {
            if event == Event::Spoken {
                *cached = Some(studio);
            }
            let _ = self.output.send(event);
        }
        Ok(())
    }
}

// 队列由本次通话持有。单次朗读提交请求后立即断开队列，不保留空闲进程。
fn reply_queue() -> Sender<Reply> {
    let (tx, rx) = mpsc::channel::<Reply>();
    let _ = thread::Builder::new()
        .name("voice-replies".into())
        .spawn(move || {
            let mut cached = None;
            loop {
                match rx.recv_timeout(Duration::from_secs(180)) {
                    Ok(request) => {
                        let output = request.output.clone();
                        if let Err(message) = request.play(&mut cached) {
                            let _ = output.send(Event::Error(message.into()));
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => cached = None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
    tx
}

struct Studio {
    child: Child,
    tree: Option<OwnedHandle>,
    _code: tempfile::TempDir,
}

impl Studio {
    fn start() -> Result<Self, &'static str> {
        let (mut command, code) = service::reply_command()
            .map_err(|_| "无法准备工作室朗读，请检查本机语音环境和目录权限。")?;
        let (child, tree) = launch(&mut command).map_err(|_| START_ERROR)?;
        Ok(Self {
            child,
            tree: Some(tree),
            _code: code,
        })
    }

    fn play(
        &mut self,
        text: String,
        signals: Sender<Signal>,
        control: Receiver<Signal>,
    ) -> Result<Option<Event>, &'static str> {
        if control.try_iter().any(|s| matches!(s, Signal::Cancel)) {
            return Ok(None);
        }
        let mut input = self.child.stdin.take().ok_or(PIPE_ERROR)?;
        let mut output = self.child.stdout.take().ok_or(PIPE_ERROR)?;
        // 每轮使用独立的控制管道。打断后旧进程的 EOF 不能传给下一轮。
        let pipe = thread::Builder::new()
            .name("voice-reply-pipe".into())
            .spawn(move || {
                let event = studio_exchange(&mut input, &mut output, &text)
                    .unwrap_or_else(|_| Event::Error(PIPE_ERROR.into()));
                let _ = signals.send(Signal::Message(event));
                (input, output)
            })
            .map_err(|_| START_ERROR)?;
        match control.recv_timeout(Duration::from_secs(300)) {
            Ok(Signal::Message(event)) => {
                let (input, output) = pipe.join().map_err(|_| PIPE_ERROR)?;
                self.child.stdin = Some(input);
                self.child.stdout = Some(output);
                Ok(Some(event))
            }
            Ok(Signal::Cancel) => Ok(None),
            Err(mpsc::RecvTimeoutError::Timeout) => Err("工作室朗读超时，请缩短文字或切换音色。"),
            _ => Err(PIPE_ERROR),
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        // 仅在后台队列等待，确保解释器退出当前目录后才清理打包文件。
        drop(self.tree.take());
        let _ = self.child.wait();
    }
}

fn studio_exchange(input: &mut impl Write, output: impl io::Read, text: &str) -> io::Result<Event> {
    writeln!(input, "{}", json!({"action":"speak","text":text}))?;
    for line in BufReader::new(output).lines() {
        if let Some(event @ (Event::Spoken | Event::Error(_))) = parse(&line?) {
            return Ok(event);
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

fn offline(
    runtime: &Path,
    preferred: Option<PathBuf>,
    hearing: PathBuf,
) -> Option<(PathBuf, PathBuf)> {
    let env = runtime.join("py312");
    let python = env.join("Scripts/python.exe");
    let packages = env.join("Lib/site-packages");
    if !python.is_file()
        || !packages.join("sherpa_onnx").is_dir()
        || !packages.join("numpy").is_dir()
    {
        return None;
    }
    let model = preferred
        .into_iter()
        .chain([runtime.join("models/assistant-asr"), hearing])
        .find(|dir| {
            MODEL_FILES.iter().all(|name| {
                dir.join(name)
                    .metadata()
                    .is_ok_and(|f| f.is_file() && f.len() > 0)
            })
        })?;
    Some((python, model))
}

fn command(text: Option<String>) -> (Command, Option<String>) {
    if text.is_none() {
        let root = PersistentState::store_dir().with_file_name("GXboard");
        let runtime = env::var_os("QINGYE_VOICE_RUNTIME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("voice-runtime"));
        let preferred = env::var_os("QINGYE_ASR_MODEL_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let hearing = root.with_file_name("Programs").join("Apellea/Hearing");
        if let Some((python, model)) = offline(&runtime, preferred, hearing) {
            let mut cmd = Command::new(python);
            cmd.args(["-B", "-I", "-X", "utf8", "-c", PYTHON])
                .arg(model)
                .arg("--session");
            return (cmd, None);
        }
    }
    // 朗读正文只经过标准输入，不进入命令行、脚本或临时文件。
    let payload = match text {
        Some(text) => json!({"action":"speak","text":text}),
        None => json!({"action":"listen"}),
    };
    (powershell(POWERSHELL), Some(payload.to_string()))
}

fn powershell(script: &str) -> Command {
    let script: Vec<_> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let system = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut cmd = Command::new(system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
    cmd.args(["-NoProfile", "-NonInteractive", "-EncodedCommand"])
        .arg(STANDARD.encode(script));
    cmd
}

fn launch(cmd: &mut Command) -> io::Result<(Child, OwnedHandle)> {
    // 私有句柄不由子进程继承。最后一个句柄关闭时，系统一并清理虚拟环境启动器和实际解释器。
    let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let tree = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe {
        SetInformationJobObject(
            tree.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // 先挂起再加入作业，避免解释器在归入进程树前另起进程。
    let mut child = cmd
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    if unsafe { AssignProcessToJobObject(tree.as_raw_handle(), child.as_raw_handle()) } == 0
        || unsafe { ResumeThread(child.main_thread_handle().as_raw_handle()) } == u32::MAX
    {
        let error = io::Error::last_os_error();
        let _ = child.kill();
        return Err(error);
    }
    Ok((child, tree))
}

fn parse(line: &str) -> Option<Event> {
    let obj: Value = serde_json::from_str(line.trim_start_matches('\u{feff}')).ok()?;
    let text = || obj.get("text")?.as_str().map(str::trim);
    Some(match obj.get("type")?.as_str()? {
        "ready" => Event::Ready,
        "partial" => Event::Partial {
            text: text()?.into(),
            level: obj.get("level")?.as_f64()?.clamp(0., 1.) as f32,
        },
        "final" => match text()? {
            "" => Event::Error("没有听清，请再说一次。".into()),
            value => Event::Final(value.into()),
        },
        "spoken" => Event::Spoken,
        "error" => Event::Error(
            text()
                .filter(|v| !v.is_empty())
                .unwrap_or(PIPE_ERROR)
                .into(),
        ),
        _ => return None,
    })
}

fn exchange(mut child: Child, payload: Option<String>, signals: &Sender<Signal>) -> io::Result<()> {
    let reusable = payload.is_none();
    let mut input = child.stdin.take().unwrap();
    if let Some(line) = payload {
        writeln!(input, "{line}")?;
    }
    if signals.send(Signal::Input(input)).is_err() {
        return Ok(());
    }
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let Some(event) = parse(&line?) else { continue };
        // 单次工作进程在 final 后的 EOF 属于上一轮，不能投递给下一轮。
        let done = matches!(event, Event::Spoken | Event::Error(_))
            || (!reusable && matches!(event, Event::Final(_)));
        if signals.send(Signal::Message(event)).is_err() || done {
            return Ok(());
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

struct Worker {
    _tree: OwnedHandle,
    input: Option<ChildStdin>,
}

impl Worker {
    fn start(
        cmd: &mut Command,
        payload: Option<String>,
        signals: Sender<Signal>,
    ) -> Result<Self, &'static str> {
        let (child, tree) = launch(cmd).map_err(|_| START_ERROR)?;
        // 管道读写可能等待设备或长篇文本；控制线程始终可以接收取消和处理超时。
        thread::Builder::new()
            .name("voice-pipe".into())
            .spawn(move || {
                if exchange(child, payload, &signals).is_err() {
                    let _ = signals.send(Signal::End);
                }
            })
            .map_err(|_| START_ERROR)?;
        Ok(Self {
            _tree: tree,
            input: None,
        })
    }

    fn send(&mut self, command: &[u8]) -> Result<(), &'static str> {
        self.input
            .as_mut()
            .ok_or(PIPE_ERROR)?
            .write_all(command)
            .map_err(|_| PIPE_ERROR)
    }

    fn turn(
        &mut self,
        listening: bool,
        rx: &Receiver<Signal>,
        output: &Sender<Event>,
    ) -> Result<Option<String>, &'static str> {
        let mut ready = false;
        let start = Instant::now();
        let mut deadline = start + Duration::from_secs(if listening { 30 } else { 300 });
        loop {
            let timeout = "本机语音处理超时，请重试。";
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(timeout)?;
            match rx.recv_timeout(remaining).map_err(|_| timeout)? {
                Signal::Cancel => return Ok(None),
                Signal::End => return Err(PIPE_ERROR),
                Signal::Input(pipe) => self.input = Some(pipe),
                Signal::Finish if ready => {
                    // 自动断句恰好先完成时管道可能已关闭，仍应优先接收排队中的最终结果。
                    let _ = self.send(b"finish\n");
                    ready = false;
                    deadline = Instant::now() + Duration::from_secs(20);
                }
                Signal::Finish | Signal::Resume => {}
                Signal::Message(Event::Final(text)) if listening => return Ok(Some(text)),
                Signal::Message(event) => {
                    if matches!(event, Event::Ready) && listening {
                        ready = true;
                        deadline = start + Duration::from_secs(100);
                    }
                    let terminal = matches!(event, Event::Error(_) | Event::Spoken);
                    if output.send(event).is_err() || terminal {
                        return Ok(None);
                    }
                }
            }
        }
    }
}

fn run(
    listening: bool,
    (mut cmd, payload): (Command, Option<String>),
    signals: Sender<Signal>,
    rx: Receiver<Signal>,
    output: &Sender<Event>,
) -> Result<(), &'static str> {
    if rx.try_iter().any(|signal| matches!(signal, Signal::Cancel)) {
        return Ok(());
    }
    let mut worker: Option<Worker> = None;
    loop {
        let current = match &mut worker {
            Some(current) => {
                current.send(b"resume\n")?;
                current
            }
            None => worker.insert(Worker::start(&mut cmd, payload.clone(), signals.clone())?),
        };
        let Some(text) = current.turn(listening, &rx, output)? else {
            return Ok(());
        };
        // 此时识别端已关闭麦克风。仅保留离线模型，系统听写的进程每轮独立。
        if payload.is_some() {
            worker = None;
        }
        if output.send(Event::Final(text)).is_err() {
            return Ok(());
        }
        // 生成回答和朗读期间不计入下一次聆听的超时，也不能自动打开录音设备。
        loop {
            match rx.recv() {
                Ok(Signal::Resume) => break,
                Ok(Signal::Cancel) | Err(_) => return Ok(()),
                Ok(Signal::Finish) => {}
                _ => return Err(PIPE_ERROR),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 通过真实的进程树和 UTF-8 管道验证轮次边界，不加载语音库或访问设备。
    fn simulated(reusable: bool) -> Job {
        Job::start(true, move || {
            let script = r#"
$utf8 = [Text.UTF8Encoding]::new($false)
$r = [IO.StreamReader]::new([Console]::OpenStandardInput(), $utf8)
$w = [IO.StreamWriter]::new([Console]::OpenStandardOutput(), $utf8)
$w.AutoFlush = $true
if (!$reusable -and $r.ReadLine() -ne '{"action":"listen"}') { exit 1 }
$turn = 0
do {
    $turn++
    $w.WriteLine('{"type":"ready"}')
    if ($r.ReadLine() -ne 'finish') { exit 2 }
    $w.WriteLine('{"type":"final","text":"' + $PID + '-' + $turn + '"}')
} while ($reusable -and $r.ReadLine() -eq 'resume')
"#;
            let mode = if reusable { "$true" } else { "$false" };
            let script = format!("$reusable = {mode}\n{script}");
            let payload = (!reusable).then(|| r#"{"action":"listen"}"#.to_string());
            (powershell(&script), payload)
        })
    }

    fn finish_turn(job: &Job) -> (u32, usize) {
        let next = || job.events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(next(), Event::Ready);
        job.finish();
        let result = next();
        let Event::Final(text) = result else {
            panic!("unexpected event {result:?}")
        };
        let (id, turn) = text.split_once('-').unwrap();
        (id.parse().unwrap(), turn.parse().unwrap())
    }

    #[test]
    fn a_paused_worker_keeps_its_process_until_the_session_is_dropped() {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        let job = simulated(true);
        let (pid, turn) = finish_turn(&job);
        assert_eq!(turn, 1);
        job.finish();
        assert!(matches!(
            job.events.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        job.resume();
        assert_eq!(finish_turn(&job), (pid, 2));
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null());
        let process = unsafe { OwnedHandle::from_raw_handle(handle) };
        drop(job);
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 5000) },
            WAIT_OBJECT_0
        );
    }

    #[test]
    fn a_single_utterance_worker_restarts_only_after_resume() {
        let job = simulated(false);
        assert_eq!(finish_turn(&job).1, 1);
        assert!(matches!(
            job.events.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        job.resume();
        assert_eq!(finish_turn(&job).1, 1);
    }

    #[test]
    fn studio_uses_one_process_and_a_private_line_per_reply() {
        let script = r#"
$utf8 = [Text.UTF8Encoding]::new($false)
$r = [IO.StreamReader]::new([Console]::OpenStandardInput(), $utf8)
$w = [IO.StreamWriter]::new([Console]::OpenStandardOutput(), $utf8)
$w.AutoFlush = $true
foreach ($turn in 1,2) {
    $data = $r.ReadLine() | ConvertFrom-Json
    if ($data.action -ne 'speak' -or $data.text -ne ("第" + $turn + "轮" + [char]10 + '$private')) { exit 1 }
    $w.WriteLine('{"type":"spoken"}')
}
$r.ReadLine()
"#;
        let (child, tree) = launch(&mut powershell(script)).unwrap();
        let mut studio = Studio {
            child,
            tree: Some(tree),
            _code: tempfile::tempdir().unwrap(),
        };
        for turn in 1..=2 {
            let (tx, rx) = mpsc::channel();
            let text = format!("第{turn}轮\n$private");
            assert_eq!(studio.play(text, tx, rx).unwrap(), Some(Event::Spoken));
        }
        let (tx, rx) = mpsc::channel();
        tx.send(Signal::Cancel).unwrap();
        assert_eq!(studio.play("取消".into(), tx, rx).unwrap(), None);
    }

    #[test]
    fn voice_events_preserve_text_and_bound_meter_values() {
        assert_eq!(parse("\u{feff}{\"type\":\"ready\"}"), Some(Event::Ready));
        assert_eq!(
            parse(r#"{"type":"partial","text":"青野 Board","level":1.2}"#),
            Some(Event::Partial {
                text: "青野 Board".into(),
                level: 1.
            })
        );
        assert_eq!(
            parse(r#"{"type":"final","text":"  打开笔记。 "}"#),
            Some(Event::Final("打开笔记。".into()))
        );
        assert_eq!(parse(r#"{"type":"spoken"}"#), Some(Event::Spoken));
        assert_eq!(
            parse(r#"{"type":"error","text":"未找到语音包"}"#),
            Some(Event::Error("未找到语音包".into()))
        );
        assert!(matches!(
            parse(r#"{"type":"final","text":" "}"#),
            Some(Event::Error(_))
        ));
        assert_eq!(parse(r#"{"type":"final"}"#), None);
        assert_eq!(parse("runtime diagnostic"), None);
    }

    #[test]
    fn narration_is_one_private_json_line_and_not_a_command_argument() {
        let text = "示例\n\"文字\" $env:USERNAME";
        let (cmd, input) = command(Some(text.into()));
        let input = input.unwrap();
        assert_eq!(input.lines().count(), 1);
        assert_eq!(
            serde_json::from_str::<Value>(&input).unwrap(),
            json!({"action":"speak","text":text})
        );
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(
            &args[..3],
            &["-NoProfile", "-NonInteractive", "-EncodedCommand"]
        );
        let command = STANDARD.decode(args[3]).unwrap();
        let expected: Vec<_> = POWERSHELL
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(command, expected);
        assert!(args[3].len() < 32000);
    }

    #[test]
    fn recognition_falls_back_only_to_complete_local_models() {
        use std::fs::{create_dir_all, write};
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let preferred = root.join("preferred");
        let local = root.join("models/assistant-asr");
        let hearing = root.join("Programs/Apellea/Hearing");
        let choose = || offline(root, Some(preferred.clone()), hearing.clone()).map(|x| x.1);
        create_dir_all(root.join("py312/Scripts")).unwrap();
        write(root.join("py312/Scripts/python.exe"), b"mock").unwrap();
        let make_model = |dir: &Path| {
            create_dir_all(dir).unwrap();
            for name in MODEL_FILES {
                write(dir.join(name), b"model").unwrap();
            }
        };
        make_model(&hearing);
        assert!(choose().is_none());
        for package in ["numpy", "sherpa_onnx"] {
            create_dir_all(root.join("py312/Lib/site-packages").join(package)).unwrap();
        }
        assert_eq!(choose().as_ref(), Some(&hearing));
        make_model(&local);
        assert_eq!(choose().as_ref(), Some(&local));
        make_model(&preferred);
        assert_eq!(choose().as_ref(), Some(&preferred));
        write(preferred.join("tokens.txt"), b"").unwrap();
        assert_eq!(choose().as_ref(), Some(&local));
    }
}
