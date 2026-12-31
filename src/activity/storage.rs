use super::{
    model::{Session, Status},
    report::Profile,
};
use anyhow::{Context as _, Result, anyhow, ensure};
use qingye_activity_core::learning::BehaviorModel;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub dark: Option<bool>,
    pub reduced_motion: bool,
}

#[derive(Default)]
pub(super) struct History {
    pub sessions: Vec<Arc<Session>>,
    pub unreadable: usize,
    pub profile: Arc<Profile>,
    pub model: BehaviorModel,
}

impl History {
    fn rebuild(&mut self) {
        super::report::sort_history(&mut self.sessions);
        self.profile = Arc::new(Profile::build(&self.sessions));
        self.model = BehaviorModel::train(&self.sessions);
    }

    pub fn insert(&mut self, session: Arc<Session>) {
        self.sessions.retain(|s| s.id != session.id);
        let key = (session.start(), &session.id);
        let at = self.sessions.partition_point(|s| (s.start(), &s.id) > key);
        self.sessions.insert(at, session);
    }

    // 保留可浏览的同序快照，旧索引随后台任务释放，避免主线程析构大量标签和计数。
    pub fn take_rebuild(&mut self) -> impl FnOnce() -> Self + Send + 'static {
        let snapshot = History {
            sessions: self.sessions.clone(),
            unreadable: self.unreadable,
            ..Default::default()
        };
        let mut history = std::mem::replace(self, snapshot);
        move || {
            history.rebuild();
            history
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Vault(pub PathBuf);

fn protected<T: Serialize>(path: &Path, data: &T, replace: bool) -> Result<()> {
    let bytes = serde_json::to_vec(data)?;
    let bytes =
        crate::dpapi::transform(&bytes, true).map_err(|_| anyhow!("当前账户无法加密记录"))?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "本次记录过大，请结束后另开一次"
    );
    let dir = path.parent().context("无效的记录目录")?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    if replace {
        temp.persist(path).map_err(std::io::Error::from)?;
    } else {
        temp.persist_noclobber(path)
            .map_err(std::io::Error::from)
            .context("已有相同编号的记录，未覆盖原文件")?;
    }
    Ok(())
}

fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file() && meta.len() <= MAX_BYTES, "记录文件无效");
    Ok(fs::read(path)?)
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let plain = crate::dpapi::transform(&read_bytes(path)?, false)
        .map_err(|_| anyhow!("当前账户无法解密记录"))?;
    Ok(serde_json::from_slice(&plain)?)
}

impl Vault {
    pub fn local() -> Result<Self> {
        let base = std::env::var_os("LOCALAPPDATA")
            .filter(|p| !p.is_empty())
            .context("无法定位本机用户目录")?;
        let folder = if cfg!(all(debug_assertions, feature = "dev-tools")) {
            "GXboard-dev"
        } else {
            "GXboard"
        };
        Ok(Self(PathBuf::from(base).join(folder).join("activity")))
    }

    pub fn preferences(&self) -> Result<Preferences> {
        let path = self.0.join("settings.dat");
        if path.try_exists()? {
            read(&path)
        } else {
            Ok(Preferences::default())
        }
    }

    pub fn configure(&self, prefs: &Preferences) -> Result<()> {
        protected(&self.0.join("settings.dat"), prefs, true)
    }

    pub fn load(&self) -> Result<History> {
        let mut history = History::default();
        if self.0.try_exists()? {
            for file in fs::read_dir(&self.0)? {
                let path = file?.path();
                if path.extension().and_then(|s| s.to_str()) != Some("qya") {
                    continue;
                }
                match self.load_one(&path) {
                    Ok(session) => history.sessions.push(Arc::new(session)),
                    Err(_) => history.unreadable += 1,
                }
            }
        }
        history.rebuild();
        Ok(history)
    }

    fn load_one(&self, path: &Path) -> Result<Session> {
        let mut session = super::checkpoint::restore(&read_bytes(path)?)?;
        session.validate()?;
        ensure!(
            path.file_stem() == Some(session.id.as_ref()),
            "会话与文件名不匹配"
        );
        // 进程意外退出只恢复到最后一个确认的节点，不把离线时间算进停留。
        if session.status == Status::Recording {
            session.status = Status::Interrupted;
        }
        Ok(session)
    }

    pub fn save(&self, session: &Session) -> Result<()> {
        session.validate()?;
        protected(&self.0.join(format!("{}.qya", session.id)), session, true)
    }

    pub fn import(&self, session: &Session) -> Result<()> {
        session.validate()?;
        ensure!(
            session.status != Status::Recording,
            "请先结束源设备上的记录"
        );
        protected(&self.0.join(format!("{}.qya", session.id)), session, false)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        ensure!(uuid::Uuid::try_parse(id)?.to_string() == id, "会话编号无效");
        let path = self.0.join(format!("{id}.qya"));
        self.load_one(&path)?;
        fs::remove_file(path)?;
        Ok(())
    }
}
