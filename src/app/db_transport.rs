use crate::store::{ConnectionMode, DbProfile, DbTransport};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{io, path::Path, process::Stdio, sync::OnceLock, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    task::{JoinHandle, JoinSet},
};

pub(super) fn host(s: &str) -> Result<String, String> {
    if let Ok(ip) = s.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        return Ok(ip.to_string());
    }
    if s.is_empty()
        || s.starts_with('-')
        || !s
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err("主机名无效".into());
    }
    url::Host::parse(s)
        .map(|h| h.to_string())
        .map_err(|_| "主机名无效".into())
}

pub(super) fn port(value: &str) -> Result<u16, String> {
    value
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or("端口应为 1–65535".into())
}

pub(super) fn validate(profile: &DbProfile) -> Result<(), String> {
    let t = &profile.transport;
    let mysql = matches!(profile.kind.as_str(), "mysql" | "mariadb");
    if t.mode == ConnectionMode::Direct {
        return Ok(());
    }
    host(&profile.host)?;
    port(&profile.port)?;
    match t.mode {
        ConnectionMode::Tls if mysql => {
            if t.identity.is_empty() != t.certificate.is_empty() {
                return Err("客户端证书和私钥必须成对选择".into());
            }
            for path in [&t.ca, &t.certificate, &t.identity] {
                if !path.is_empty() && !Path::new(path).is_file() {
                    return Err(format!("找不到证书或私钥文件 {path}"));
                }
            }
        }
        ConnectionMode::Ssh if profile.kind != "sqlite" => {
            host(&t.host)?;
            port(&t.port)?;
            if t.user.is_empty()
                || t.user.starts_with('-')
                || !t
                    .user
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '\\'))
            {
                return Err("请填写有效的 SSH 用户名".into());
            }
            if !t.identity.is_empty() && !Path::new(&t.identity).is_file() {
                return Err("找不到 SSH 私钥文件".into());
            }
        }
        ConnectionMode::Http if mysql => {
            host(&t.host)?;
            port(&t.port)?;
            if t.user.contains(':') || (t.user.is_empty() && !t.password.is_empty()) {
                return Err("请填写有效的代理用户名".into());
            }
        }
        _ => return Err("该数据库不支持选定的连接方式".into()),
    }
    Ok(())
}

// The local socket exists only during a database operation and forwards only to the selected database.
pub(super) struct Link {
    pub target: DbProfile,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.abort()
        }
    }
}

impl Link {
    pub fn open(p: &DbProfile) -> Result<Self, String> {
        validate(p)?;
        let mut target = p.clone();
        if matches!(
            p.transport.mode,
            ConnectionMode::Direct | ConnectionMode::Tls
        ) {
            return Ok(Self {
                target,
                worker: None,
            });
        }
        let db_host = host(&p.host)?;
        let authority = if db_host.contains(':') {
            format!("[{db_host}]:{}", p.port)
        } else {
            format!("{db_host}:{}", p.port)
        };
        let mut endpoint = p.transport.clone();
        endpoint.host = host(&endpoint.host)?;
        static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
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
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        target.host = "127.0.0.1".into();
        target.port = listener
            .local_addr()
            .map_err(|e| e.to_string())?
            .port()
            .to_string();
        target.transport = Default::default();
        let _entered = runtime.enter();
        let listener = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
        let worker=runtime.spawn(async move{
            let mut connections=JoinSet::new();
            loop {
                tokio::select!{
                    Some(_) = connections.join_next(), if !connections.is_empty()=>{},
                    accepted=listener.accept(), if connections.len()<8=>{
                        let Ok((mut client,_))=accepted else{break};
                        let t=endpoint.clone();
                        let db=authority.clone();
                        connections.spawn(async move{
                            if t.mode==ConnectionMode::Ssh {
                                ssh(&mut client,t,db).await
                            }else{
                                let mut remote=tokio::time::timeout(Duration::from_secs(10),connect(&t,&db)).await??;
                                tokio::io::copy_bidirectional(&mut client,&mut remote).await.map(|_|())
                            }
                        });
                    }
                }
            }
        });
        Ok(Self {
            target,
            worker: Some(worker),
        })
    }
}

async fn connect(t: &DbTransport, db: &str) -> io::Result<TcpStream> {
    let mut stream =
        TcpStream::connect((t.host.as_str(), port(&t.port).map_err(io::Error::other)?)).await?;
    let mut header = format!("CONNECT {db} HTTP/1.1\r\nHost: {db}\r\n");
    if !t.user.is_empty() {
        let credentials = STANDARD.encode(format!("{}:{}", t.user, t.password));
        header.push_str(&format!("Proxy-Authorization: Basic {credentials}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes()).await?;
    // A MySQL greeting may already follow the proxy's header in the same packet.
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        if response.len() >= 16384 {
            return Err(io::Error::other("代理响应头过长"));
        }
        response.push(stream.read_u8().await?);
    }
    let status = String::from_utf8_lossy(&response);
    let mut parts = status
        .lines()
        .next()
        .unwrap_or_default()
        .split_ascii_whitespace();
    if !matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) || parts.next() != Some("200") {
        return Err(io::Error::other("代理拒绝了数据库连接"));
    }
    Ok(stream)
}

async fn ssh(client: &mut TcpStream, t: DbTransport, db: String) -> io::Result<()> {
    let command = crate::remote::stdio_tunnel(&t, &db).map_err(io::Error::other)?;
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("SSH 输入不可用"))?;
    let mut output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("SSH 输出不可用"))?;
    let (mut reader, mut writer) = client.split();
    tokio::select! {
        r=tokio::io::copy(&mut reader,&mut input)=>r?,
        r=tokio::io::copy(&mut output,&mut writer)=>r?,
    };
    let _ = child.kill().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Link, validate};
    use crate::store::{ConnectionMode, DbProfile, DbTransport};
    use std::io::{Read, Write};
    #[test]
    fn proxy_does_not_consume_the_server_greeting() {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = DbProfile {
            kind: "mysql".into(),
            host: "db.test".into(),
            port: "3306".into(),
            transport: DbTransport {
                mode: ConnectionMode::Http,
                host: "127.0.0.1".into(),
                port: proxy.local_addr().unwrap().port().to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        let server = std::thread::spawn(move || {
            let (mut client, _) = proxy.accept().unwrap();
            let mut header = vec![];
            while !header.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                header.push(byte[0])
            }
            assert!(header.starts_with(b"CONNECT db.test:3306 HTTP/1.1\r\n"));
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\nhello").unwrap();
        });
        let link = Link::open(&p).unwrap();
        let mut socket = std::net::TcpStream::connect((
            link.target.host.as_str(),
            link.target.port.parse::<u16>().unwrap(),
        ))
        .unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .unwrap();
        let mut bytes = [0; 5];
        socket.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"hello");
        server.join().unwrap();
    }

    #[test]
    fn invalid_transport_cannot_fall_back_to_plaintext() {
        let mut p = DbProfile {
            kind: "postgres".into(),
            host: "db.test".into(),
            port: "5432".into(),
            ..Default::default()
        };
        p.transport.mode = ConnectionMode::Tls;
        assert!(validate(&p).is_err());
        p.kind = "mysql".into();
        p.transport.certificate = "client.pem".into();
        assert!(validate(&p).is_err());
        p.transport = DbTransport {
            mode: ConnectionMode::Ssh,
            user: "dev".into(),
            host: "-bad".into(),
            port: "22".into(),
            ..Default::default()
        };
        assert!(validate(&p).is_err());
    }
}
