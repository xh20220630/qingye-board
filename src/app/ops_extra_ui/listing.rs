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

pub(super) fn entries(
    path: &str,
    files: russh_sftp::client::fs::ReadDir,
) -> Result<Vec<Entry>, String> {
    if !path.starts_with('/') || !safe(path) {
        return Err("无法识别远程目录路径".into());
    }
    let mut entries = Vec::new();
    for file in files {
        let name = file.file_name();
        if name.is_empty() || name.contains('/') {
            return Err("远程文件名无效".into());
        }
        entries.push(entry(name, file.metadata()));
    }
    entries.sort_by_cached_key(|e| (!e.dir(), e.name.to_lowercase()));
    Ok(entries)
}

fn entry(name: String, attrs: russh_sftp::protocol::FileAttributes) -> Entry {
    let kind = match attrs.permissions.unwrap_or_default() & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        0o010000 => 'p',
        0o020000 => 'c',
        0o060000 => 'b',
        0o140000 => 's',
        _ => '-',
    };
    let modified = attrs
        .mtime
        .and_then(|t| chrono::DateTime::from_timestamp(t.into(), 0))
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%b %e %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into());
    Entry {
        name,
        mode: format!("{kind}{}", attrs.permissions()),
        size: attrs.len(),
        modified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_metadata() {
        let item = |mode| {
            entry(
                ".默认  config".into(),
                russh_sftp::protocol::FileAttributes {
                    permissions: Some(mode),
                    size: Some(2048),
                    ..Default::default()
                },
            )
        };
        assert!(item(0o040755).dir());
        assert!(item(0o120777).link());
        let file = item(0o100640);
        assert_eq!(file.mode, "-rw-r-----");
        assert_eq!(file.name, ".默认  config");
        assert_eq!(file.bytes(), "2.0 KB");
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
