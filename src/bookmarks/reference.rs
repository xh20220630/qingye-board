use super::{Bookmark, Change, apply};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::LazyLock};
use url::Url;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Reference {
    pub title: String,
    pub url: String,
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl Bookmark {
    fn reference_folder(&self) -> String {
        if let Some(origin) = &self.origin {
            std::iter::once(origin.root())
                .chain(origin.folders.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" / ")
        } else {
            self.folder.clone()
        }
    }

    pub fn reference(&self) -> Reference {
        let url = self
            .url
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_owned();
        Reference {
            title: self.title.chars().take(160).collect(),
            url,
            folder: self.reference_folder().chars().take(160).collect(),
            summary: None,
        }
    }
}

impl Reference {
    pub fn host(&self) -> String {
        Url::parse(&self.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default()
    }

    pub fn preview(&self) -> String {
        let mut text = format!("来源  {}", self.url);
        if !self.folder.is_empty() {
            text.push_str(&format!("\n文件夹  {}", self.folder));
        }
        if let Some(summary) = &self.summary {
            text.push_str(&format!("\n公开网页文字摘录\n{summary}"));
        } else {
            text.push_str("\n仅有书签资料，未读取网页");
        }
        text
    }

    pub fn data(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

pub fn search(entries: &[Bookmark], query: &str, limit: usize) -> Vec<Reference> {
    static DESIGN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?i)(?:^|[^a-z0-9])(?:ui|ux|uiux)(?:[^a-z0-9]|$)|",
            r"设计|交互|界面|灵感|组件库|排版|动效|配色|design|typography|inspiration|",
            r"dribbble|behance|awwwards|mobbin|figma|godly\.website|lapa\.ninja|land-book|siteinspire"
        )).unwrap()
    });
    let lower = query.trim().to_lowercase();
    let mut design = false;
    let mut terms = vec![];
    for term in lower.split_whitespace() {
        match term {
            "ui/ux" | "uiux" | "ux/ui" | "ui" | "ux" | "设计" | "设计灵感" => design = true,
            "*" => {}
            _ => terms.push(term),
        }
    }
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter_map(|b| {
            let path = b.url.split(['?', '#']).next()?;
            if design || !terms.is_empty() {
                let text = format!("{} {} {} {}", b.title, b.folder, b.reference_folder(), path)
                    .to_lowercase();
                if design && !DESIGN.is_match(&text)
                    || terms.iter().any(|term| !text.contains(term))
                {
                    return None;
                }
            }
            seen.insert(path).then(|| b.reference())
        })
        .take(limit)
        .collect()
}

fn inventory(entries: &[Bookmark], input: &str) -> String {
    use std::fmt::Write;
    let total = entries.len();
    let mut text = format!("青野书签共 **{total}** 条。");
    if total == 0 || input == ":count" {
        return text;
    }
    let mut groups = std::collections::BTreeMap::<String, Vec<&Bookmark>>::new();
    for link in entries {
        let folder = link.reference_folder();
        groups.entry(folder).or_default().push(link);
    }
    let escape = |s: &str| {
        let mut out = String::new();
        for ch in s.chars() {
            if matches!(ch, '\\' | '[' | ']' | '*' | '`' | '<' | '>' | '_' | '|') {
                out.push('\\');
            }
            out.push(ch);
        }
        out
    };
    let mut shown = 0;
    for (folder, links) in groups {
        let name = if folder.is_empty() {
            "未分组".into()
        } else {
            escape(&folder)
        };
        if text.len() + name.len() > 21000 {
            text.push_str("\n\n目录较多，仅显示部分结果，可按目录或关键词继续查找。");
            break;
        }
        let _ = write!(text, "\n\n**{name}**（{} 条）", links.len());
        if input == ":folders" {
            continue;
        }
        for link in links {
            let item = link.reference();
            let line = format!("\n- [{}](<{}>)", escape(&item.title), item.url);
            if text.len() + line.len() > 21000 {
                let _ = write!(
                    text,
                    "\n\n已显示 {shown} / {total} 条，可按目录或关键词继续查找。"
                );
                return text;
            }
            text.push_str(&line);
            shown += 1;
        }
    }
    text
}

