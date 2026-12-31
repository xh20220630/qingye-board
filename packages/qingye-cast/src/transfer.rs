use super::*;
#[cfg(test)]
mod tests;
use std::{
    collections::VecDeque,
    fs::File,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_TEXT: usize = 8192;
const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
const HISTORY: usize = 40;
pub(super) const HEADER_LIMIT: u64 = (MAX_TEXT * 6 + 2048) as u64;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct DeviceId(pub(super) String);

impl DeviceId {
    pub fn code(&self) -> String {
        hash(self.0.as_bytes())[..6].to_uppercase()
    }
}

#[derive(Clone, PartialEq)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub online: bool,
    pub pending: bool,
    pub latest_incoming: Option<u64>,
    pub revision: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileState {
    Waiting,
    Moving(u64),
    Saved,
    Cancelled,
    Failed,
    Expired,
}

#[derive(Clone)]
pub struct Message {
    pub id: u64,
    pub from_phone: bool,
    pub body: Arc<str>,
    pub size: u64,
    pub file: Option<FileState>,
}

impl Message {
    fn new(from_phone: bool, body: &str, size: Option<u64>) -> Result<Self> {
        if let Some(size) = size {
            ensure!(size <= MAX_FILE, "单个文件不能超过 2 GB");
            ensure!(valid_name(body), "文件名不支持，请重命名后再试");
        } else {
            ensure!(!body.trim().is_empty(), "请输入文字");
            ensure!(body.len() <= MAX_TEXT, "文字过长，请分段发送（最多 8 KB）");
        }
        Ok(Self {
            id: u64::from_le_bytes(random()?) & i64::MAX as u64,
            from_phone,
            body: body.into(),
            size: size.unwrap_or(0),
            file: size.map(|_| FileState::Waiting),
        })
    }

    fn wire(&self) -> Value {
        let mut item = json!({"id":self.id, "phone":self.from_phone, "body":&*self.body});
        if let Some(state) = self.file {
            item["size"] = json!(self.size);
            item["state"] = json!(match state {
                FileState::Waiting => "waiting",
                FileState::Moving(_) => "moving",
                FileState::Saved => "saved",
                FileState::Cancelled => "cancelled",
                FileState::Failed => "failed",
                FileState::Expired => "expired",
            });
        }
        item
    }

    fn active(&self) -> bool {
        matches!(self.file, Some(FileState::Waiting | FileState::Moving(_)))
    }
}

fn valid_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    !stem.is_empty()
        && name.encode_utf16().count() <= 240
        && !name.ends_with([' ', '.'])
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                || r#"<>:"/\|?*"#.contains(c)
        })
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["LPT", "COM"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
        })
}

enum Offer {
    Incoming(Sender<PathBuf>),
    Outgoing(SelectedFile, Instant),
}

struct SelectedFile {
    file: File,
    modified: Option<SystemTime>,
}

impl SelectedFile {
    fn unchanged(&self, size: u64) -> bool {
        self.file
            .metadata()
            .is_ok_and(|meta| meta.len() == size && meta.modified().ok() == self.modified)
    }
}

struct Entry {
    message: Message,
    offer: Option<Offer>,
}

pub(super) struct Conversation {
    entries: VecDeque<Entry>,
    seen: Option<Instant>,
    revision: u64,
}

impl Default for Conversation {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            seen: None,
            revision: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros() as u64,
        }
    }
}

impl Conversation {
    fn push(&mut self, message: Message, offer: Option<Offer>) -> Result<()> {
        if message.active() {
            ensure!(
                !self
                    .entries
                    .iter()
                    .any(|e| e.message.active() && e.message.from_phone == message.from_phone),
                "请先完成或取消上一个文件"
            );
        }
        if self.entries.len() == HISTORY {
            let i = self
                .entries
                .iter()
                .position(|e| !e.message.active())
                .context("会话已满")?;
            self.entries.remove(i);
        }
        self.entries.push_back(Entry { message, offer });
        self.revision += 1;
        Ok(())
    }

    fn active(&mut self, id: u64) -> Result<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|e| e.message.id == id && e.message.active())
            .context("文件已失效或已取消")
    }

    fn change(&mut self, id: u64, state: FileState) -> Result<()> {
        let entry = self.active(id)?;
        entry.offer = None;
        entry.message.file = Some(state);
        self.revision += 1;
        Ok(())
    }

    pub(super) fn expire_offers(&mut self) {
        for entry in &mut self.entries {
            if matches!(&entry.offer, Some(Offer::Outgoing(_, since)) if since.elapsed() >= Duration::from_secs(600))
            {
                entry.offer = None;
                entry.message.file = Some(FileState::Expired);
                self.revision += 1;
            }
        }
    }
}

