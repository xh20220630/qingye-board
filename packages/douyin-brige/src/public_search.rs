use std::{
    collections::HashMap,
    time::{Duration, SystemTime},
};

use chrono::{DateTime, NaiveDate, Utc};
use reqwest::{Client, Request, StatusCode, header::CONTENT_TYPE, redirect};
use serde::Deserialize;
use serde_json::json;

use crate::{PublishTime, SearchOptions, Sort, Video};

const ENDPOINT: &str = "https://api.tavily.com/search";

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SearchError {
    #[error("请检查 Tavily API Key，或切换到本地搜索")]
    Key,
    #[error("Tavily 搜索额度不足或请求过于频繁，请稍后再试")]
    Quota,
    #[error("无法连接 Tavily，原清单已保留")]
    Network,
    #[error("公开搜索响应异常，原清单已保留")]
    Response,
    #[error("请输入 1 至 8 个关键词，每个词最多 100 个字符")]
    Terms,
    #[error("公开网页没有可靠的点赞数据，请更换排序方式")]
    Sort,
}

/// 独立的公开网页搜索客户端，不共享抖音登录会话或请求头。
pub struct PublicSearch {
    client: Client,
    key: String,
}

impl PublicSearch {
    pub fn new(key: &str) -> Result<Self, SearchError> {
        let key = key.trim();
        if key.is_empty() || key.len() > 512 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(SearchError::Key);
        }
        let client = Client::builder()
            .https_only(true)
            .redirect(redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(18))
            .connect_timeout(Duration::from_secs(6))
            .build()
            .map_err(|_| SearchError::Network)?;
        Ok(Self {
            client,
            key: key.into(),
        })
    }

    fn request(&self, term: &str, published: PublishTime) -> Result<Request, SearchError> {
        let mut payload = json!({
            "query": term, "include_domains": ["douyin.com"],
            "search_depth":"basic", "max_results": 16, "include_answer":false,
            "include_raw_content":false, "include_published_date":true
        });
        if published != PublishTime::Any {
            let start =
                DateTime::<Utc>::from(SystemTime::now()) - chrono::Duration::days(published as i64);
            payload["start_date"] = json!(start.format("%Y-%m-%d").to_string());
            payload["filter_by_published_date"] = json!(true);
        }
        self.client
            .post(ENDPOINT)
            .bearer_auth(&self.key)
            .header(CONTENT_TYPE, "application/json")
            .body(payload.to_string())
            .build()
            .map_err(|_| SearchError::Key)
    }

    /// 每个关键词一次基础查询。中途遇到拒绝或限流就停止，不自动改用其他服务。
    pub async fn search(
        &self,
        terms: &[String],
        options: SearchOptions,
    ) -> Result<Vec<Video>, SearchError> {
        if terms.is_empty()
            || terms.len() > 8
            || terms
                .iter()
                .any(|s| s.trim().is_empty() || s.chars().count() > 100)
        {
            return Err(SearchError::Terms);
        }
        if options.sort == Sort::MostLiked {
            return Err(SearchError::Sort);
        }
        let mut groups = Vec::new();
        for term in terms {
            let request = self.request(term, options.published)?;
            let mut response = self
                .client
                .execute(request)
                .await
                .map_err(|_| SearchError::Network)?;
            match response.status() {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(SearchError::Key),
                StatusCode::TOO_MANY_REQUESTS | StatusCode::PAYMENT_REQUIRED => {
                    return Err(SearchError::Quota);
                }
                status if matches!(status.as_u16(), 432 | 433) => return Err(SearchError::Quota),
                status if !status.is_success() => return Err(SearchError::Response),
                _ => {}
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| SearchError::Network)? {
                if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                    return Err(SearchError::Response);
                }
                bytes.extend_from_slice(&chunk);
            }
            groups.push(parse(&bytes, term)?);
        }
        Ok(merge(groups, options.sort))
    }
}

#[derive(Deserialize)]
struct Results {
    results: Vec<Hit>,
}

#[derive(Deserialize)]
struct Hit {
    url: String,
    title: Option<String>,
    published_date: Option<String>,
}

