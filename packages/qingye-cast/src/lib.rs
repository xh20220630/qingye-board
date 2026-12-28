mod media;
mod repair;
mod rtp;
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
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

const PORT: u16 = 43991;
const VIDEO_PORT: u16 = 43992;
const PAIR_LIFE: Duration = Duration::from_secs(120);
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
        let dir = self.file.parent().context("没有投屏数据目录")?;
        fs::create_dir_all(dir)?;
        let bytes = (self.protect)(&serde_json::to_vec(id)?, true).map_err(anyhow::Error::msg)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&self.file)?;
        Ok(())
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct Snapshot {
    pub name: String,
    pub qr: String,
    pub addresses: String,
    pub paired: Vec<String>,
    pub phone: Option<String>,
    pub format: String,
    pub fps: u32,
    pub received: u32,
    pub encoded: Option<u8>,
    pub phone_hz: u8,
    pub capture_hz: u8,
    pub target_mbps: u32,
    pub repaired: u32,
    pub enhanced: bool,
    pub mbps: f32,
    pub lost: u32,
    pub notice: String,
    pub error: bool,
}

struct State {
    identity: Identity,
    expires: Instant,
    secret: String,
    view: Snapshot,
    active: Option<Arc<AtomicBool>>,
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
        self.view.paired = self.identity.phones.values().cloned().collect();
        self.view.paired.sort();
    }
}

struct Shared {
    state: Mutex<State>,
    tls: Arc<ServerConfig>,
    store: Store,
    quit: AtomicBool,
    pending: AtomicUsize,
    sharpen: AtomicBool,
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
    pub fn listen(hwnd: isize, file: PathBuf, protect: Protect) -> Result<Self> {
        let tcp =
            TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT)).context("投屏端口 43991 被占用")?;
        let udp =
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).context("设备发现端口 43991 被占用")?;
        Self::start(hwnd, Store { file, protect }, tcp, udp)
    }

    fn start(hwnd: isize, store: Store, tcp: TcpListener, udp: UdpSocket) -> Result<Self> {
        tcp.set_nonblocking(true)?;
        udp.set_nonblocking(true)?;
        let identity = store.load().context("读取投屏配对信息失败")?;
        let tls = ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.cert.clone().into()],
            PrivatePkcs8KeyDer::from(identity.key.clone()).into(),
        )?;
        let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "青野电脑".into());
        let offer = format!("QYCAST1 {}", json!({"id":hash(&identity.cert),"name":name}));
        let mut state = State {
            identity,
            expires: Instant::now(),
            secret: String::new(),
            active: None,
            view: Snapshot {
                name,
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
            sharpen: AtomicBool::new(true),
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
                        && server.pending.load(Relaxed) < 5
                    {
                        let s = server.clone();
                        s.pending.fetch_add(1, Relaxed);
                        thread::spawn(move || {
                            let _ = s.handle(socket, peer);
                            s.pending.fetch_sub(1, Relaxed);
                        });
                    }
                    if checked.elapsed() >= Duration::from_secs(3) {
                        let ips = addresses();
                        let mut state = server.state.lock().unwrap();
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
        self.0.sharpen.store(on, Relaxed);
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.state.lock().unwrap().view.clone()
    }
    pub fn disconnect(&self) {
        if let Some(stop) = &self.0.state.lock().unwrap().active {
            stop.store(true, Relaxed);
        }
    }
    pub fn refresh(&self) -> Result<()> {
        let mut state = self.0.state.lock().unwrap();
        state.view.addresses = addresses();
        state.view.notice.clear();
        state.view.error = false;
        state.rotate()
    }
    pub fn forget(&self) -> Result<()> {
        let mut state = self.0.state.lock().unwrap();
        ensure!(state.active.is_none(), "请先断开投屏");
        let old = std::mem::take(&mut state.identity.phones);
        if let Err(e) = self.0.store.save(&state.identity) {
            state.identity.phones = old;
            return Err(e);
        }
        state.update_phones();
        state.view.notice = "已解除所有配对".into();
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
        BufReader::new((&mut tls).take(2049)).read_line(&mut request)?;
        ensure!(
            request.len() <= 2048 && request.ends_with('\n'),
            "无效的配对消息"
        );
        let value: Value = serde_json::from_str(&request)?;
        let token = value["token"].as_str().unwrap_or_default();
        let (stop, phone) = {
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
                state.view.notice = format!("已配对 {name}，在手机上点「开始投屏」");
                let name = state.view.name.clone();
                drop(state);
                return reply(&mut tls, json!({"name":name,"token":key}));
            }
            let Some(phone) = state
                .identity
                .phones
                .get(&hash(token.as_bytes()))
                .cloned()
                .filter(|_| value["op"] == "cast")
            else {
                drop(state);
                return reply(&mut tls, json!({"error":"这台手机尚未配对，请重新扫码"}));
            };
            if state.active.is_some() {
                drop(state);
                return reply(&mut tls, json!({"error":"电脑正在投屏，请先结束当前连接"}));
            }
            let stop = Arc::new(AtomicBool::new(false));
            state.active = Some(stop.clone());
            state.view.phone = Some(phone.clone());
            state.view.format.clear();
            state.view.notice.clear();
            state.view.error = false;
            state.view.fps = 0;
            state.view.received = 0;
            state.view.encoded = None;
            state.view.repaired = 0;
            state.view.enhanced = self.sharpen.load(Relaxed);
            state.view.lost = 0;
            state.view.mbps = 0.;
            (stop, phone)
        };
        let result = media::receive(self, &mut tls, peer.ip(), stop.clone());
        let mut state = self.state.lock().unwrap();
        state.view.phone = None;
        state.active = None;
        if let Err(e) = result
            && !stop.load(Relaxed)
        {
            state.view.error = true;
            state.view.notice = format!("{e:#}");
        } else {
            state.view.notice = format!("已断开 {phone}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{ClientConfig, ClientConnection, RootCertStore};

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
        server.forget()?;
        assert!(server.0.store.load()?.phones.is_empty());
        assert!(request("cast", token)?["error"].is_string());
        assert!(server.snapshot().phone.is_none());
        Ok(())
    }
}
