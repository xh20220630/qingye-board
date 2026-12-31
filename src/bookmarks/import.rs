use super::{Bookmark, clean_label};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub(crate) struct Browser {
    pub name: &'static str,
    root: PathBuf,
}

#[derive(Clone)]
pub(crate) struct Profile {
    pub browser: &'static str,
    pub name: String,
    pub account: String,
    pub directory: String,
    path: PathBuf,
}

pub(crate) struct Node {
    pub depth: usize,
    pub folder: Option<String>,
    pub leaves: Range<usize>,
    pub expanded: bool,
}

#[derive(Default)]
pub(crate) struct Preview {
    pub nodes: Vec<Node>,
    pub links: Vec<Bookmark>,
    pub skipped: usize,
    pub failed_files: usize,
}

const FILES: [&str; 2] = ["Bookmarks", "AccountBookmarks"];

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Origin {
    pub browser: String,
    pub folders: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub favicon: String,
}

impl Origin {
    pub fn root(&self) -> &'static str {
        match self.browser.as_str() {
            "Google Chrome" => "谷歌（导入）",
            "Microsoft Edge" => "Edge（导入）",
            "Chrome Beta" => "谷歌 Beta（导入）",
            "Edge Beta" => "Edge Beta（导入）",
            "Brave" => "Brave（导入）",
            "Chromium" => "Chromium（导入）",
            _ => "已导入",
        }
    }

    fn new(browser: &str, path: &[String]) -> Self {
        let mut folders = path.to_vec();
        let bar = usize::from(matches!(
            folders.first().map(String::as_str),
            Some("账号书签" | "本机书签")
        ));
        if folders.get(bar).is_some_and(|f| f == "书签栏") {
            folders.remove(bar);
        }
        Self {
            browser: browser.into(),
            folders,
            favicon: String::new(),
        }
    }

    pub fn legacy(folder: &str) -> Option<Self> {
        if folder.is_empty() {
            return None;
        }
        let path = folder.split(" / ").map(String::from).collect::<Vec<_>>();
        matches!(
            path.first()?.as_str(),
            "书签栏" | "其他书签" | "移动设备书签" | "本机书签" | "账号书签"
        )
        .then(|| Self::new("Google Chrome", &path))
    }
}

pub(super) fn restore_legacy(store: &Path, links: &mut [Bookmark]) {
    let mut legacy = Vec::new();
    for link in links {
        if link.origin.is_none()
            && let Some(origin) = Origin::legacy(&link.folder)
        {
            link.origin = Some(origin);
            legacy.push(link);
        }
    }
    if !legacy.is_empty()
        && let Some(base) = store.parent()
    {
        read_icons(&base.join("Google/Chrome/User Data/Default"), legacy);
    }
}

pub(crate) fn valid_icon(bytes: &[u8]) -> bool {
    bytes.len() <= 16 * 1024
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && ::image::ImageReader::with_format(std::io::Cursor::new(bytes), ::image::ImageFormat::Png)
            .into_dimensions()
            .is_ok_and(|(w, h)| (1..=128).contains(&w) && (1..=128).contains(&h))
}

// 只按已选资料里的书签网址查图标，缓存缺失或正在被浏览器占用时仍能导入。
fn read_icons<'a>(profile: &Path, links: impl IntoIterator<Item = &'a mut Bookmark>) {
    let path = profile.join("Favicons");
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return;
    }
    let Ok(db) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return;
    };
    let _ = db.busy_timeout(std::time::Duration::ZERO);
    let Ok(mut query) = db.prepare(
        "SELECT b.image_data FROM icon_mapping m JOIN favicon_bitmaps b ON b.icon_id=m.icon_id
         WHERE m.page_url=?1 AND b.width BETWEEN 1 AND 128 AND length(b.image_data)<=16384
         ORDER BY abs(b.width-32) LIMIT 1",
    ) else {
        return;
    };
    let mut budget = 8 * 1024 * 1024;
    for link in links {
        let Some(origin) = &mut link.origin else {
            continue;
        };
        let mut lookup = |url: &str| query.query_row([url], |r| r.get::<_, Vec<u8>>(0)).ok();
        let bytes = lookup(&link.url).or_else(|| lookup(link.url.split_once('#')?.0));
        if let Some(bytes) = bytes
            && valid_icon(&bytes)
        {
            if bytes.len() > budget {
                break;
            }
            budget -= bytes.len();
            origin.favicon = STANDARD.encode(bytes);
        }
    }
}

