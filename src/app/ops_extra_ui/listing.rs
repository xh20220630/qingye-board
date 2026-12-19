#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub name: String,
    pub mode: String,
    pub size: u64,
    pub modified: String,
}

impl Entry {
    pub fn dir(&self) -> bool {
        self.mode.starts_with('d')
    }
    pub fn link(&self) -> bool {
        self.mode.starts_with('l')
    }
    pub fn bytes(&self) -> String {
        if self.dir() {
            return "—".into();
        }
        let mut size = self.size as f64;
        for unit in ["B", "KB", "MB", "GB", "TB"] {
            if size < 1024. || unit == "TB" {
                return if unit == "B" {
                    format!("{} B", self.size)
                } else {
                    format!("{size:.1} {unit}")
                };
            }
            size /= 1024.;
        }
        unreachable!()
    }
}

pub(super) fn join(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

pub(super) fn parent(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .map(|(p, _)| p)
        .filter(|p| !p.is_empty())
        .unwrap_or("/")
        .to_owned()
}

pub(super) fn safe(path: &str) -> bool {
    !path.is_empty()
        && path.trim() == path
        && !path.starts_with('-')
        && !path.contains(['\\', '"', '*', '?', '[', ']', '{', '}'])
        && !path.chars().any(char::is_control)
}

fn entry(line: &str) -> Option<Entry> {
    let mut rest = line;
    let mut word = || {
        let (value, tail) = rest.trim_start().split_once(char::is_whitespace)?;
        rest = tail;
        Some(value)
    };
    let mode = word()?;
    if mode.len() < 10 || !mode.starts_with(['d', '-', 'l', 'c', 'p', 's', 'b']) {
        return None;
    }
    word()?;
    word()?;
    word()?;
    let size = word()?.parse().ok()?;
    let modified = format!("{} {} {}", word()?, word()?, word()?);
    let name = if mode.starts_with('l') {
        rest.split_once(" -> ").map_or(rest, |p| p.0)
    } else {
        rest
    };
    if name.is_empty() || name.contains('/') {
        return None;
    }
    Some(Entry {
        name: name.into(),
        mode: mode.into(),
        size,
        modified,
    })
}

pub(super) fn parse(text: &str) -> Result<(String, Vec<Entry>), String> {
    let mut lines = text.lines();
    let path = lines
        .find_map(|line| line.strip_prefix("Remote working directory: "))
        .filter(|p| p.starts_with('/') && safe(p))
        .ok_or("无法识别远程目录路径")?;
    let mut entries = Vec::new();
    for line in lines {
        if line.is_empty() || line.starts_with("sftp>") || line.starts_with("total ") {
            continue;
        }
        let item = entry(line).ok_or("目录格式无法识别或列表被截断，请检查 SFTP 输出")?;
        if !matches!(item.name.as_str(), "." | "..") {
            entries.push(item)
        }
    }
    entries.sort_by_cached_key(|e| (!e.dir(), e.name.to_lowercase()));
    Ok((path.into(), entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listing_with_spaces_hidden_files_and_links() {
        let (dir, items) = parse(concat!(
            "sftp> pwd\r\nRemote working directory: /srv/my app\r\nsftp> ls -lan\r\n",
            "drwxr-xr-x  2 0 0 4096 Dec  1 09:10 ..\n",
            "-rw-r--r--  1 10 20 2048 Dec  1  2024 .默认  config\n",
            "drwx------  2 0 0 0 Jan 10 15:40 logs\n",
            "lrwxrwxrwx  1 0 0 7 Jan 10 15:40 current -> /v2"
        ))
        .unwrap();
        assert_eq!(dir, "/srv/my app");
        assert_eq!(items.len(), 3);
        assert!(items[0].dir());
        assert_eq!(items[1].name, ".默认  config");
        assert_eq!(items[1].bytes(), "2.0 KB");
        assert!(items[2].link());
        assert_eq!(items[2].name, "current");
    }
    #[test]
    fn windows_openssh_numeric_listing() {
        let (_, entries) = parse(concat!(
            "Remote working directory: /C:/work\r\n",
            "-rw-******    ? 0        0               6 Dec 20 01:05 中文  text.txt\r\n",
            "drwx******    ? 0        0               0 Dec 20 01:05 my folder\r\n",
        ))
        .unwrap();
        assert_eq!(entries[0].name, "my folder");
        assert_eq!(entries[1].name, "中文  text.txt");
        assert_eq!(entries[1].modified, "Dec 20 01:05");
    }

    #[test]
    fn empty_and_invalid_are_distinct() {
        assert!(
            parse("Remote working directory: /\nsftp> ls -lan\n")
                .unwrap()
                .1
                .is_empty()
        );
        assert!(parse("Remote working directory: /\n… 输出已截断").is_err());
        assert!(parse("Permission denied").is_err());
    }
    #[test]
    fn paths() {
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(parent("/a"), "/");
        assert_eq!(parent("/"), "/");
        assert!(safe("/a b/文件"));
        for name in ["-r", "/a*", "/a\nrm", "/a\\b", "/a ", "/a\""] {
            assert!(!safe(name))
        }
    }
}