impl State {
    pub(super) fn devices(&self) -> Vec<Device> {
        let mut devices: Vec<_> = self
            .identity
            .phones
            .iter()
            .map(|(owner, name)| {
                let chat = &self.conversations[owner];
                Device {
                    id: DeviceId(owner.clone()),
                    name: name.clone(),
                    online: chat
                        .seen
                        .is_some_and(|seen| seen.elapsed() < Duration::from_secs(8))
                        || chat
                            .entries
                            .iter()
                            .any(|e| matches!(e.message.file, Some(FileState::Moving(_)))),
                    pending: chat.entries.iter().any(|e| {
                        e.message.from_phone && e.message.file == Some(FileState::Waiting)
                    }),
                    latest_incoming: chat
                        .entries
                        .iter()
                        .rev()
                        .find(|e| e.message.from_phone)
                        .map(|e| e.message.id),
                    revision: chat.revision,
                }
            })
            .collect();
        devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.0.cmp(&b.id.0)));
        devices
    }
}

impl Receiver {
    pub fn messages(&self, device: &DeviceId) -> Vec<Message> {
        self.0
            .chat(&device.0, |c| {
                Ok(c.entries.iter().map(|e| e.message.clone()).collect())
            })
            .unwrap_or_default()
    }

    pub fn send_text(&self, device: &DeviceId, text: &str) -> Result<()> {
        let message = Message::new(false, text, None)?;
        self.0.chat(&device.0, |c| c.push(message, None))
    }

    pub fn send_file(&self, device: &DeviceId, name: &str, file: File) -> Result<()> {
        let meta = file.metadata().context("无法读取所选文件")?;
        ensure!(meta.is_file(), "请选取普通文件");
        let message = Message::new(false, name, Some(meta.len()))?;
        let selected = SelectedFile {
            file,
            modified: meta.modified().ok(),
        };
        self.0.chat(&device.0, |c| {
            c.push(message, Some(Offer::Outgoing(selected, Instant::now())))
        })
    }

    pub fn accept_file(&self, device: &DeviceId, id: u64, path: PathBuf) -> Result<()> {
        self.0.chat(&device.0, |c| {
            let Some(Offer::Incoming(tx)) = &c.active(id)?.offer else {
                anyhow::bail!("接收请求已失效")
            };
            tx.send(path).context("手机已取消发送")?;
            c.change(id, FileState::Moving(0))
        })
    }

    pub fn cancel_file(&self, device: &DeviceId, id: u64) -> Result<()> {
        self.0
            .chat(&device.0, |c| c.change(id, FileState::Cancelled))
    }
}

impl Shared {
    // 分块读写时不持锁，每次更新进度和最终提交都重新检查配对和取消状态。
    fn chat<T>(&self, owner: &str, f: impl FnOnce(&mut Conversation) -> Result<T>) -> Result<T> {
        let mut state = self.state.lock().unwrap();
        ensure!(!self.quit.load(Relaxed), "接收窗口已关闭");
        f(state
            .conversations
            .get_mut(owner)
            .context("配对已失效，请重新扫码")?)
    }

    pub(super) fn transfer(&self, tls: &mut Tls, owner: &str, req: &Value) -> Result<()> {
        let action = req["action"].as_str().unwrap_or_default();
        let result = self.chat(owner, |chat| {
            ensure!(req["v"] == 1, "请更新手机和电脑上的青野设备");
            chat.seen = Some(Instant::now());
            match action {
                "sync" => {
                    let mut response = json!({"v":1, "revision":chat.revision, "device":DeviceId(owner.to_owned()).code()});
                    if req["since"].as_u64() != Some(chat.revision) {
                        response["items"] = Value::Array(chat.entries.iter().map(|e| e.message.wire()).collect());
                    }
                    Ok(Response::Json(response))
                }
                "text" => {
                    let message = Message::new(true, req["text"].as_str().unwrap_or_default(), None)?;
                    chat.push(message, None)?;
                    Ok(Response::Json(json!({"v":1, "ok":true})))
                }
                "upload" => {
                    let size = req["size"].as_u64().context("文件大小无效")?;
                    let message = Message::new(true, req["name"].as_str().unwrap_or_default(), Some(size))?;
                    let (tx, rx) = mpsc::channel();
                    let id = message.id;
                    chat.push(message, Some(Offer::Incoming(tx)))?;
                    Ok(Response::Upload(id, size, rx))
                }
                "download" => {
                    let id = req["id"].as_u64().context("无效的文件请求")?;
                    chat.expire_offers();
                    let entry = chat.active(id)?;
                    ensure!(!entry.message.from_phone, "文件不可下载");
                    let Some(Offer::Outgoing(file, _)) = entry.offer.take() else {
                        anyhow::bail!("文件不可下载")
                    };
                    let size = entry.message.size;
                    chat.change(id, FileState::Moving(0))?;
                    Ok(Response::Download(id, size, file))
                }
                _ => anyhow::bail!("请更新手机和电脑上的青野设备"),
            }
        });
        let (id, result) = match result {
            Ok(Response::Json(value)) => return reply(tls, value),
            Ok(Response::Upload(id, size, rx)) => (id, self.receive_file(tls, owner, id, size, rx)),
            Ok(Response::Download(id, size, file)) => {
                (id, self.write_file(tls, owner, id, size, file))
            }
            Err(e) => return reply(tls, json!({"v":1,"error":e.to_string()})),
        };
        if result.is_err() {
            let _ = self.chat(owner, |c| c.change(id, FileState::Failed));
        }
        result
    }

