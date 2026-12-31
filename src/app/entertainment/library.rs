use crate::store::PersistentState;
use douyin_brige::{BlockedVideo, Discovery, Rules, SavedSession, Video};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub(super) const LOCAL: &str = "local";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Profile {
    pub id: String,
    pub name: String,
    pub uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SavedSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<super::profiles::Binding>,
    #[serde(default)]
    pub discovery: Discovery,
    pub rules: Rules,
    pub enabled: bool,
    pub history: Vec<BlockedVideo>,
}

impl Profile {
    pub fn new(name: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            uid: String::new(),
            session: None,
            web: None,
            discovery: Discovery::default(),
            rules: Rules::default(),
            enabled: false,
            history: vec![],
        }
    }
    pub fn active_rules(&self) -> Rules {
        if self.enabled {
            self.rules.clone()
        } else {
            Rules::default()
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Library {
    revision: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub search_key: String,
    pub active: usize,
    pub profiles: Vec<Profile>,
}

impl Default for Library {
    fn default() -> Self {
        let local = Profile {
            id: LOCAL.into(),
            uid: LOCAL.into(),
            ..Profile::new("本地清单".into())
        };
        Self {
            revision: 0,
            search_key: String::new(),
            active: 0,
            profiles: vec![local],
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Protected {
    #[serde(with = "crate::secrets")]
    data: String,
}

pub(super) fn root() -> PathBuf {
    PersistentState::store_dir().join("douyin")
}

type Result<T> = std::result::Result<T, &'static str>;
const READ: &str = "无法读取抖音档案，原文件已保留。请检查当前 Windows 账户和目录权限。";
const WRITE: &str = "未能保存抖音档案，请检查磁盘空间和目录权限。";

impl Library {
    pub fn profile(&self) -> &Profile {
        &self.profiles[self.active]
    }

    pub fn load() -> Result<Self> {
        Self::read(&root())
    }

    fn read(dir: &Path) -> Result<Self> {
        let raw = match fs::read(dir.join("library.json")) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(READ),
        };
        // 整份档案均受保护，不能退回到通用凭据解码器支持的旧版明文格式。
        let object: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| READ)?;
        if !object["data"]["dpapi"].is_string() {
            return Err(READ);
        }
        let protected: Protected = serde_json::from_value(object).map_err(|_| READ)?;
        let mut lib: Self = serde_json::from_str(&protected.data).map_err(|_| READ)?;
        if lib.active >= lib.profiles.len()
            || lib.profiles[0].id != LOCAL
            || lib.profiles[0].uid != LOCAL
            || lib.profiles[0].session.is_some()
            || lib.profiles[0].web.is_some()
            || lib.profile().uid.is_empty()
        {
            return Err(READ);
        }
        let mut folders = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        let mut handles = std::collections::HashSet::new();
        for (i, p) in lib.profiles.iter_mut().enumerate() {
            if i > 0
                && (uuid::Uuid::parse_str(&p.id).is_err()
                    || !ids.insert(p.id.clone())
                    || match &p.web {
                        Some(binding) => {
                            !binding.valid()
                                || p.session.is_some()
                                || p.uid != p.id
                                || !folders.insert(binding.folder.clone())
                                || !handles.insert(binding.handle.to_ascii_lowercase())
                        }
                        None => !p.uid.bytes().all(|b| b.is_ascii_digit()),
                    }
                    || p.session
                        .as_ref()
                        .is_some_and(|s| s.uid() != p.uid || p.uid.is_empty()))
            {
                return Err(READ);
            }
            p.history.retain(|r| {
                r.uid == p.uid
                    && r.video.id.parse::<u64>().is_ok()
                    && r.blocked_at
                        .elapsed()
                        .is_ok_and(|d| d.as_secs() < 30 * 86400)
            });
        }
        Ok(lib)
    }

    pub fn save(&mut self) -> Result<()> {
        self.save_in(&root())
    }

    pub fn without_profile(&self, index: usize) -> Result<Self> {
        if index == 0 || index >= self.profiles.len() {
            return Err("无法移除该账号");
        }
        let mut next = self.clone();
        next.profiles.remove(index);
        if next.active == index {
            next.active = 0;
        } else if next.active > index {
            next.active -= 1;
        }
        next.save()?;
        Ok(next)
    }

    fn save_in(&mut self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir).map_err(|_| WRITE)?;
        let lock = fs::File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(dir.join("library.lock"))
            .map_err(|_| WRITE)?;
        lock.try_lock()
            .map_err(|_| "抖音档案正在保存，请稍后重试")?;
        let previous = Self::read(dir)?;
        if previous.revision != self.revision {
            return Err("另一窗口修改了抖音档案，请重新加载后操作");
        }
        self.revision += 1;
        let data = Protected {
            data: serde_json::to_string(self).map_err(|_| WRITE)?,
        };
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| WRITE)?;
        serde_json::to_writer(&mut temp, &data).map_err(|_| WRITE)?;
        temp.flush()
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE)?;
        temp.persist(dir.join("library.json")).map_err(|_| WRITE)?;
        Ok(())
    }
}

