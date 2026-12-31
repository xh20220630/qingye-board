use super::library::root;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Binding {
    pub handle: String,
    pub folder: String,
}

fn managed(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|u| u.get_version_num() == 4 && u.to_string() == id)
}

fn saved_id(name: &str) -> Option<&str> {
    name.strip_prefix("first-")
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn normal_directory(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

fn accounts() -> PathBuf {
    root().join("webview").join("accounts")
}

fn location(folder: &str) -> Option<PathBuf> {
    let path = if managed(folder) {
        let base = accounts();
        if !normal_directory(&base) || !normal_directory(base.parent()?) {
            return None;
        }
        base.join(folder)
    } else {
        let id = saved_id(folder)?;
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(format!("qingye-webview-check-{id}"))
    };
    (normal_directory(&path) && normal_directory(&path.join("BrowserData"))).then_some(path)
}

pub(super) fn retained() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let local = std::env::var_os("LOCALAPPDATA")?;
    let id =
        fs::read_to_string(PathBuf::from(local).join("GXboard-dev/douyin/webview/retained.id"))
            .ok()?;
    let key = format!("first-{}", id.trim());
    saved_id(&key)?;
    location(&key)?;
    Some(key)
}

impl Binding {
    pub fn valid(&self) -> bool {
        douyin_brige::webview::valid_handle(&self.handle)
            && (managed(&self.folder) || saved_id(&self.folder).is_some())
    }

    pub fn path(&self) -> Result<PathBuf, &'static str> {
        location(&self.folder).ok_or("账号的本机登录档案已不可用，请在多账号管理重新扫码")
    }

    pub fn retained(&self) -> bool {
        saved_id(&self.folder).is_some()
    }

    pub fn clean(&self) {
        if managed(&self.folder) {
            clean(&self.folder);
        }
    }
}

fn clean(id: &str) {
    let base = accounts();
    if !managed(id) || !normal_directory(&base) || !base.parent().is_some_and(normal_directory) {
        return;
    }
    let path = base.join(id);
    if !normal_directory(&path) {
        return;
    }
    // WebView2 释放文件锁可能晚于 Close。只清理由本应用分配的独立账号目录。
    let _ = std::thread::Builder::new()
        .name("douyin-clean".into())
        .spawn(move || {
            for _ in 0..40 {
                if !normal_directory(&path) || fs::remove_dir_all(&path).is_ok() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
}

pub(super) struct Draft {
    pub folder: String,
    pub path: PathBuf,
    committed: bool,
}

impl Draft {
    pub fn prepare(first: bool) -> Result<Self, &'static str> {
        if first {
            let folder = retained().ok_or("未找到之前保留的抖音登录")?;
            let path = location(&folder).ok_or("无法打开之前的抖音登录")?;
            return Ok(Self {
                folder,
                path,
                committed: false,
            });
        }
        let folder = Uuid::new_v4().to_string();
        let base = accounts();
        fs::create_dir_all(&base).map_err(|_| "无法创建账号档案目录")?;
        if !normal_directory(&base) || !base.parent().is_some_and(normal_directory) {
            return Err("账号档案目录无效");
        }
        let path = base.join(&folder);
        fs::create_dir(&path).map_err(|_| "无法创建独立登录档案")?;
        Ok(Self {
            folder,
            path,
            committed: false,
        })
    }

    pub fn commit(&mut self) {
        self.committed = true;
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        if !self.committed && managed(&self.folder) {
            clean(&self.folder);
        }
    }
}