pub(crate) fn discover() -> Vec<Browser> {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| discover_at(Path::new(&base)))
        .unwrap_or_default()
}

pub(crate) fn discover_at(base: &Path) -> Vec<Browser> {
    [
        ("Google Chrome", "Google/Chrome/User Data"),
        ("Microsoft Edge", "Microsoft/Edge/User Data"),
        ("Brave", "BraveSoftware/Brave-Browser/User Data"),
        ("Chromium", "Chromium/User Data"),
        ("Chrome Beta", "Google/Chrome Beta/User Data"),
        ("Edge Beta", "Microsoft/Edge Beta/User Data"),
    ]
    .into_iter()
    .filter_map(|(name, path)| {
        let root = base.join(path);
        (root.join("Local State").is_file()
            || root.join("Default").is_dir()
            || profile_dirs(&root).next().is_some())
        .then_some(Browser { name, root })
    })
    .collect()
}

fn profile_dirs(root: &Path) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && name != "Guest Profile"
                && name != "System Profile"
                && FILES.iter().any(|f| entry.path().join(f).is_file())
        })
}

fn read_json(path: &Path) -> Option<Value> {
    const MAX: u64 = 64 * 1024 * 1024;
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
}

fn label(v: &Value, name: &str) -> String {
    clean_label(v[name].as_str().unwrap_or_default())
}

impl Browser {
    pub fn profiles(&self) -> Vec<Profile> {
        let state = read_json(&self.root.join("Local State")).unwrap_or_default();
        let cache = &state["profile"]["info_cache"];
        // 目录来自本地枚举。配置里的键只用于匹配显示名，不作为读取路径。
        let mut profiles: Vec<_> = profile_dirs(&self.root)
            .map(|entry| {
                let directory = entry.file_name().to_string_lossy().into_owned();
                let info = &cache[&directory];
                let name = label(info, "name");
                let account = label(info, "user_name");
                Profile {
                    browser: self.name,
                    name: if name.is_empty() {
                        directory.clone()
                    } else {
                        name
                    },
                    account: if account.is_empty() {
                        label(info, "gaia_name")
                    } else {
                        account
                    },
                    directory,
                    path: entry.path(),
                }
            })
            .collect();
        profiles.sort_by(|a, b| a.directory.cmp(&b.directory));
        profiles
    }
}

impl Profile {
    pub fn label(&self) -> String {
        if self.name == self.directory {
            format!("{} · {}", self.browser, self.name)
        } else {
            format!("{} · {} ({})", self.browser, self.name, self.directory)
        }
    }

    fn preview(&self) -> Result<Preview, &'static str> {
        let mut result = Preview::default();
        let mut readable = false;
        let both = FILES.iter().all(|f| self.path.join(f).is_file());
        for file in FILES {
            let path = self.path.join(file);
            if !path.exists() {
                continue;
            }
            let data = read_json(&path).unwrap_or_default();
            let Some(roots) = data["roots"].as_object() else {
                result.failed_files += 1;
                continue;
            };
            readable = true;
            let prefix = if !both {
                ""
            } else if file == "AccountBookmarks" {
                "账号书签"
            } else {
                "本机书签"
            };
            let mut keys = roots.keys().collect::<Vec<_>>();
            keys.sort_by_key(|k| match k.as_str() {
                "bookmark_bar" => 0,
                "other" => 1,
                "synced" => 2,
                _ => 3,
            });
            for key in keys {
                let root = &roots[key];
                let name = match key.as_str() {
                    "bookmark_bar" => "书签栏".to_owned(),
                    "other" => "其他书签".to_owned(),
                    "synced" => "移动设备书签".to_owned(),
                    _ => label(root, "name"),
                };
                if let Some(children) = root["children"].as_array() {
                    let mut path = Vec::new();
                    if !prefix.is_empty() {
                        path.push(prefix.to_owned());
                    }
                    result.folder(
                        self.browser,
                        &name,
                        children,
                        &mut path,
                        0,
                        key == "bookmark_bar",
                    );
                }
            }
        }
        if !readable {
            return Err("无法读取该资料的书签文件，可能已移动、损坏或超过 64 MB");
        }
        read_icons(&self.path, &mut result.links);
        Ok(result)
    }
}

