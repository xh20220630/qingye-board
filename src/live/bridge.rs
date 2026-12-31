use super::Update;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::mpsc,
    time::timeout,
};

pub(super) async fn run(
    script: &str,
    config: serde_json::Value,
    tx: &mpsc::Sender<Update>,
) -> Result<(), &'static str> {
    if tx.is_closed() {
        return Ok(());
    }
    // 平台凭据只由适配器读取，不作为命令行参数传递。
    let mut child = Command::new("node.exe")
        .args(["--input-type=module", "--eval", script, "--"])
        .arg(config.to_string())
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "无法启动 Node.js，请安装 24 或更高版本并检查 PATH")?;
    let output = child.stdout.take().ok_or("无法读取直播间消息")?;
    let mut lines = BufReader::new(output);
    let mut bytes = Vec::new();
    let result = loop {
        bytes.clear();
        let mut line = (&mut lines).take(128 * 1024);
        let read = tokio::select! {
            _ = tx.closed() => break Ok(()),
            result = line.read_until(b'\n', &mut bytes) => result,
        };
        if !matches!(read, Ok(1..)) || !bytes.ends_with(b"\n") {
            break Err("直播间连接中断，请检查 Node.js 和消息源后重试");
        }
        let Ok(update) = serde_json::from_slice::<Update>(&bytes) else {
            break Err("无法识别直播间消息，请检查适配器版本");
        };
        let failed = matches!(update, Update::Error { .. });
        if tx.send(update).await.is_err() || failed {
            break Ok(());
        }
    };
    // stdin 是独占的生命周期信号。连接结束或工作台退出时，适配器一并释放原生读取器。
    drop(child.stdin.take());
    // 自管项目可能正在申请授权，给启动和结束两个请求各留出一次超时。
    let grace = if config.get("projectFile").is_some() {
        18
    } else {
        2
    };
    let _ = timeout(Duration::from_secs(grace), child.wait()).await;
    result
}