pub(super) fn words(text: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    text.split([',', '，', '、', ';', '；', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && seen.insert(s.to_lowercase()))
        .map(str::to_owned)
        .collect()
}

pub(super) fn manual_video(text: &str) -> Option<Video> {
    let mut parts = text.trim().splitn(2, char::is_whitespace);
    Video::public_link(parts.next()?, parts.next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_library_rejects_stale_writers_and_untrusted_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        lib.profiles.push(Profile::new("日常号".into()));
        lib.save_in(dir.path()).unwrap();
        let path = dir.path().join("library.json");
        assert!(!fs::read_to_string(&path).unwrap().contains("日常号"));
        assert_eq!(
            Library::read(dir.path()).unwrap().profiles[1].name,
            "日常号"
        );
        assert!(Library::default().save_in(dir.path()).is_err());
        fs::write(&path, b"{}").unwrap();
        assert!(lib.save_in(dir.path()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{}");
    }

    #[test]
    fn upgrading_a_profile_preserves_rules_and_discards_the_application_path() {
        let mut library = Library::default();
        let mut profile = Profile::new("旧版账号".into());
        profile.uid = "123".into();
        profile.rules.block = vec!["招生".into()];
        library.profiles.push(profile);
        library.active = 1;
        let mut old = serde_json::to_value(library).unwrap();
        old["executable"] = "old-program.exe".into();
        let upgraded: Library = serde_json::from_value(old).unwrap();
        assert_eq!(upgraded.profile().uid, "123");
        assert_eq!(upgraded.profile().rules.block, ["招生"]);
        assert!(upgraded.profile().session.is_none());
        assert!(
            serde_json::to_value(upgraded)
                .unwrap()
                .get("executable")
                .is_none()
        );
    }

    #[test]
    fn encrypted_session_is_bound_to_one_uid_and_removed_with_the_profile() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let mut current = Library::default();
        let mut profile = Profile::new("日常".into());
        profile.uid = "42".into();
        profile.session = Some(
            serde_json::from_value(serde_json::json!({
                "uid":"42",
                "cookies":[{"raw_cookie":"sessionid=sample-value; Secure; HttpOnly; Path=/",
                    "domain":{"Suffix":"douyin.com"},"path":["/",true],"expires":"SessionEnd"}]
            }))
            .unwrap(),
        );
        current.profiles.push(profile);
        current.search_key = "test-search-key".into();
        current.save_in(dir).unwrap();
        let data = fs::read_to_string(dir.join("library.json")).unwrap();
        assert!(!data.contains("sample-value"));
        assert!(!data.contains("test-search-key"));
        let mut stale = Library::read(dir).unwrap();
        assert_eq!(stale.search_key, "test-search-key");
        assert_eq!(stale.profiles[1].session.as_ref().unwrap().uid(), "42");
        current.profiles.pop();
        current.save_in(dir).unwrap();
        assert!(stale.save_in(dir).is_err());
        assert_eq!(Library::read(dir).unwrap().profiles.len(), 1);
    }

    #[test]
    fn original_links_are_sanitized_and_search_phrases_are_preserved() {
        let v = manual_video("https://www.douyin.com/video/123?token=hidden  AI 实测").unwrap();
        assert_eq!(v.url(), "https://www.douyin.com/video/123");
        assert_eq!(v.title, "AI 实测");
        assert!(manual_video("https://www.douyin.com.example.org/video/123").is_none());
        assert_eq!(words("GPT 更新，Claude、gpt 更新"), ["GPT 更新", "Claude"]);
    }
}
