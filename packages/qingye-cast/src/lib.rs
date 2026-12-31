mod media;
mod pacing;
mod repair;
mod rtp;
mod transfer;
mod video;

use anyhow::{Context, Result, ensure};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
pub use transfer::{Device, DeviceId, FileState, Message};

const PORT: u16 = 43991;
const VIDEO_PORT: u16 = 43992;
const PAIR_LIFE: Duration = Duration::from_secs(120);
const RESUME_WINDOW: Duration = Duration::from_secs(12);
type Tls = StreamOwned<ServerConnection, TcpStream>;
pub type Protect = fn(&[u8], bool) -> Result<Vec<u8>, String>;

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0; N];
    SystemRandom::new()
        .fill(&mut buf)
        .map_err(|_| anyhow::anyhow!("系统随机数不可用"))?;
    Ok(buf)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(bytes: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, bytes).as_ref())
}

#[derive(Serialize, Deserialize)]
struct Identity {
    cert: Vec<u8>,
    key: Vec<u8>,
    phones: HashMap<String, String>,
}

struct Store {
    file: PathBuf,
    protect: Protect,
}

impl Store {
    fn load(&self) -> Result<Identity> {
        match fs::read(&self.file) {
            Ok(bytes) => {
                let data = (self.protect)(&bytes, false).map_err(anyhow::Error::msg)?;
                Ok(serde_json::from_slice(&data)?)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = rcgen::generate_simple_self_signed(vec!["qingye.local".into()])?;
                let identity = Identity {
                    cert: key.cert.der().to_vec(),
                    key: key.signing_key.serialize_der(),
                    phones: HashMap::new(),
                };
                self.save(&identity)?;
                Ok(identity)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, id: &Identity) -> Result<()> {
        let dir = self.file.parent().context("没有设备数据目录")?;
        fs::create_dir_all(dir)?;
        let bytes = (self.protect)(&serde_json::to_vec(id)?, true).map_err(anyhow::Error::msg)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.file)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Starting,
    Live,
    Buffering,
    Reconnecting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Scale {
    Standard,
    #[default]
    Automatic,
    Qhd,
    Uhd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SenderFlow {
    pub sent: u8,
    pub tier: u8,
    pub peak_ms: u16,
    pub rtt_ms: Option<u16>,
    pub dropped: u32,
}

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub phase: Phase,
    pub name: String,
    pub computer_code: String,
    pub qr: String,
    pub addresses: String,
    pub paired: Vec<String>,
    pub devices: Vec<Device>,
    pub credential_count: usize,
    pub expires_in: u64,
    pub phone: Option<String>,
    pub format: String,
    pub sampled: bool,
    pub fps: u32,
    pub received: u32,
    pub encoded: Option<u8>,
    pub flow: Option<SenderFlow>,
    pub gpu_us: u32,
    pub gpu_fast: bool,
    pub skipped: u32,
    pub phone_hz: u8,
    pub capture_hz: u8,
    pub target_mbps: u32,
    pub repaired: u32,
    pub enhanced: bool,
    pub render_size: [u32; 2],
    pub display_size: [u32; 2],
    pub retries: u32,
    pub mbps: f32,
    pub lost: u32,
    pub notice: String,
    pub error: bool,
}

impl Snapshot {
    fn output(&mut self, [rw, rh, dw, dh]: [u32; 4]) {
        self.render_size = [rw, rh];
        self.display_size = [dw, dh];
        self.enhanced = rw > 0;
    }
}

struct Session {
    stop: Arc<AtomicBool>,
    owner: String,
    ticket: Option<String>,
    until: Option<Instant>,
}

struct State {
    identity: Identity,
    conversations: HashMap<String, transfer::Conversation>,
    expires: Instant,
    secret: String,
    view: Snapshot,
    active: Option<Session>,
}

impl State {
    fn rotate(&mut self) -> Result<()> {
        self.secret = hex(&random::<16>()?);
        self.expires = Instant::now() + PAIR_LIFE;
        self.view.qr = format!(
            "QYC1|{}|{}|{}",
            self.view.addresses,
            hash(&self.identity.cert),
            self.secret
        );
        Ok(())
    }
    fn update_phones(&mut self) {
        self.conversations
            .retain(|id, _| self.identity.phones.contains_key(id));
        for id in self.identity.phones.keys() {
            self.conversations.entry(id.clone()).or_default();
        }
        self.view.paired = self.identity.phones.values().cloned().collect();
        self.view.paired.sort();
        // 同一手机重新扫码会留下多个令牌。同名设备只合并展示，不按机型撤销凭据。
        self.view.paired.dedup();
    }

    fn expire_session(&mut self, now: Instant) {
        if let Some(session) = &self.active
            && let Some(until) = session.until
        {
            let stopped = session.stop.load(Relaxed);
            if stopped || now >= until {
                self.active = None;
                self.view.phase = Phase::Idle;
                self.view.phone = None;
                self.view.error = !stopped;
                if stopped {
                    self.view.notice = "投屏已结束".into();
                }
            }
        }
    }

    fn begin(
        &mut self,
        owner: String,
        phone: String,
        resume: Option<&str>,
        resumable: bool,
    ) -> Result<Arc<AtomicBool>> {
        let now = Instant::now();
        self.expire_session(now);
        let ticket = if let Some(ticket) = resume {
            let session = self
                .active
                .as_ref()
                .context("这次共享已结束，请在手机上重新开始投屏")?;
            ensure!(
                session.owner == owner
                    && session.ticket.as_deref() == Some(ticket)
                    && !session.stop.load(Relaxed),
                "这次共享已结束，请在手机上重新开始投屏"
            );
            ensure!(session.until.is_some(), "原连接仍在释放");
            Some(ticket.to_owned())
        } else {
            ensure!(self.active.is_none(), "电脑正在投屏，请先结束当前连接");
            if resumable {
                Some(hex(&random::<16>()?))
            } else {
                None
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.active = Some(Session {
            owner,
            ticket,
            until: None,
            stop: stop.clone(),
        });
        self.view = Snapshot {
            phase: Phase::Starting,
            phone: Some(phone),
            paired: std::mem::take(&mut self.view.paired),
            name: std::mem::take(&mut self.view.name),
            computer_code: std::mem::take(&mut self.view.computer_code),
            addresses: std::mem::take(&mut self.view.addresses),
            qr: std::mem::take(&mut self.view.qr),
            ..Default::default()
        };
        Ok(stop)
    }

    fn finish(&mut self, result: Result<media::End>) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if !active.stop.load(Relaxed) {
            match result {
                Ok(media::End::Network(reason)) => {
                    self.view.notice = reason.into();
                    if active.ticket.is_some() {
                        active.until = Some(Instant::now() + RESUME_WINDOW);
                        self.view.phase = Phase::Reconnecting;
                        return;
                    }
                    self.view.error = true;
                }
                Err(e) => {
                    self.view.error = true;
                    self.view.notice = format!("{e:#}");
                }
                Ok(media::End::Stopped) => {}
            }
        }
        if !self.view.error {
            self.view.notice = "投屏已结束".into();
        }
        self.view.phase = Phase::Idle;
        self.view.phone = None;
        self.active = None;
    }
}

struct Shared {
    state: Mutex<State>,
    tls: Arc<ServerConfig>,
    store: Store,
    quit: AtomicBool,
    pending: AtomicUsize,
    options: AtomicU32,
    hwnd: isize,
}
pub struct Receiver(Arc<Shared>);

fn addresses() -> String {
    let mut list: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|iface| match iface.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(ip),
            _ => None,
        })
        .collect();
    list.sort_unstable();
    list.dedup();
    list.into_iter()
        .map(|ip| ip.to_string())
        .collect::<Vec<_>>()
        .join(",")
}
fn local(peer: SocketAddr) -> bool {
    matches!(peer.ip(),std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() || ip.is_loopback())
}

impl Receiver {
    #[cfg(feature = "test-support")]
    pub fn test_pair(file: PathBuf) -> Result<Self> {
        let store = Store {
            file,
            protect: |bytes, _| Ok(bytes.to_vec()),
        };
        let mut identity = store.load()?;
        for _ in 0..2 {
            identity
                .phones
                .insert(hex(&random::<32>()?), "同名手机".into());
        }
        store.save(&identity)?;
        Self::start(
            0,
            store,
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?,
            UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?,
        )
    }

    pub fn listen(hwnd: isize, file: PathBuf, protect: Protect) -> Result<Self> {
        let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))
            .context("设备连接端口 43991 被占用")?;
        let udp =
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).context("设备发现端口 43991 被占用")?;
        Self::start(hwnd, Store { file, protect }, tcp, udp)
    }

    fn start(hwnd: isize, store: Store, tcp: TcpListener, udp: UdpSocket) -> Result<Self> {
        tcp.set_nonblocking(true)?;
        udp.set_nonblocking(true)?;
        let identity = store.load().context("读取设备配对信息失败")?;
        let tls = ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert.clone().into()],
            PrivatePkcs8KeyDer::from(identity.key.clone()).into(),
        )?;
        let pin = hash(&identity.cert);
        let computer_code = pin[..6].to_uppercase();
        let alias = format!("青野电脑 · {computer_code}");
        let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "青野电脑".into());
        let offer = format!("QYCAST1 {}", json!({"id":pin,"name":alias}));
        let mut state = State {
            identity,
            conversations: HashMap::new(),
            expires: Instant::now(),
            secret: String::new(),
            active: None,
            view: Snapshot {
                name,
                computer_code,
                addresses: addresses(),
                ..Default::default()
            },
        };
        state.rotate()?;
        state.update_phones();
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            store,
            tls: Arc::new(tls),
            quit: AtomicBool::new(false),
            pending: AtomicUsize::new(0),
            options: AtomicU32::new(Scale::Automatic as u32),
            hwnd,
        });
        let server = shared.clone();
        thread::Builder::new()
            .name("cast-listener".into())
            .spawn(move || {
                let mut checked = Instant::now();
                let mut probe = [0; 64];
                while !server.quit.load(Relaxed) {
                    for _ in 0..12 {
                        let Ok((len, peer)) = udp.recv_from(&mut probe) else {
                            break;
                        };
                        if local(peer) && &probe[..len] == b"QYCAST1?" {
                            let _ = udp.send_to(offer.as_bytes(), peer);
                        }
                    }
                    if let Ok((socket, peer)) = tcp.accept()
                        && local(peer)
                        && server.pending.load(Relaxed) < 12
                    {
                        let s = server.clone();
                        s.pending.fetch_add(1, Relaxed);
                        thread::spawn(move || {
                            let _ = s.handle(socket, peer);
                            s.pending.fetch_sub(1, Relaxed);
                        });
                    }
                    server.state.lock().unwrap().expire_session(Instant::now());
                    if checked.elapsed() >= Duration::from_secs(3) {
                        let ips = addresses();
                        let mut state = server.state.lock().unwrap();
                        for chat in state.conversations.values_mut() {
                            chat.expire_offers();
                        }
                        if state.view.addresses != ips || Instant::now() >= state.expires {
                            state.view.addresses = ips;
                            let _ = state.rotate();
                        }
                        checked = Instant::now();
                    }
                    thread::sleep(Duration::from_millis(30));
                }
            })?;
        Ok(Self(shared))
    }
    pub fn set_enhancement(&self, on: bool) {
        self.set_output(
            if on {
                Scale::Automatic
            } else {
                Scale::Standard
            },
            false,
        );
    }
    pub fn set_output(&self, scale: Scale, center: bool) {
        self.0
            .options
            .store(scale as u32 | ((center as u32) << 2), Relaxed);
    }
    pub fn snapshot(&self) -> Snapshot {
        let state = self.0.state.lock().unwrap();
        let mut snapshot = state.view.clone();
        snapshot.credential_count = state.identity.phones.len();
        snapshot.devices = state.devices();
        if snapshot.phase == Phase::Idle {
            snapshot.expires_in = state
                .expires
                .saturating_duration_since(Instant::now())
                .as_secs();
        }
        snapshot
    }
    pub fn disconnect(&self) {
        let mut state = self.0.state.lock().unwrap();
        if let Some(session) = &state.active {
            session.stop.store(true, Relaxed);
        }
        state.expire_session(Instant::now());
    }
    pub fn refresh(&self) -> Result<()> {
        let mut state = self.0.state.lock().unwrap();
        state.view.addresses = addresses();
        state.view.notice.clear();
        state.view.error = false;
        state.rotate()
    }
    pub fn forget(&self) -> Result<()> {
        self.revoke(None)
    }
    pub fn forget_device(&self, device: &DeviceId) -> Result<()> {
        self.revoke(Some(device))
    }
    fn revoke(&self, device: Option<&DeviceId>) -> Result<()> {
        let mut state = self.0.state.lock().unwrap();
        ensure!(
            !state
                .active
                .as_ref()
                .is_some_and(|s| device.is_none_or(|id| id.0 == s.owner)),
            "请先断开投屏"
        );
        let old = state.identity.phones.clone();
        if let Some(id) = device {
            state.identity.phones.remove(&id.0);
        } else {
            state.identity.phones.clear();
        }
        if let Err(e) = self.0.store.save(&state.identity) {
            state.identity.phones = old;
            return Err(e);
        }
        state.update_phones();
        state.view.notice = "已解除配对".into();
        state.view.error = false;
        state.rotate()
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        self.0.quit.store(true, Relaxed);
        self.disconnect();
    }
}