impl Preview {
    pub fn from_profiles(profiles: &[Profile]) -> Result<Self, &'static str> {
        if let [profile] = profiles {
            return profile.preview();
        }
        let mut result = Self::default();
        let mut readable = false;
        for profile in profiles {
            let Ok(mut part) = profile.preview() else {
                result.failed_files += 1;
                continue;
            };
            readable = true;
            result.skipped += part.skipped;
            result.failed_files += part.failed_files;
            if part.links.is_empty() {
                continue;
            }
            let start = result.links.len();
            result.nodes.push(Node {
                depth: 0,
                folder: Some(profile.label()),
                leaves: start..start + part.links.len(),
                expanded: true,
            });
            for node in &mut part.nodes {
                node.depth += 1;
                node.leaves.start += start;
                node.leaves.end += start;
            }
            result.nodes.append(&mut part.nodes);
            result.links.append(&mut part.links);
        }
        if !readable {
            return Err("所选个人资料的书签均无法读取，请检查文件和访问权限");
        }
        Ok(result)
    }

    fn folder(
        &mut self,
        browser: &str,
        name: &str,
        children: &[Value],
        path: &mut Vec<String>,
        depth: usize,
        expanded: bool,
    ) {
        let name = if name.is_empty() {
            "未命名文件夹"
        } else {
            name
        };
        path.push(name.to_string());
        let label_path = path.join(" / ");
        let index = self.nodes.len();
        let first = self.links.len();
        self.nodes.push(Node {
            depth,
            folder: Some(if depth == 0 {
                label_path.clone()
            } else {
                name.to_string()
            }),
            leaves: first..first,
            expanded,
        });
        for child in children {
            let title = label(child, "name");
            if let Some(sub) = child["children"].as_array() {
                self.folder(browser, &title, sub, path, depth + 1, false);
            } else if let Some(mut bookmark) = child["url"]
                .as_str()
                .and_then(|url| Bookmark::new(&title, url, &label_path))
            {
                bookmark.origin = Some(Origin::new(browser, path));
                let id = self.links.len();
                self.nodes.push(Node {
                    depth: depth + 1,
                    folder: None,
                    leaves: id..id + 1,
                    expanded: false,
                });
                self.links.push(bookmark);
            } else {
                self.skipped += 1;
            }
        }
        path.pop();
        if self.links.len() == first {
            self.nodes.truncate(index);
        } else {
            self.nodes[index].leaves.end = self.links.len();
        }
    }

    pub fn visible(&self, query: &str) -> Vec<usize> {
        let mut collapsed = None;
        let mut result = vec![];
        for (index, node) in self.nodes.iter().enumerate() {
            if query.is_empty() {
                if collapsed.is_some_and(|depth| node.depth > depth) {
                    continue;
                }
                collapsed = (node.folder.is_some() && !node.expanded).then_some(node.depth);
            } else if node.folder.is_some() || !self.links[node.leaves.start].matches(query) {
                continue;
            }
            result.push(index);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keeps_exact_folder_names_and_only_uses_matching_cached_icons() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("Google/Chrome/User Data/Default");
        fs::create_dir_all(&profile).unwrap();
        fs::write(
            profile.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"children":[
            {"name":"UI / UX 设计","children":[{"name":"UX 动效设计","children":[
                {"name":"动画","url":"https://motion.example/play#demo"},
                {"name":"无图","url":"https://other.example/"}
            ]}]}
        ]}}}"#,
        )
        .unwrap();
        let db = Connection::open(profile.join("Favicons")).unwrap();
        db.execute_batch(
            "CREATE TABLE icon_mapping(page_url TEXT,icon_id INTEGER);
            CREATE TABLE favicon_bitmaps(icon_id INTEGER,width INTEGER,image_data BLOB);
            INSERT INTO icon_mapping VALUES ('https://motion.example/play',1);",
        )
        .unwrap();
        let png = include_bytes!("../../assets/bookmarks/chromium.png");
        db.execute(
            "INSERT INTO favicon_bitmaps VALUES(1,64,?1)",
            [png.as_slice()],
        )
        .unwrap();
        let preview = discover_at(dir.path())[0].profiles()[0].preview().unwrap();
        let origin = preview.links[0].origin.as_ref().unwrap();
        assert_eq!(origin.root(), "谷歌（导入）");
        assert_eq!(origin.folders, ["UI / UX 设计", "UX 动效设计"]);
        assert_eq!(origin.favicon, STANDARD.encode(png));
        assert!(preview.links[1].origin.as_ref().unwrap().favicon.is_empty());
        let store = dir.path().join("store");
        super::super::update(&store, super::super::Change::Add(preview.links.clone())).unwrap();
        let saved = super::super::update(&store, super::super::Change::Load).unwrap();
        assert!(saved.entries == preview.links);
    }

    #[test]
    fn discover_select_profile_and_choose_only_one_subfolder() {
        let tmp = tempfile::tempdir().unwrap();
        let chrome = tmp.path().join("Google/Chrome/User Data");
        let edge = tmp.path().join("Microsoft/Edge/User Data");
        for dir in [
            chrome.join("Default"),
            chrome.join("Profile 1"),
            edge.join("Default"),
            chrome.join("Guest Profile"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(chrome.join("Local State"),r#"{"profile":{"info_cache":{"Profile 1":{"name":"工作","user_name":"work@example.org"},"../Default":{"name":"跳转"}}}}"#).unwrap();
        fs::write(chrome.join("Default/Bookmarks"), "broken").unwrap();
        fs::write(chrome.join("Guest Profile/Bookmarks"), "{}").unwrap();
        let file = chrome.join("Profile 1/Bookmarks");
        let data = r#"{"roots":{"other":{"children":[{"url":"https://other.example"}]},"bookmark_bar":{"children":[{"name":"首页","url":"https://front.example"},{"name":"参考","children":[{"url":"https://docs.example","name":"文档"},{"url":"chrome://newtab"},{"url":"javascript:alert(1)"}]}]}}}"#;
        fs::write(&file, data).unwrap();
        let sources = discover_at(tmp.path());
        assert_eq!(sources.len(), 2);
        assert!(sources[1].profiles().is_empty());
        let profiles = sources[0].profiles();
        assert_eq!(profiles.len(), 2);
        assert!(profiles[0].preview().is_err());
        assert_eq!(profiles[1].name, "工作");
        assert_eq!(profiles[1].account, "work@example.org");
        let preview = profiles[1].preview().unwrap();
        assert_eq!(preview.skipped, 2);
        assert_eq!(preview.links.len(), 3);
        assert_eq!(preview.visible(""), vec![0, 1, 2, 4]);
        assert_eq!(preview.visible("文档"), vec![3]);
        let subset = &preview.links[preview.nodes[2].leaves.clone()];
        assert_eq!(subset.len(), 1);
        assert_eq!(subset[0].folder, "书签栏 / 参考");
        assert_eq!(fs::read_to_string(file).unwrap(), data);
    }

    #[test]
    fn multiple_browsers_keep_selection_ranges_independent() {
        let temp = tempfile::tempdir().unwrap();
        for (browser, host) in [
            ("Google/Chrome", "a.example"),
            ("Microsoft/Edge", "b.example"),
        ] {
            let profile = temp.path().join(browser).join("User Data/Default");
            fs::create_dir_all(&profile).unwrap();
            let data = serde_json::json!({"roots":{"bookmark_bar":{"children":[{"url":format!("https://{host}")}]}}});
            fs::write(profile.join("Bookmarks"), data.to_string()).unwrap();
        }
        let profiles = discover_at(temp.path())
            .into_iter()
            .flat_map(|b| b.profiles())
            .collect::<Vec<_>>();
        let p = Preview::from_profiles(&profiles).unwrap();
        let groups = p
            .nodes
            .iter()
            .filter(|node| node.depth == 0)
            .collect::<Vec<_>>();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].leaves, 0..1);
        assert_eq!(groups[1].leaves, 1..2);
        assert_eq!(p.links[groups[1].leaves.start].url, "https://b.example/");
        assert_eq!(p.links[0].folder, "书签栏");
        assert!(groups[1].folder.as_ref().unwrap().contains("Edge"));
    }

    #[test]
    fn profile_without_metadata_and_separate_account_file() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("Microsoft/Edge/User Data/Profile 2");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("Bookmarks"), "bad").unwrap();
        fs::write(
            p.join("AccountBookmarks"),
            r#"{"roots":{"bookmark_bar":{"children":[{"url":"https://example.org"}]}}}"#,
        )
        .unwrap();
        let profile = discover_at(tmp.path())[0].profiles().remove(0);
        assert_eq!(profile.name, "Profile 2");
        let preview = profile.preview().unwrap();
        assert_eq!(preview.failed_files, 1);
        assert_eq!(preview.links[0].folder, "账号书签 / 书签栏");
    }
}
