use super::{
    model::{Node, Session, Status},
    storage::{MAX_BYTES, Vault},
    timeline::Timeline,
};
use anyhow::{Context as _, Result, anyhow, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::Write,
};

const MAGIC: &[u8] = b"QYA\x01";
const MIN_COMPACT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Change {
    id: String,
    previous: usize,
    elapsed_ms: u64,
    revised: Option<Node>,
    added: Vec<Node>,
}

impl Change {
    pub fn apply(self, session: &mut Session) -> Result<()> {
        ensure!(
            self.id == session.id
                && self.previous == session.nodes.len()
                && self.elapsed_ms >= session.elapsed_ms,
            "增量与当前记录不符"
        );
        if let Some(node) = self.revised {
            ensure!(
                node.seq > 0 && node.seq <= self.previous && node.activity.action.foreground(),
                "前台节点无效"
            );
            let index = node.seq - 1;
            ensure!(
                session.nodes[index].offset_ms == node.offset_ms
                    && session.nodes[index].activity.action.foreground(),
                "前台节点位置不符"
            );
            session.nodes[index] = node;
        }
        session.nodes.extend(self.added);
        session.elapsed_ms = self.elapsed_ms;
        Ok(())
    }
}

pub(super) struct Cursor {
    len: usize,
    active: Option<usize>,
}

impl Cursor {
    pub fn before(timeline: &Timeline) -> Self {
        Self {
            len: timeline.session.nodes.len(),
            active: timeline.active_node().map(|n| n.seq - 1),
        }
    }

    // 一个采样周期内，可修改的旧节点只有刚才的前台活动。标记和瞬时事件可能排在它之后。
    pub fn changes(self, s: &Session) -> Change {
        Change {
            id: s.id.clone(),
            previous: self.len,
            elapsed_ms: s.elapsed_ms,
            revised: self.active.map(|i| s.nodes[i].clone()),
            added: s.nodes[self.len..].to_vec(),
        }
    }
}

fn seal(value: &impl Serialize) -> Result<Vec<u8>> {
    let encrypted = crate::dpapi::transform(&serde_json::to_vec(value)?, true)
        .map_err(|_| anyhow!("无法保护记录增量"))?;
    ensure!(
        encrypted.len() as u64 + 8 <= MAX_BYTES,
        "单次记录已超过限制"
    );
    let mut bytes = Vec::with_capacity(4 + encrypted.len());
    bytes.extend_from_slice(&(encrypted.len() as u32).to_le_bytes());
    bytes.extend(encrypted);
    Ok(bytes)
}

struct Tail {
    file: File,
    size: u64,
    base: u64,
}

#[derive(Default)]
pub(super) struct Checkpoint(Option<Tail>);

impl Checkpoint {
    pub fn persist(&mut self, vault: &Vault, s: &Session, change: &Change) -> Result<()> {
        if let Some(tail) = self.0.as_mut() {
            let bytes = seal(change)?;
            let end = tail.size + bytes.len() as u64;
            if end <= MAX_BYTES && end - tail.base <= MIN_COMPACT_BYTES.max(tail.base) {
                tail.file.write_all(&bytes)?;
                tail.file.sync_data()?;
                tail.size = end;
                return Ok(());
            }
        }
        s.validate()?;
        let bytes = seal(s)?;
        let size = (bytes.len() + MAGIC.len()) as u64;
        fs::create_dir_all(&vault.0)?;
        let path = vault.0.join(format!("{}.qya", s.id));
        let mut temp = tempfile::NamedTempFile::new_in(&vault.0)?;
        temp.write_all(MAGIC)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        let file = if self.0.take().is_some() {
            temp.persist(path)
        } else {
            temp.persist_noclobber(path)
        }
        .map_err(std::io::Error::from)?;
        self.0 = Some(Tail {
            file,
            size,
            base: size,
        });
        Ok(())
    }
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let plain = crate::dpapi::transform(bytes, false).map_err(|_| anyhow!("无法解密记录"))?;
    Ok(serde_json::from_slice(&plain)?)
}

fn frame<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (len, rest) = data.split_first_chunk::<4>()?;
    let (bytes, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
    *data = rest;
    Some(bytes)
}

pub(super) fn restore(bytes: &[u8]) -> Result<Session> {
    let Some(mut data) = bytes.strip_prefix(MAGIC) else {
        return decode(bytes);
    };
    let mut session: Session = decode(frame(&mut data).context("记录首帧不完整")?)?;
    ensure!(session.status == Status::Recording, "恢复文件的状态无效");
    // 中断可能只写入了最后一帧的一部分。完整帧必须解密成功，失败时保留原文件待处理。
    while let Some(bytes) = frame(&mut data) {
        decode::<Change>(bytes)?.apply(&mut session)?;
    }
    Ok(session)
}
