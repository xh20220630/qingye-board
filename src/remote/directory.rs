use super::{SshProfile, destination, start};
use russh_sftp::client::{SftpSession, error::Error, fs::ReadDir};
use std::{process::Stdio, sync::OnceLock, time::Duration};
use tokio::{
    process::Child,
    runtime::Runtime,
    sync::{mpsc, oneshot},
    time::timeout,
};

type Listing = Result<(String, ReadDir), String>;
struct Request {
    path: String,
    reply: oneshot::Sender<Listing>,
}

pub(crate) struct DirectorySession {
    requests: mpsc::UnboundedSender<Request>,
    worker: tokio::task::JoinHandle<()>,
}

impl Drop for DirectorySession {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl DirectorySession {
    pub(crate) fn new(profile: SshProfile) -> Result<Self, String> {
        if profile.options.get("sftp").is_some_and(|s| s == "0") {
            return Err("该连接未开启 SFTP".into());
        }
        static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
        let runtime = RUNTIME
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let (requests, mut rx) = mpsc::unbounded_channel::<Request>();
        let worker = runtime.spawn(async move {
            let mut connection = None;
            while let Some(mut request) = rx.recv().await {
                // Only the most recent navigation can still be visible.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                if request.reply.is_closed() {
                    continue;
                }
                let result = timeout(
                    Duration::from_secs(45),
                    list(&mut connection, &profile, &request.path),
                )
                .await
                .unwrap_or_else(|_| {
                    connection = None;
                    Err("读取目录超时".into())
                });
                let _ = request.reply.send(result);
            }
        });
        Ok(Self { requests, worker })
    }

    pub(crate) fn read(&self, path: String) -> impl Future<Output = Listing> + Send + use<> {
        let (reply, result) = oneshot::channel();
        let _ = self.requests.send(Request { path, reply });
        async move { result.await.map_err(|_| "SFTP 会话已关闭")? }
    }
}

struct Connection {
    child: Child,
    session: SftpSession,
}

async fn connect(profile: &SshProfile) -> Result<Connection, String> {
    // Keep OpenSSH responsible for host keys, aliases, jump hosts and askpass.
    let mut cmd = start(profile, false, false)?;
    cmd.args(["-T", "-s", "-o", "ClearAllForwardings=yes"]);
    destination(&mut cmd, profile);
    cmd.arg("sftp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = tokio::process::Command::from(cmd)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let stream = tokio::io::join(child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let mut stderr = child.stderr.take().unwrap();
    let diagnostics = tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut bytes = vec![];
        let _ = (&mut stderr).take(4096).read_to_end(&mut bytes).await;
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&bytes).trim().to_owned()
    });
    match SftpSession::new(stream).await {
        Ok(session) => Ok(Connection { child, session }),
        Err(e) => {
            let _ = child.kill().await;
            let detail = diagnostics.await.unwrap_or_default();
            Err(if detail.is_empty() {
                e.to_string()
            } else {
                detail
            })
        }
    }
}

async fn list(connection: &mut Option<Connection>, profile: &SshProfile, path: &str) -> Listing {
    let reuse = connection
        .as_mut()
        .is_some_and(|c| matches!(c.child.try_wait(), Ok(None)));
    if !reuse {
        *connection = None;
    }
    // Only retry an interrupted read on a reused channel, never a server rejection.
    let mut retry = reuse;
    loop {
        if connection.is_none() {
            *connection = Some(connect(profile).await?);
        }
        let session = &connection.as_ref().unwrap().session;
        let result = async {
            let dir = session.canonicalize(path).await?;
            let files = session.read_dir(dir.clone()).await?;
            Ok((dir, files))
        }
        .await;
        match result {
            Ok(listing) => return Ok(listing),
            Err(e @ Error::Status(_)) => return Err(e.to_string()),
            Err(e) => {
                *connection = None;
                if !retry {
                    return Err(e.to_string());
                }
                retry = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "loopback SSH and SFTP test service"]
    async fn reuses_and_recovers_process() {
        let profile = super::super::tests::fixture();
        let mut connection = None;
        list(&mut connection, &profile, ".").await.unwrap();
        let pid = connection.as_ref().unwrap().child.id().unwrap();
        list(&mut connection, &profile, "/").await.unwrap();
        assert_eq!(connection.as_ref().unwrap().child.id(), Some(pid));
        connection.as_mut().unwrap().child.kill().await.unwrap();
        list(&mut connection, &profile, ".").await.unwrap();
        assert_ne!(connection.as_ref().unwrap().child.id(), Some(pid));
    }
}
