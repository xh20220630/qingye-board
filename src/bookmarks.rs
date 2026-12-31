pub(crate) mod browser;
pub(crate) mod import;
pub(crate) mod library;
pub(crate) mod reference;
pub(crate) mod skill;
pub(crate) mod web;

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::Path,
};


#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Bookmark {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<import::Origin>,
}

pub(super) fn clean_label(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(512)
        .collect()
}

impl Bookmark {
    pub fn new(title: &str, raw: &str, folder: &str) -> Option<Self> {
        let url = browser::http_url(raw)?;
        let host = url.host_str()?;
        let title = clean_label(title);
        Some(Self {
            title: if title.is_empty() { host.into() } else { title },
            url: url.into(),
            folder: clean_label(folder),
            origin: None,
        })
    }

    pub fn matches(&self, needle: &str) -> bool {
        needle.is_empty()
            || self.origin.as_ref().is_some_and(|origin| {
                origin.browser.to_lowercase().contains(needle)
                    || origin.root().to_lowercase().contains(needle)
                    || origin
                        .folders
                        .iter()
                        .any(|f| f.to_lowercase().contains(needle))
            })
            || [&self.title, &self.url, &self.folder]
                .iter()
                .any(|text| text.to_lowercase().contains(needle))
    }
}

#[derive(Serialize, Deserialize)]
struct ProtectedLibrary {
    #[serde(with = "crate::secrets")]
    entries: String,
}

pub(crate) enum Change {
    Load,
    Add(Vec<Bookmark>),
    Remove(String),
}

pub(crate) struct Snapshot {
    pub entries: Vec<Bookmark>,
    pub changed: usize,
}

pub(crate) fn apply(change: Change) -> Result<Snapshot, &'static str> {
    update(&crate::store::PersistentState::store_dir(), change)
}

fn update(dir: &Path, change: Change) -> Result<Snapshot, &'static str> {
    const READ: &str = "书签库无法读取，请检查权限或恢复备份。原文件已保留";
    const WRITE: &str = "保存书签失败，请检查磁盘空间和目录权限";
    fs::create_dir_all(dir).map_err(|_| WRITE)?;
    let file = dir.join("bookmarks-v1.json");
    // 多个工作台实例写入前都在锁内重读，避免覆盖另一个窗口刚收藏的链接。
    let _guard = if matches!(change, Change::Load) {
        None
    } else {
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("bookmarks.lock"))
            .map_err(|_| WRITE)?;
        lock.try_lock().map_err(|_| "书签库正在写入，请稍后重试")?;
        Some(lock)
    };
    let mut entries: Vec<Bookmark> = match fs::read(file.as_path()) {
        Ok(bytes) => {
            let data: ProtectedLibrary = serde_json::from_slice(&bytes).map_err(|_| READ)?;
            let mut values: Vec<Bookmark> =
                serde_json::from_str(&data.entries).map_err(|_| READ)?;
            for link in &mut values {
                let mut checked =
                    Bookmark::new(&link.title, &link.url, &link.folder).ok_or(READ)?;
                checked.origin = link.origin.take();
                *link = checked;
            }
            import::restore_legacy(dir, &mut values);
            values
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(_) => return Err(READ),
    };
    let old = entries.len();
    match change {
        Change::Load => {}
        Change::Add(mut incoming) => {
            let mut seen: HashSet<_> = entries.iter().map(|b| b.url.clone()).collect();
            incoming.retain(|b| seen.insert(b.url.clone()));
            entries.splice(..0, incoming);
        }
        Change::Remove(url) => entries.retain(|b| b.url != url),
    }
    let changed = entries.len().abs_diff(old);
    if changed != 0 {
        let data = ProtectedLibrary {
            entries: serde_json::to_string(&entries).map_err(|_| WRITE)?,
        };
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| WRITE)?;
        serde_json::to_writer(&mut temp, &data).map_err(|_| WRITE)?;
        temp.flush()
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE)?;
        temp.persist(file).map_err(|_| WRITE)?;
    }
    Ok(Snapshot { entries, changed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_urls_are_accepted() {
        for bad in [
            "javascript:alert(1)",
            "edge://settings",
            "chrome://newtab",
            "data:text/html,x",
            "file:///D:/notes",
            "https://user:secret@host/",
            "http://",
            "https:foo",
            "http://a\nb.com",
            "example.com",
            "ftps://example.com",
        ] {
            assert!(Bookmark::new("", bad, "").is_none(), "{bad}");
        }
        let b = Bookmark::new("\n", "  HTTPS://EXAMPLE.org:443/a?q=1#two  ", "work").unwrap();
        assert_eq!(b.url, "https://example.org/a?q=1#two");
        assert_eq!(b.title, "example.org");
        assert!(b.matches("work"));
    }

    #[test]
    fn import_and_capture_share_a_protected_deduplicated_store() {
        let dir = tempfile::tempdir().unwrap();
        let run = |change| update(dir.path(), change).unwrap();
        assert!(run(Change::Load).entries.is_empty());
        let link = |url| Bookmark::new("站点", url, "工作 / 参考").unwrap();
        let a = link("https://one.example");
        let result = run(Change::Add(vec![
            a.clone(),
            link("https://ONE.example:443/"),
            link("https://one.example/#tools"),
        ]));
        assert_eq!(result.changed, 2);
        assert_eq!(run(Change::Add(vec![a.clone()])).changed, 0);
        assert_eq!(run(Change::Load).entries[0].folder, "工作 / 参考");
        assert!(
            !fs::read_to_string(dir.path().join("bookmarks-v1.json"))
                .unwrap()
                .contains("one.example")
        );
        assert_eq!(run(Change::Remove(a.url)).entries.len(), 1);
    }

    #[test]
    fn old_chrome_imports_restore_their_tree_without_changing_manual_links() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("GXboard");
        let manual = Bookmark::new("手动", "https://manual.example", "").unwrap();
        let old = Bookmark::new(
            "动效",
            "https://motion.example",
            "书签栏 / UI UX 设计 / UX 动效设计",
        )
        .unwrap();
        update(&dir, Change::Add(vec![old, manual])).unwrap();
        let file = dir.join("bookmarks-v1.json");
        let before = fs::read(&file).unwrap();
        let loaded = update(&dir, Change::Load).unwrap();
        let origin = loaded.entries[0].origin.as_ref().unwrap();
        assert_eq!(origin.root(), "谷歌（导入）");
        assert_eq!(origin.folders, ["UI UX 设计", "UX 动效设计"]);
        assert!(loaded.entries[1].origin.is_none());
        assert_eq!(before, fs::read(file).unwrap());
    }

    #[test]
    fn unreadable_file_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("bookmarks-v1.json");
        fs::write(&file, "damaged").unwrap();
        assert!(
            update(
                dir.path(),
                Change::Add(vec![
                    Bookmark::new("", "http://localhost:3000", "").unwrap()
                ])
            )
            .is_err()
        );
        assert_eq!(fs::read(&file).unwrap(), b"damaged");
    }
}
