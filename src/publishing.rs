//! Markdown 发布以服务器上的源文件为准。站点、文章路径与版本关联只保存在本机。
use crate::{remote, store::SshProfile};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub site: Option<Site>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    pub url: String,
    pub server: String,
    pub project: String,
    pub posts: String,
    pub service: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub site: Site,
    pub local: String,
    pub path: String,
    pub version: String,
}

impl Settings {
    pub fn linked(&self, id: &str) -> Option<&Link> {
        self.links
            .iter()
            .find(|l| Some(&l.site) == self.site.as_ref() && l.local == id)
    }

    pub fn link(&mut self, site: &Site, id: String, post: &Post) {
        self.links.retain(|l| &l.site != site || l.local != id);
        self.links.push(Link {
            site: site.clone(),
            local: id,
            path: post.path.clone(),
            version: post.version.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Site {
        Site {
            url: "blog.example.com/".into(),
            server: "server-id".into(),
            project: "/srv/qingye_blog/".into(),
            posts: "src/content/posts".into(),
            service: "blog".into(),
        }
    }

    #[test]
    fn publish_site_and_slug_scope() {
        let site = site().validate().unwrap();
        assert_eq!(
            site.article_url("new-post"),
            "https://blog.example.com/posts/new-post/"
        );
        assert_eq!(site.project, "/srv/qingye_blog");
        assert_eq!(new_path("new-post").unwrap(), "new-post.md");
        for invalid in ["..", "a.md", "nested/post", "-x", "--help", "hello?x=2", ""] {
            assert!(new_path(invalid).is_err());
        }
        for url in [
            "file:///tmp",
            "https://user@example.org",
            "https://x/posts/",
            "https://x?q=x",
        ] {
            assert!(
                Site {
                    url: url.into(),
                    ..site.clone()
                }
                .validate()
                .is_err()
            );
        }
        for bad in ["/etc", "../other", "src/../../etc", "./posts", "a\\b"] {
            assert!(
                Site {
                    posts: bad.into(),
                    ..site.clone()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            Site {
                service: "--all".into(),
                ..site
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn publish_patch_preserves_astro_dates_tags_and_extensions() {
        let original = "title: 旧标题\npublished: 2026-10-19\ntags:\n  - Rust\n  - 设计\ntoc: true\nlang: zh\nabbrlink: old-link\npin: 4\ndraft: true\n";
        let new_title = "新标题：换行\n---\ndraft: true";
        let header = patch_header(
            original,
            &[
                ("title", json!(new_title).to_string()),
                ("updated", "2026-12-26".into()),
                ("draft", "false".into()),
            ],
        )
        .unwrap();
        assert!(header.contains(
            "tags:\n  - Rust\n  - 设计\ntoc: true\nlang: zh\nabbrlink: old-link\npin: 4"
        ));
        let info = File {
            path: "demo.md".into(),
            version: "a".into(),
            header,
            body: None,
        }
        .info();
        assert!(info.valid && !info.draft);
        assert_eq!(info.date, "2026-10-19");
        assert_eq!(info.slug, "old-link");
        assert_eq!(info.title, new_title);
        assert!(
            patch_header(
                "title: |\n  多行标题\npublished: 2026-10-19\n",
                &[("title", "new".into())]
            )
            .is_err()
        );
    }

    #[test]
    fn publish_rejects_file_and_public_url_collisions() {
        let posts = [
            Post {
                path: "older/one.md".into(),
                slug: "shared".into(),
                ..Default::default()
            },
            Post {
                path: "two.mdx".into(),
                slug: "other-link".into(),
                ..Default::default()
            },
        ];
        for slug in ["shared", "two", "other-link"] {
            assert!(check_available(&posts, slug).is_err());
        }
        assert!(check_available(&posts, "next").is_ok());
    }

    #[test]
    fn publish_links_are_local_and_site_specific() {
        let target = site().validate().unwrap();
        let mut state = Settings {
            site: Some(target.clone()),
            ..Default::default()
        };
        let post = Post {
            path: "one.md".into(),
            version: "before".into(),
            ..Default::default()
        };
        state.link(&target, "first".into(), &post);
        state.link(
            &target,
            "copy".into(),
            &Post {
                version: "after".into(),
                ..post
            },
        );
        assert_eq!(state.linked("first").unwrap().version, "before");
        assert_eq!(state.linked("copy").unwrap().version, "after");
        state.site.as_mut().unwrap().server = "other".into();
        assert!(state.linked("copy").is_none());
    }
}

pub fn ssh(p: &SshProfile) -> bool {
    p.is_local_config() || matches!(p.kind.as_str(), "ssh" | "")
}

impl Site {
    pub fn validate(mut self) -> Result<Self, String> {
        let raw = self.url.trim();
        let raw = if raw.contains("://") {
            raw.to_owned()
        } else {
            format!("https://{raw}")
        };
        let url = url::Url::parse(&raw).map_err(|_| "请填写博客域名或完整网址")?;
        if !matches!(url.scheme(), "https" | "http")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
        {
            return Err("请填写网站根地址，不含账号、路径或查询参数".into());
        }
        self.url = url.origin().ascii_serialization();
        self.project = self.project.trim().trim_end_matches('/').to_owned();
        self.posts = self.posts.trim().trim_end_matches('/').to_owned();
        self.service = self.service.trim().to_owned();
        if self.server.is_empty() {
            return Err("请选择一台 SSH 服务器".into());
        }
        if !self.project.starts_with('/')
            || self.project.contains(['\n', '\r', '\0'])
            || self.project.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err("请填写服务器上的项目绝对路径，如 /srv/qingye_blog".into());
        }
        if self
            .posts
            .split('/')
            .any(|p| matches!(p, "" | "." | "..") || p.contains(['\\', '\0', '\n', '\r']))
        {
            return Err("文章目录必须是项目内的相对路径".into());
        }
        if !self
            .service
            .starts_with(|c: char| c.is_ascii_alphanumeric())
            || !self
                .service
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        {
            return Err("请检查 Docker Compose 服务名".into());
        }
        Ok(self)
    }

    pub fn article_url(&self, slug: &str) -> String {
        let mut url = url::Url::parse(&self.url).expect("validated site");
        url.path_segments_mut()
            .unwrap()
            .push("posts")
            .extend(slug.split('/'))
            .push("");
        url.to_string()
    }
}

pub fn new_path(slug: &str) -> Result<String, String> {
    let slug = slug.trim();
    if !(1..=96).contains(&slug.len())
        || slug.starts_with('-')
        || slug.ends_with('-')
        || !slug
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return Err("文章路径请使用 1–96 位小写字母、数字和中间短横线".into());
    }
    Ok(format!("{slug}.md"))
}

#[derive(Clone, Debug, Default)]
pub struct Post {
    pub path: String,
    pub version: String,
    pub title: String,
    pub slug: String,
    pub date: String,
    pub draft: bool,
    pub valid: bool,
}

#[derive(Deserialize)]
struct File {
    path: String,
    version: String,
    header: String,
    body: Option<String>,
}

#[derive(Deserialize)]
struct Metadata {
    title: String,
    published: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    abbrlink: String,
}

impl File {
    fn info(&self) -> Post {
        let meta = yaml_serde::from_str::<Metadata>(&self.header).ok();
        let slug = meta
            .as_ref()
            .map(|m| m.abbrlink.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.path.rsplit_once('.').map_or(&self.path, |p| p.0));
        Post {
            path: self.path.clone(),
            version: self.version.clone(),
            slug: slug.into(),
            title: meta
                .as_ref()
                .map_or_else(|| self.path.clone(), |m| m.title.clone()),
            date: meta
                .as_ref()
                .map(|m| m.published.clone())
                .unwrap_or_default(),
            draft: meta.as_ref().is_some_and(|m| m.draft),
            valid: meta.is_some() && !self.version.is_empty(),
        }
    }
}

#[derive(Clone)]
pub enum Job {
    Check,
    List,
    Pull(Post),
    Publish {
        id: String,
        title: String,
        body: String,
        path: String,
        version: String,
        tags: Vec<String>,
        description: String,
    },
    Toggle(Post),
    Delete(Post),
}

pub enum Outcome {
    Checked,
    Listed(Vec<Post>),
    Pulled(Post, String),
    Changed(Post, Option<String>),
    Deleted(String),
}

#[derive(Deserialize)]
struct Reply {
    error: Option<String>,
    posts: Option<Vec<File>>,
    post: Option<File>,
}

fn request(profile: &SshProfile, site: &Site, mut message: Value) -> Result<Reply, String> {
    message["site"] = json!(site);
    let write = matches!(message["op"].as_str(), Some("put" | "delete"));
    let raw = remote::python_request_timeout(
        profile,
        include_str!("remote/publish.py"),
        message,
        &Default::default(),
        if write { 1500 } else { 60 },
    )
    .map_err(|e| {
        if write {
            format!("连接异常，请先刷新远端状态再重试。{e}")
        } else {
            e
        }
    })?;
    let result: Reply = serde_json::from_str(&raw)
        .map_err(|_| "无法读取服务器响应，请检查 SSH、Python 3 和返回大小")?;
    if let Some(error) = result.error {
        return Err(error);
    }
    Ok(result)
}

const CONFLICT: &str = "文章已在服务器上更改，请刷新并拉取最新副本，再合并本地修改";

fn list(profile: &SshProfile, site: &Site) -> Result<Vec<Post>, String> {
    let files = request(profile, site, json!({"op":"list"}))?
        .posts
        .ok_or("未收到文章列表")?;
    Ok(files.iter().map(File::info).collect())
}

fn check_available(posts: &[Post], slug: &str) -> Result<(), String> {
    if posts.iter().any(|post| {
        post.slug == slug
            || post
                .path
                .rsplit_once('.')
                .is_some_and(|(name, _)| name == slug)
    }) {
        return Err("该文章路径已被占用，请更换路径，或从网站文章拉取后更新".into());
    }
    Ok(())
}

fn read(profile: &SshProfile, site: &Site, path: &str, version: &str) -> Result<File, String> {
    let file = request(profile, site, json!({"op":"read","path":path}))?
        .post
        .ok_or("未收到文章")?;
    if file.path != path || file.version != version {
        return Err(CONFLICT.into());
    }
    if !file.info().valid {
        return Err("文章缺少可识别的标题或发布日期".into());
    }
    Ok(file)
}

// 保留原始日期、标签、注释和主题扩展项。遇到多行或别名等无法安全替换的字段就停止。
fn patch_header(original: &str, fields: &[(&str, String)]) -> Result<String, String> {
    let mut header = original.to_string();
    let mut expected: yaml_serde::Mapping =
        yaml_serde::from_str(original).map_err(|_| "文章头部格式无效")?;
    for (key, replacement) in fields {
        let pattern =
            regex::Regex::new(&format!(r"(?m)^{}[ \t]*:[^\n]*", regex::escape(key))).unwrap();
        let line = format!("{key}: {replacement}");
        if let Some(found) = pattern.find(&header) {
            header.replace_range(found.range(), &line);
        } else {
            header = format!("{line}\n{header}");
        }
        expected.insert(
            yaml_serde::Value::String(key.to_string()),
            yaml_serde::from_str(replacement).map_err(|_| "字段格式无效")?,
        );
    }
    if yaml_serde::from_str::<yaml_serde::Mapping>(&header)
        .ok()
        .as_ref()
        != Some(&expected)
    {
        return Err("文章头部包含复杂字段，已停止以保留原始元数据".into());
    }
    Ok(header)
}

fn put(
    profile: &SshProfile,
    site: &Site,
    path: &str,
    version: &str,
    header: String,
    body: &str,
    id: Option<String>,
) -> Result<Outcome, String> {
    let text = format!("---\n{}---\n{body}", header);
    if text.len() > 3 * 1024 * 1024 {
        return Err("文章超过 3 MiB，请压缩图片或使用在线图片".into());
    }
    let file = request(
        profile,
        site,
        json!({"op":"put","path":path,"version":version,"text":text}),
    )?
    .post
    .ok_or("请刷新以确认发布结果")?;
    Ok(Outcome::Changed(file.info(), id))
}

pub fn run(profile: SshProfile, site: Site, job: Job) -> Result<Outcome, String> {
    let site = site.validate()?;
    if !ssh(&profile) || profile.id != site.server {
        return Err("服务器已变动，请重新选择".into());
    }
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    match job {
        Job::Check => {
            request(&profile, &site, json!({"op":"check"}))?;
            Ok(Outcome::Checked)
        }
        Job::List => {
            let mut posts = list(&profile, &site)?;
            posts.sort_by(|a, b| b.date.cmp(&a.date).then(a.path.cmp(&b.path)));
            Ok(Outcome::Listed(posts))
        }
        Job::Pull(post) => {
            let file = read(&profile, &site, &post.path, &post.version)?;
            Ok(Outcome::Pulled(file.info(), file.body.ok_or("未收到正文")?))
        }
        Job::Publish {
            id,
            title,
            body,
            path,
            version,
            tags,
            description,
        } => {
            if title.trim().is_empty() || body.trim().is_empty() {
                return Err("请先填写标题和正文".into());
            }
            let title = json!(title.trim()).to_string();
            let header = if version.is_empty() {
                let slug = path.strip_suffix(".md").ok_or("文件名无效")?;
                new_path(slug)?;
                check_available(&list(&profile, &site)?, slug)?;
                format!(
                    "title: {title}\npublished: {today}\ndescription: {}\ntags: {}\ndraft: false\nlang: zh\nabbrlink: \"{slug}\"\n",
                    json!(description),
                    json!(tags)
                )
            } else {
                let file = read(&profile, &site, &path, &version)?;
                patch_header(
                    &file.header,
                    &[
                        ("title", title),
                        ("updated", today),
                        ("draft", "false".into()),
                    ],
                )?
            };
            put(&profile, &site, &path, &version, header, &body, Some(id))
        }
        Job::Toggle(post) => {
            let file = read(&profile, &site, &post.path, &post.version)?;
            let header = patch_header(&file.header, &[("draft", (!post.draft).to_string())])?;
            put(
                &profile,
                &site,
                &post.path,
                &post.version,
                header,
                &file.body.ok_or("未收到正文")?,
                None,
            )
        }
        Job::Delete(post) => {
            request(
                &profile,
                &site,
                json!({"op":"delete","path":post.path,"version":post.version}),
            )?;
            Ok(Outcome::Deleted(post.path))
        }
    }
}
