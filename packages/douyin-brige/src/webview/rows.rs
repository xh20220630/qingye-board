use crate::Video;
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    Feed,
    Search,
    Detail,
}

pub struct Item {
    pub title: String,
    pub video: Option<Video>,
    pub derived: bool,
}

pub struct Viewport {
    pub page: Page,
    pub ad: bool,
    pub rows: Vec<Item>,
}

pub(crate) fn page_error(code: Option<i32>) -> Option<&'static str> {
    match code {
        None => Some(super::PENDING),
        Some(502) => Some("官网网关返回 HTTP 502，页面未加载。请稍后重新加载。"),
        Some(401 | 403 | 429) => Some("官网限制访问，请检查页面提示，已停止本次读取。"),
        Some(500..=599) => Some("官网服务暂时不可用，稍后可重新加载。"),
        Some(400..=499) => Some("网页请求未成功，请检查官网提示。"),
        Some(-1) => Some("网页加载中断，请检查网络或重新加载。"),
        _ => None,
    }
}

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    page: Page,
    #[serde(default)]
    ad: bool,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: Option<String>,
    text: String,
    author: Option<String>,
    likes: Option<u64>,
    published: Option<u64>,
    #[serde(default)]
    derived: bool,
}

pub(crate) fn parse(json: &str) -> Result<Viewport> {
    if json.len() > 64 * 1024 {
        return Err("页面返回内容过长");
    }
    let source: Summary =
        serde_json::from_str(json).map_err(|_| "请在抖音推荐、搜索或作品页读取")?;
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for row in source.rows.into_iter().take(16) {
        let title: String = row
            .text
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        let title = title.trim().to_owned();
        let video = if let Some(id) = row.id {
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || !seen.insert(id.clone())
            {
                continue;
            }
            let Some(mut video) =
                Video::public_link(&format!("https://www.douyin.com/video/{id}"), &title)
            else {
                continue;
            };
            if let Some(author) = row.author {
                video.author = author
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(60)
                    .collect();
            }
            video.published_at = row.published;
            video.likes = row.likes;
            Some(video)
        } else {
            if title.is_empty() || !seen.insert(format!("title:{title}")) {
                continue;
            }
            None
        };
        rows.push(Item {
            title,
            video,
            derived: row.derived,
        });
    }
    Ok(Viewport {
        page: source.page,
        ad: source.ad && source.page == Page::Feed && rows.is_empty(),
        rows,
    })
}