pub(crate) fn lookup(input: &str, local: bool) -> Result<String, String> {
    let entries = apply(Change::Load).map_err(str::to_string)?.entries;
    if local && matches!(input, "*" | ":count" | ":folders") {
        return Ok(inventory(&entries, input));
    }
    if entries.is_empty() {
        return Ok("青野书签库为空，当前有 0 条书签。".into());
    }
    let mut rows = Vec::new();
    let mut remaining = 4800;
    let matches = search(&entries, input, 33);
    let found = matches.len();
    for link in matches.into_iter().take(32) {
        let row = link.data();
        let len = row.chars().count() + 1;
        if len <= remaining {
            rows.push(row);
            remaining -= len;
        }
    }
    if rows.is_empty() {
        return Ok(if found == 0 {
            "没有匹配的可引用书签，可换关键词。"
        } else {
            "匹配的书签过长，无法在本次结果中显示。"
        }
        .into());
    }
    Ok(format!(
        "青野书签库共 {} 条，本次返回 {} 条{}。仅含收藏信息，未读取网页。\n{}",
        entries.len(),
        rows.len(),
        if found > rows.len() {
            "，结果已截断"
        } else {
            ""
        },
        rows.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bookmark_inventory_limits_display_without_changing_counts() {
        assert_eq!(inventory(&[], "*"), "青野书签共 **0** 条。");
        let links: Vec<_> = (0..1000)
            .map(|i| {
                Bookmark::new(
                    "示例 [test]",
                    &format!("https://example.org/{i}?secret=1"),
                    "素材",
                )
                .unwrap()
            })
            .collect();
        assert_eq!(inventory(&links, ":count"), "青野书签共 **1000** 条。");
        let folders = inventory(&links, ":folders");
        assert!(
            folders.contains("素材")
                && folders.contains("1000 条")
                && !folders.contains("example.org")
        );
        let text = inventory(&links, "*");
        assert!(
            text.contains(r"示例 \[test\]")
                && text.contains("已显示")
                && text.contains("/ 1000 条")
        );
        assert!(!text.contains("secret") && text.len() < 22000);
    }

    #[test]
    fn design_search_limits_results_and_removes_url_parameters() {
        let links = [
            Bookmark::new("Build tools", "https://build.example/", "开发").unwrap(),
            Bookmark::new(
                "首页",
                "https://sample.example/landing?signature=private#state",
                "UI / UX",
            )
            .unwrap(),
            Bookmark::new("重复", "https://sample.example/landing?q=another", "UI").unwrap(),
            Bookmark::new("参考", "https://dribbble.com/shots", "").unwrap(),
            Bookmark::new("面板", "https://app.example/", "书签栏 / 设计").unwrap(),
        ];
        let hits = search(&links, "UI/UX", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].url, "https://sample.example/landing");
        assert!(!hits[0].data().contains("private"));
        assert_eq!(search(&links, "设计", 1).len(), 1);
        assert_eq!(search(&links, "面板 app", 8).len(), 1);
        assert!(search(&links, "private", 8).is_empty());
    }

    #[test]
    fn installed_skill_format_reads_only_matching_encrypted_bookmarks() {
        use std::{os::windows::process::CommandExt, path::Path, process::Command};
        let root = tempfile::tempdir().unwrap();
        let release = root.path().join("GXboard");
        let dev = root.path().join("GXboard-dev");
        super::super::update(
            &dev,
            Change::Add(vec![
                Bookmark::new("开发站", "https://dev.example", "UI").unwrap(),
            ]),
        )
        .unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("skills/qingye-bookmarks/scripts/search.ps1");
        let run = |args: &[&str]| {
            let output = Command::new("pwsh.exe")
                .creation_flags(0x08000000)
                .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
                .arg(&script)
                .args(args)
                .env("LOCALAPPDATA", root.path())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        };
        assert_eq!(run(&["-Design"])["library"], "dev");
        super::super::update(
            &release,
            Change::Add(vec![
                Bookmark::new(
                    "画廊",
                    "https://design.example/a?token=secret#top",
                    "书签栏 / 设计",
                )
                .unwrap(),
                Bookmark::new("代码", "https://build.example/", "工具").unwrap(),
                Bookmark::new("组件库", "https://design.example/b", "设计").unwrap(),
            ]),
        )
        .unwrap();
        let result = run(&["-Design", "-Limit", "1"]);
        assert_eq!(result["library"], "release");
        assert_eq!(result["total"], 2);
        assert_eq!(result["items"][0]["url"], "https://design.example/a");
        assert_eq!(result["items"][0]["title"], "画廊");
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        let result = run(&["-Folder", "设计", "-Query", "组件"]);
        assert_eq!(result["items"][0]["url"], "https://design.example/b");
        assert_eq!(
            run(&["-ListFolders", "-Library", "dev"])["items"][0]["count"],
            1
        );
        std::fs::write(release.join("bookmarks-v1.json"), "bad").unwrap();
        assert_eq!(run(&["-Design"])["status"], "unreadable");
    }
}
