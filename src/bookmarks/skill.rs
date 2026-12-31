use std::{
    fs,
    path::{Path, PathBuf},
};

const NAME: &str = "qingye-bookmarks";
const FILES: [(&str, &[u8]); 3] = [
    (
        "SKILL.md",
        include_bytes!("../../skills/qingye-bookmarks/SKILL.md"),
    ),
    (
        "scripts/search.ps1",
        include_bytes!("../../skills/qingye-bookmarks/scripts/search.ps1"),
    ),
    (
        "agents/openai.yaml",
        include_bytes!("../../skills/qingye-bookmarks/agents/openai.yaml"),
    ),
];

#[derive(Clone, Copy)]
pub(crate) enum Host {
    Codex,
    Claude,
}

impl Host {
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
        }
    }
    pub fn install(self) -> Result<&'static str, &'static str> {
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or("找不到用户目录")?;
        let base = match self {
            Self::Codex => std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".codex")),
            Self::Claude => home.join(".claude"),
        };
        install_at(&base.join("skills"))
    }
}

fn install_at(root: &Path) -> Result<&'static str, &'static str> {
    const FAILED: &str = "无法写入技能目录，请检查权限和磁盘空间";
    let target = root.join(NAME);
    if target.try_exists().map_err(|_| FAILED)? {
        if FILES.iter().all(|(file, expected)| {
            fs::read(target.join(file)).is_ok_and(|actual| actual == *expected)
        }) {
            return Ok("已安装此版本");
        }
        return Err("同名技能内容不同，已保留原文件");
    }
    fs::create_dir_all(root).map_err(|_| FAILED)?;
    // 先写好整个技能，再让宿主发现它。书签数据始终留在青野的加密库。
    let stage = tempfile::tempdir_in(root).map_err(|_| FAILED)?;
    for (path, data) in FILES {
        let file = stage.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).map_err(|_| FAILED)?;
        fs::write(file, data).map_err(|_| FAILED)?;
    }
    fs::rename(stage.path(), target).map_err(|_| FAILED)?;
    Ok("安装成功，可在新会话中使用")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_skill_installs_once_and_preserves_customizations() {
        let dir = tempfile::tempdir().unwrap();
        assert!(install_at(dir.path()).is_ok());
        assert!(install_at(dir.path()).is_ok());
        let target = dir.path().join(NAME);
        assert!(target.join("scripts/search.ps1").is_file());
        assert!(target.join("agents/openai.yaml").is_file());
        let entry = target.join("SKILL.md");
        fs::write(&entry, "custom").unwrap();
        assert!(install_at(dir.path()).is_err());
        assert_eq!(fs::read_to_string(entry).unwrap(), "custom");
    }
}