fn timestamp(s: &str) -> Option<u64> {
    let time = DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_rfc2822(s))
        .map(|date| date.timestamp())
        .ok()
        .or_else(|| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()?
                .and_hms_opt(0, 0, 0)
                .map(|date| date.and_utc().timestamp())
        })?;
    u64::try_from(time).ok()
}

fn parse(bytes: &[u8], term: &str) -> Result<Vec<Video>, SearchError> {
    let data: Results = serde_json::from_slice(bytes).map_err(|_| SearchError::Response)?;
    Ok(data
        .results
        .into_iter()
        .take(20)
        .filter_map(|hit| {
            let mut v = Video::public_link(&hit.url, hit.title.as_deref().unwrap_or_default())?;
            v.published_at = hit.published_date.as_deref().and_then(timestamp);
            if !v.keywords.iter().any(|k| k.eq_ignore_ascii_case(term)) {
                v.keywords.insert(0, term.into());
            }
            Some(v)
        })
        .collect())
}

fn merge(groups: Vec<Vec<Video>>, sort: Sort) -> Vec<Video> {
    let mut index = HashMap::<String, usize>::new();
    let mut videos = Vec::<Video>::new();
    let mut groups: Vec<_> = groups.into_iter().map(Vec::into_iter).collect();
    while groups.iter().any(|g| g.len() > 0) {
        for mut v in groups.iter_mut().filter_map(Iterator::next) {
            if let Some(&i) = index.get(&v.id) {
                let old = &mut videos[i];
                if old.title.is_empty() {
                    old.title = v.title;
                }
                old.published_at = old.published_at.or(v.published_at);
                v.keywords.retain(|k| !old.keywords.contains(k));
                old.keywords.extend(v.keywords);
            } else {
                index.insert(v.id.clone(), videos.len());
                videos.push(v);
            }
        }
    }
    if sort == Sort::Latest {
        videos.sort_by_key(|v| std::cmp::Reverse(v.published_at));
    }
    videos
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{AUTHORIZATION, COOKIE};

    #[test]
    fn search_request_is_scoped_to_provider_and_omits_account_data() {
        let client = PublicSearch::new("fake-search-key").unwrap();
        let req = client.request("AI", PublishTime::Week).unwrap();
        assert_eq!(req.url().as_str(), ENDPOINT);
        assert!(req.headers()[AUTHORIZATION].is_sensitive());
        assert!(!req.headers().contains_key(COOKIE));
        let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
        assert!(!body.contains("fake-search-key"));
        let fields: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(fields["query"], "AI");
        assert_eq!(fields["include_domains"], json!(["douyin.com"]));
        assert!(fields["start_date"].is_string());
        assert_eq!(fields["filter_by_published_date"], true);
        assert!(PublicSearch::new("invalid\nkey").is_err());
    }

    #[test]
    fn handles_mixed_results_and_interleaves_without_tracking_or_invented_likes() {
        let a = br#"{"results":[
            {"url":"https://www.douyin.com/video/1?tracking=abc","title":"First"},
            {"url":"https://www.douyin.com/shipin/2","title":"not a video"},
            {"url":"https://other.test/video/3","title":"other"},
            {"url":"https://douyin.com/video/4","title":"Fourth","published_date":"2026-01-01"}
        ]}"#;
        let b=br#"{"results":[
            {"url":"https://www.douyin.com/video/5","title":"Fifth","published_date":"2026-02-01T00:00:00Z"},
            {"url":"https://douyin.com/video/1"}
        ]}"#;
        let groups = vec![parse(a, "alpha").unwrap(), parse(b, "beta").unwrap()];
        let videos = merge(groups.clone(), Sort::Relevance);
        assert_eq!(
            videos.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
            ["1", "5", "4"]
        );
        assert_eq!(videos[0].url(), "https://www.douyin.com/video/1");
        assert_eq!(videos[0].keywords, ["alpha", "beta"]);
        assert!(videos.iter().all(|v| v.likes.is_none()));
        let latest = merge(groups, Sort::Latest);
        assert_eq!(latest[0].id, "5");
        assert_eq!(latest[2].id, "1");
        assert_eq!(parse(b"{}", "AI"), Err(SearchError::Response));
    }
}
