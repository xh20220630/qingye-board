use super::*;
use rustls::{ClientConfig, ClientConnection, RootCertStore};

type Client = BufReader<StreamOwned<ClientConnection, TcpStream>>;

struct Fixture {
    server: Receiver,
    addr: SocketAddr,
    config: Arc<ClientConfig>,
    dir: tempfile::TempDir,
    first: DeviceId,
}

impl Fixture {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = tcp.local_addr()?;
        let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let store = Store {
            file: dir.path().join("identity"),
            protect: |bytes, _| Ok(bytes.to_vec()),
        };
        let mut identity = store.load()?;
        for token in ["one", "two"] {
            identity
                .phones
                .insert(hash(token.as_bytes()), "同名手机".into());
        }
        store.save(&identity)?;
        let mut roots = RootCertStore::empty();
        roots.add(identity.cert.into())?;
        let config = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        Ok(Self {
            server: Receiver::start(0, store, tcp, udp)?,
            addr,
            config: Arc::new(config),
            dir,
            first: DeviceId(hash(b"one")),
        })
    }

    fn open(&self, token: &str, mut header: Value) -> Result<Client> {
        let socket = TcpStream::connect(self.addr)?;
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        socket.set_write_timeout(Some(Duration::from_secs(4)))?;
        let mut tls = StreamOwned::new(
            ClientConnection::new(self.config.clone(), "qingye.local".try_into()?)?,
            socket,
        );
        header["op"] = json!("share");
        header["v"] = json!(1);
        header["token"] = json!(token);
        writeln!(tls, "{header}")?;
        tls.flush()?;
        Ok(BufReader::new(tls))
    }

    fn request(&self, token: &str, header: Value) -> Result<Value> {
        read(&mut self.open(token, header)?)
    }

    fn upload(&self, name: &str, size: usize) -> Result<(Client, u64)> {
        let mut client = self.open("one", json!({"action":"upload", "name":name, "size":size}))?;
        assert_eq!(read(&mut client)?["wait"], true);
        let id = self.server.messages(&self.first).last().unwrap().id;
        Ok((client, id))
    }

    fn wait_for(&self, state: FileState) {
        for _ in 0..200 {
            if self.server.messages(&self.first).last().unwrap().file == Some(state) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("未等到文件状态 {state:?}");
    }
}