    fn receive_file(
        &self,
        tls: &mut Tls,
        owner: &str,
        id: u64,
        size: u64,
        rx: mpsc::Receiver<PathBuf>,
    ) -> Result<()> {
        let start = Instant::now();
        let path = loop {
            if start.elapsed() >= Duration::from_secs(120) {
                self.chat(owner, |c| c.change(id, FileState::Expired))?;
                return reply(tls, json!({"v":1,"error":"电脑未确认，已超时"}));
            }
            reply(tls, json!({"v":1,"wait":true}))?;
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(path) => break path,
                Err(RecvTimeoutError::Timeout) if !self.quit.load(Relaxed) => continue,
                _ => return reply(tls, json!({"v":1,"error":"接收已取消"})),
            }
        };
        let dir = path.parent().context("无效的保存位置")?;
        let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir) else {
            self.chat(owner, |c| c.change(id, FileState::Failed))?;
            return reply(
                tls,
                json!({"v":1,"error":"电脑无法写入所选位置，请检查权限和可用空间"}),
            );
        };
        self.chat(owner, |c| c.active(id).map(|_| ()))?;
        tls.sock.set_read_timeout(Some(Duration::from_secs(12)))?;
        reply(tls, json!({"v":1, "ready":true}))?;
        let hash = self.copy_file(owner, id, size, &mut *tls, &mut tmp)?;
        let mut expected = [0; 32];
        tls.read_exact(&mut expected)?;
        if hash.as_ref() != expected {
            drop(tmp);
            self.chat(owner, |c| c.change(id, FileState::Failed))?;
            return reply(tls, json!({"v":1,"error":"文件校验失败，请重新发送"}));
        }
        tmp.as_file().sync_all()?;
        self.chat(owner, |c| {
            c.active(id)?;
            tmp.persist_noclobber(path)?;
            c.change(id, FileState::Saved)
        })?;
        reply(tls, json!({"v":1,"ok":true}))
    }

    fn write_file(
        &self,
        tls: &mut Tls,
        owner: &str,
        id: u64,
        size: u64,
        mut selected: SelectedFile,
    ) -> Result<()> {
        if !selected.unchanged(size) {
            self.chat(owner, |c| c.change(id, FileState::Failed))?;
            return reply(tls, json!({"v":1,"error":"文件已改变，请从电脑重新发送"}));
        }
        tls.sock.set_write_timeout(Some(Duration::from_secs(12)))?;
        tls.sock.set_read_timeout(Some(Duration::from_secs(12)))?;
        reply(tls, json!({"v":1,"size":size}))?;
        let hash = self.copy_file(owner, id, size, &mut selected.file, &mut *tls)?;
        ensure!(selected.unchanged(size), "文件已改变");
        tls.write_all(hash.as_ref())?;
        tls.flush()?;
        let mut ack = [0; 1];
        tls.read_exact(&mut ack)?;
        ensure!(ack == [1], "手机未确认保存");
        self.chat(owner, |c| c.change(id, FileState::Saved))
    }

    fn copy_file(
        &self,
        owner: &str,
        id: u64,
        size: u64,
        mut src: impl Read,
        mut dst: impl Write,
    ) -> Result<digest::Digest> {
        let mut digest = digest::Context::new(&digest::SHA256);
        let mut buf = vec![0; 64 * 1024];
        let mut sent = 0;
        while sent < size {
            let n = (size - sent).min(buf.len() as u64) as usize;
            src.read_exact(&mut buf[..n])?;
            self.chat(owner, |c| c.change(id, FileState::Moving(sent)))?;
            digest.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
            sent += n as u64;
        }
        self.chat(owner, |c| c.change(id, FileState::Moving(sent)))?;
        Ok(digest.finish())
    }
}

enum Response {
    Json(Value),
    Upload(u64, u64, mpsc::Receiver<PathBuf>),
    Download(u64, u64, SelectedFile),
}