fn reply(tls: &mut Tls, value: Value) -> Result<()> {
    writeln!(tls, "{value}")?;
    tls.flush()?;
    Ok(())
}

impl Shared {
    fn handle(self: &Arc<Self>, socket: TcpStream, peer: SocketAddr) -> Result<()> {
        // Windows 接受的连接可能沿用监听套接字的非阻塞模式。TLS 工作线程使用带超时的阻塞 I/O。
        socket.set_nonblocking(false)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut tls = StreamOwned::new(ServerConnection::new(self.tls.clone())?, socket);
        let mut request = String::new();
        // 文件数据只能在收到接收方确认后发送，首行不包含二进制数据。
        BufReader::new((&mut tls).take(transfer::HEADER_LIMIT + 1)).read_line(&mut request)?;
        ensure!(
            request.len() as u64 <= transfer::HEADER_LIMIT && request.ends_with('\n'),
            "无效的配对消息"
        );
        let value: Value = serde_json::from_str(&request)?;
        let token = value["token"].as_str().unwrap_or_default();
        if value["op"] == "share" {
            return self.transfer(&mut tls, &hash(token.as_bytes()), &value);
        }
        ensure!(request.len() <= 2048, "无效的配对消息");
        let (stop, ticket) = {
            let mut state = self.state.lock().unwrap();
            if self.quit.load(Relaxed) {
                return Ok(());
            }
            if value["op"] == "pair" {
                if Instant::now() >= state.expires
                    || !bool::from(state.secret.as_bytes().ct_eq(token.as_bytes()))
                {
                    drop(state);
                    return reply(&mut tls, json!({"error":"二维码已过期，请重新扫码"}));
                }
                if state.identity.phones.len() >= 32 || state.active.is_some() {
                    drop(state);
                    return reply(
                        &mut tls,
                        json!({"error":"电脑忙或配对已满，请在电脑上管理连接"}),
                    );
                }
                let name: String = value["phone"]
                    .as_str()
                    .unwrap_or("Android")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(40)
                    .collect();
                let key = hex(&random::<32>()?);
                let digest = hash(key.as_bytes());
                state.rotate()?;
                state.identity.phones.insert(digest.clone(), name.clone());
                if self.store.save(&state.identity).is_err() {
                    state.identity.phones.remove(&digest);
                    drop(state);
                    return reply(
                        &mut tls,
                        json!({"error":"电脑无法保存配对，请检查数据目录"}),
                    );
                }
                state.update_phones();
                state.view.error = false;
                state.view.notice = format!("已配对 {name}");
                let name = state.view.name.clone();
                drop(state);
                return reply(&mut tls, json!({"name":name,"token":key}));
            }
            let owner = hash(token.as_bytes());
            let Some(phone) = state
                .identity
                .phones
                .get(&owner)
                .cloned()
                .filter(|_| value["op"] == "cast")
            else {
                drop(state);
                return reply(&mut tls, json!({"error":"这台手机尚未配对，请重新扫码"}));
            };
            let resume = value["resume"].as_str();
            let retry = state.active.as_ref().is_some_and(|s| {
                s.owner == owner
                    && resume.is_some()
                    && s.ticket.as_deref() == resume
                    && !s.stop.load(Relaxed)
                    && s.until.is_none()
            });
            let stop = match state.begin(owner, phone, resume, value["media"] == 3) {
                Ok(stop) => stop,
                Err(e) => {
                    drop(state);
                    return reply(&mut tls, json!({"error":e.to_string(),"retry":retry}));
                }
            };
            (stop, state.active.as_ref().and_then(|s| s.ticket.clone()))
        };
        let nack = ticket.is_some() && value["nack"] == true;
        let result = media::receive(self, &mut tls, peer.ip(), stop, ticket, nack);
        self.state.lock().unwrap().finish(result);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{ClientConfig, ClientConnection, RootCertStore};

    #[test]
    #[ignore = "需要 Windows D3D11 和空闲的投屏视频端口"]
    fn interrupted_tls_session_resumes_with_new_media_and_respects_stop() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = tcp.local_addr()?;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let store = Store {
            file: dir.path().join("identity"),
            protect: |bytes, _| Ok(bytes.to_vec()),
        };
        let mut identity = store.load()?;
        let token = hex(&random::<32>()?);
        identity
            .phones
            .insert(hash(token.as_bytes()), "fixture".into());
        store.save(&identity)?;
        let mut roots = RootCertStore::empty();
        roots.add(identity.cert.into())?;
        let config = Arc::new(
            ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth(),
        );
        let server = Receiver::start(0, store, tcp, udp)?;
        let connect = |resume: Option<&str>| -> Result<_> {
            let socket = TcpStream::connect(addr)?;
            socket.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut link = StreamOwned::new(
                ClientConnection::new(config.clone(), "qingye.local".try_into()?)?,
                socket,
            );
            writeln!(
                link,
                "{}",
                json!({"op":"cast","token":token,"media":3,"resume":resume,"nack":true})
            )?;
            link.flush()?;
            let mut line = String::new();
            BufReader::new(&mut link).read_line(&mut line)?;
            Ok((link, serde_json::from_str::<Value>(&line)?))
        };
        let wait = |phase| {
            let start = Instant::now();
            while server.snapshot().phase != phase && start.elapsed() < Duration::from_secs(3) {
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(server.snapshot().phase, phase);
        };
        let (link, first) = connect(None)?;
        let ticket = first["resume"].as_str().context("没有协商恢复能力")?;
        drop(link);
        wait(Phase::Reconnecting);
        let (mut link, next) = connect(Some(ticket))?;
        assert_eq!(next["media"], 3);
        assert_eq!(next["nack"], true);
        assert_eq!(next["flow"], true);
        assert_eq!(next["pace"], true);
        assert_ne!(first["key"], next["key"]);
        link.write_all(&[1, 2])?;
        link.flush()?;
        loop {
            let mut size = [0u8; 2];
            link.read_exact(&mut size)?;
            let mut message = vec![0u8; u16::from_be_bytes(size) as usize];
            link.read_exact(&mut message)?;
            if message[1] == 204 {
                assert_eq!(&message[8..12], b"QRTT");
                assert_eq!(&message[12..16], &2u32.to_be_bytes());
                assert_eq!(&message[16..], &[0; 8]);
                break;
            }
            assert_eq!(message[1], 201);
        }
        media::check_loopback_retry(&mut link, &next)?;
        let start = Instant::now();
        while !server.snapshot().sampled && start.elapsed() < Duration::from_secs(2) {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server.snapshot().retries, 2);
        assert_eq!(server.snapshot().lost, 0);
        server.disconnect();
        let mut bye = false;
        while !bye {
            let mut size = [0u8; 2];
            link.read_exact(&mut size)?;
            let mut message = vec![0u8; u16::from_be_bytes(size) as usize];
            link.read_exact(&mut message)?;
            bye = message[1] == 203;
        }
        wait(Phase::Idle);
        assert!(connect(Some(ticket))?.1["error"].is_string());
        Ok(())
    }

    #[test]
    fn resume_only_current_phone_before_expiry_and_never_after_stop() -> Result<()> {
        let mut state = State {
            conversations: HashMap::new(),
            identity: Identity {
                cert: vec![],
                key: vec![],
                phones: HashMap::from([
                    ("first".into(), "phone".into()),
                    ("second".into(), "phone".into()),
                ]),
            },
            expires: Instant::now(),
            secret: String::new(),
            active: None,
            view: Snapshot::default(),
        };
        state.update_phones();
        assert_eq!(state.view.paired, ["phone"]);
        assert_eq!(state.identity.phones.len(), 2);
        let start = |s: &mut State, owner: &str, resume: Option<&str>| {
            s.begin(owner.to_owned(), "phone".into(), resume, true)
        };
        let _ = start(&mut state, "first", None)?;
        let ticket = state.active.as_ref().unwrap().ticket.clone().unwrap();
        assert!(start(&mut state, "first", Some(&ticket)).is_err());
        state.finish(Ok(media::End::Network("offline")));
        assert_eq!(state.view.phase, Phase::Reconnecting);
        assert!(start(&mut state, "second", Some(&ticket)).is_err());
        assert!(start(&mut state, "first", Some("wrong")).is_err());
        assert!(start(&mut state, "first", None).is_err());
        let stop = start(&mut state, "first", Some(&ticket))?;
        assert_eq!(state.view.phase, Phase::Starting);
        state.finish(Ok(media::End::Network("offline")));
        stop.store(true, Relaxed);
        state.expire_session(Instant::now());
        assert!(start(&mut state, "first", Some(&ticket)).is_err());
        assert_eq!(state.view.phase, Phase::Idle);
        assert!(!state.view.error);
        let _ = start(&mut state, "first", None)?;
        state.finish(Ok(media::End::Network("offline")));
        state.expire_session(Instant::now() + RESUME_WINDOW);
        assert!(state.active.is_none());
        assert!(state.view.error);
        let _ = start(&mut state, "first", None)?;
        state.finish(Ok(media::End::Stopped));
        assert!(state.active.is_none());
        assert!(!state.view.error);
        Ok(())
    }

    #[test]
    fn pairing_is_single_use_persistent_and_revocable() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = tcp.local_addr()?;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let store = Store {
            file: dir.path().join("identity"),
            protect: |bytes, _| Ok(bytes.to_vec()),
        };
        let mut roots = RootCertStore::empty();
        roots.add(store.load()?.cert.into())?;
        let config = Arc::new(
            ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth(),
        );
        let server = Receiver::start(0, store, tcp, udp)?;
        let request = |op: &str, token: &str| -> Result<Value> {
            let socket = TcpStream::connect(addr)?;
            socket.set_read_timeout(Some(Duration::from_secs(4)))?;
            let mut link = StreamOwned::new(
                ClientConnection::new(config.clone(), "qingye.local".try_into()?)?,
                socket,
            );
            writeln!(link, "{}", json!({"op":op,"token":token,"phone":"phone"}))?;
            link.flush()?;
            let mut line = String::new();
            BufReader::new(link).read_line(&mut line)?;
            Ok(serde_json::from_str(&line)?)
        };
        let code = || server.snapshot().qr.rsplit('|').next().unwrap().to_owned();
        let previous = code();
        server.refresh()?;
        assert!(request("pair", &previous)?["error"].is_string());
        let once = code();
        let pair = request("pair", &once)?;
        let token = pair["token"].as_str().context("配对未返回令牌")?;
        assert!(request("pair", &once)?["error"].is_string());
        let identity = server.0.store.load()?;
        assert_eq!(identity.phones[&hash(token.as_bytes())], "phone");
        assert!(!identity.phones.contains_key(token));
        let second = request("pair", &code())?;
        assert_ne!(second["token"].as_str(), Some(token));
        let paired = server.snapshot();
        assert_eq!(paired.paired, ["phone"]);
        assert_eq!(paired.credential_count, 2);
        server.forget()?;
        assert_eq!(server.snapshot().credential_count, 0);
        assert!(server.0.store.load()?.phones.is_empty());
        assert!(request("cast", token)?["error"].is_string());
        assert!(server.snapshot().phone.is_none());
        Ok(())
    }
}