fn read(link: &mut Client) -> Result<Value> {
    let mut line = String::new();
    link.read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[test]
fn isolated_devices_exchange_text_and_revoke_one_identity() -> Result<()> {
    let f = Fixture::new()?;
    let devices = f.server.snapshot().devices;
    assert_eq!(devices.len(), 2);
    assert_ne!(devices[0].id.code(), devices[1].id.code());
    let sync = json!({"action":"sync"});
    assert!(f.request("unknown", sync.clone())?["error"].is_string());
    let text = "  今晚见\n第二行 📱  ";
    assert_eq!(
        f.request("one", json!({"action":"text","text":text}))?["ok"],
        true
    );
    assert_eq!(&*f.server.messages(&f.first)[0].body, text);
    f.server.send_text(&f.first, "收到")?;
    let result = f.request("one", sync.clone())?;
    assert_eq!(result["device"], f.first.code());
    assert_eq!(result["items"][0]["phone"], true);
    assert_eq!(result["items"][1]["body"], "收到");
    assert!(
        f.request("one", json!({"action":"sync","since":result["revision"]}))?
            .get("items")
            .is_none()
    );
    assert_eq!(f.request("two", sync.clone())?["items"], json!([]));
    assert!(
        f.request(
            "one",
            json!({"action":"text","text":"x".repeat(MAX_TEXT+1)})
        )?["error"]
            .is_string()
    );
    assert!(!String::from_utf8(fs::read(f.dir.path().join("identity"))?)?.contains("今晚见"));
    f.server.forget_device(&f.first)?;
    assert!(f.server.messages(&f.first).is_empty());
    assert!(f.server.send_text(&f.first, "不可发出").is_err());
    assert!(f.request("one", sync.clone())?["error"].is_string());
    assert!(f.request("two", sync)?["items"].is_array());
    assert_eq!(f.server.0.store.load()?.phones.len(), 1);
    Ok(())
}

#[test]
fn upload_needs_consent_and_commits_only_complete_verified_new_files() -> Result<()> {
    let f = Fixture::new()?;
    let data = vec![0xf2; 131073];
    let dest = f.dir.path().join("照片.jpg");
    let (mut link, id) = f.upload("照片.jpg", data.len())?;
    assert!(!dest.exists());
    assert!(
        f.server
            .accept_file(&DeviceId(hash(b"two")), id, dest.clone())
            .is_err()
    );
    f.server.accept_file(&f.first, id, dest.clone())?;
    assert_eq!(read(&mut link)?["ready"], true);
    link.get_mut().write_all(&data)?;
    link.get_mut()
        .write_all(digest::digest(&digest::SHA256, &data).as_ref())?;
    link.get_mut().flush()?;
    assert_eq!(read(&mut link)?["ok"], true);
    assert_eq!(fs::read(&dest)?, data);
    for (name, bytes, valid_hash) in [
        ("照片.jpg", 3, true),
        ("坏文件", 3, false),
        ("不完整", 1, false),
    ] {
        let path = f.dir.path().join(name);
        let (mut link, id) = f.upload(name, 3)?;
        f.server.accept_file(&f.first, id, path.clone())?;
        assert_eq!(read(&mut link)?["ready"], true);
        link.get_mut().write_all(&b"abc"[..bytes])?;
        if bytes == 3 {
            let hash = digest::digest(&digest::SHA256, b"abc");
            link.get_mut()
                .write_all(if valid_hash { hash.as_ref() } else { &[0; 32] })?;
        }
        link.get_mut().flush()?;
        drop(link);
        f.wait_for(FileState::Failed);
        assert_eq!(fs::read(&dest)?, data);
        assert_eq!(fs::read_dir(f.dir.path())?.count(), 2);
    }
    Ok(())
}

#[test]
fn cancelled_or_revoked_upload_never_commits() -> Result<()> {
    let f = Fixture::new()?;
    let (mut link, id) = f.upload("拒收.txt", 0)?;
    f.server.cancel_file(&f.first, id)?;
    assert!(read(&mut link)?["error"].is_string());
    let (mut link, id) = f.upload("撤销.txt", 1)?;
    let dest = f.dir.path().join("撤销.txt");
    f.server.accept_file(&f.first, id, dest.clone())?;
    assert_eq!(read(&mut link)?["ready"], true);
    f.server.forget_device(&f.first)?;
    link.get_mut().write_all(b"x")?;
    link.get_mut()
        .write_all(digest::digest(&digest::SHA256, b"x").as_ref())?;
    link.get_mut().flush()?;
    assert!(read(&mut link).is_err());
    assert!(!dest.exists());
    assert_eq!(fs::read_dir(f.dir.path())?.count(), 1);
    Ok(())
}

#[test]
fn download_is_single_use_and_only_by_intended_device() -> Result<()> {
    let f = Fixture::new()?;
    let src = f.dir.path().join("private-source.txt");
    let data = vec![0x56; 262148];
    fs::write(&src, &data)?;
    f.server
        .send_file(&f.first, "草图.png", File::open(&src)?)?;
    let sync = f.request("one", json!({"action":"sync"}))?;
    assert!(!sync.to_string().contains("private-source"));
    let request = json!({"action":"download","id":sync["items"][0]["id"]});
    assert!(f.request("two", request.clone())?["error"].is_string());
    let mut link = f.open("one", request.clone())?;
    assert_eq!(read(&mut link)?["size"], data.len());
    let mut received = vec![0; data.len()];
    link.read_exact(&mut received)?;
    assert_eq!(received, data);
    let mut checksum = [0; 32];
    link.read_exact(&mut checksum)?;
    assert_eq!(
        digest::digest(&digest::SHA256, &received).as_ref(),
        checksum
    );
    link.get_mut().write_all(&[1])?;
    link.get_mut().flush()?;
    f.wait_for(FileState::Saved);
    assert!(f.request("one", request)?["error"].is_string());
    f.server
        .send_file(&f.first, "草图.png", File::open(&src)?)?;
    let id = f.server.messages(&f.first).last().unwrap().id;
    fs::write(&src, b"changed")?;
    assert!(f.request("one", json!({"action":"download","id":id}))?["error"].is_string());
    f.wait_for(FileState::Failed);
    Ok(())
}

#[test]
fn unsafe_names_limits_and_history_eviction() -> Result<()> {
    for bad in [
        "",
        ".",
        "..",
        "../a",
        "a\\b",
        "C:x",
        "aux.csv",
        "COM¹.log",
        "尾空格 ",
        "x\u{202e}txt.exe",
        "x\n",
    ] {
        assert!(!valid_name(bad));
    }
    assert!(valid_name("报告 (2).pdf"));
    assert!(Message::new(true, "x", Some(MAX_FILE + 1)).is_err());
    assert!(Message::new(false, " ", None).is_err());
    let mut chat = Conversation::default();
    let since = Instant::now() - Duration::from_secs(601);
    chat.push(
        Message::new(false, "test", Some(0))?,
        Some(Offer::Outgoing(
            SelectedFile {
                file: tempfile::tempfile()?,
                modified: None,
            },
            since,
        )),
    )?;
    for _ in 0..HISTORY + 2 {
        chat.push(Message::new(true, "hi", None)?, None)?;
    }
    assert_eq!(chat.entries.len(), HISTORY);
    assert_eq!(chat.entries[0].message.file, Some(FileState::Waiting));
    chat.expire_offers();
    assert_eq!(chat.entries[0].message.file, Some(FileState::Expired));
    assert!(chat.entries[0].offer.is_none());
    Ok(())
}
