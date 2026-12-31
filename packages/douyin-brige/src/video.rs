use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use reqwest::{
    Method, Url,
    header::{ORIGIN, REFERER},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::http::{HOME, number};
use crate::{Error, Result, Session};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance = 0,
    MostLiked = 1,
    Latest = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PublishTime {
    #[default]
    Any = 0,
    Day = 1,
    Week = 7,
    HalfYear = 180,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SearchOptions {
    pub sort: Sort,
    pub published: PublishTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub id: String,
    pub title: String,
    pub author: String,
    pub published_at: Option<u64>,
    pub likes: Option<u64>,
    pub keywords: Vec<String>,
}


impl Video {
    /// 只保留作品编号，丢弃平台返回的临时播放地址和分享参数。
    pub fn url(&self) -> String {
        format!("https://www.douyin.com/video/{}", self.id)
    }

    fn parse(item: &Value, keyword: Option<&str>) -> Option<Self> {
        let info = item.get("aweme_info").unwrap_or(item);
        let id = number(&info["aweme_id"]).filter(|&id| id > 0)?;
        Some(Self {
            id: id.to_string(),
            title: info["desc"].as_str().unwrap_or_default().to_owned(),
            author: info["author"]["nickname"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            published_at: number(&info["create_time"]),
            likes: number(&info["statistics"]["digg_count"]),
            keywords: keyword.into_iter().map(str::to_owned).collect(),
        })
    }
}

#[derive(Debug)]
pub struct VideoBatch {
    pub uid: String,
    pub videos: Vec<Video>,
}

#[derive(Debug)]
pub struct SearchPage {
    pub batch: VideoBatch,
    pub next_offset: Option<u64>,
    pub next_search_id: Option<String>,
}

impl Session<'_> {
    /// 返回候选词，选中的词再交给 search_channel。
    pub async fn suggestions(&self, keyword: &str) -> Result<Vec<String>> {
        let keyword = checked_keyword(keyword)?;
        let http = self.http();
        let request = http
            .web(Method::GET, "/aweme/v1/web/search/sug/")
            .header(REFERER, search_referer(keyword, false)?)
            .query(&[
                ("keyword", keyword),
                ("source", "normal_search"),
                ("count", "10"),
            ]);
        let data = http.json(request).await?.data;
        let items = data["sug_list"].as_array().ok_or(Error::InvalidResponse)?;
        let mut terms = Vec::new();
        for item in items {
            let term = item["content"]
                .as_str()
                .or_else(|| item["word"].as_str())
                .or_else(|| item.as_str())
                .ok_or(Error::InvalidResponse)?
                .trim();
            if !term.is_empty() && !terms.iter().any(|seen| seen == term) {
                terms.push(term.to_owned());
            }
        }
        Ok(terms)
    }

    pub async fn search(
        &self,
        keyword: &str,
        options: SearchOptions,
        offset: u64,
    ) -> Result<SearchPage> {
        self.search_with_id(keyword, options, offset, None).await
    }

    /// 继续同一检索时带回前一页的请求编号，避免分页时切换检索上下文。
    pub async fn search_with_id(
        &self,
        keyword: &str,
        options: SearchOptions,
        offset: u64,
        search_id: Option<&str>,
    ) -> Result<SearchPage> {
        let keyword = checked_keyword(keyword)?;
        let http = self.http();
        let mut request = http
            .web(Method::GET, "/aweme/v1/web/search/item/")
            .header(REFERER, search_referer(keyword, true)?)
            .query(&[
                ("search_channel", "aweme_video_web"),
                ("keyword", keyword),
                ("search_source", "normal_search"),
                ("query_correct_type", "1"),
                ("enable_history", "0"),
                ("is_filter_search", "1"),
                ("filter_duration", "0"),
                ("search_range", "0"),
                ("count", "20"),
                ("list_type", "single"),
                ("need_filter_settings", if offset == 0 { "1" } else { "0" }),
            ])
            .query(&[
                ("offset", offset),
                ("sort_type", options.sort as u64),
                ("publish_time", options.published as u64),
            ]);
        if offset != 0
            && let Some(id) = search_id
        {
            request = request.query(&[("search_id", id)]);
        }
        let reply = http.json(request).await?;
        let data = reply.data;
        let items = data["data"].as_array().ok_or(Error::InvalidResponse)?;
        let more = match data.get("has_more") {
            None => false,
            Some(Value::Bool(v)) => *v,
            Some(v) => match number(v) {
                Some(0) => false,
                Some(1) => true,
                _ => return Err(Error::InvalidResponse),
            },
        };
        let next_offset = if more {
            if items.is_empty() {
                return Err(Error::InvalidResponse);
            }
            let next = match data.get("cursor") {
                Some(cursor) => number(cursor),
                None => offset.checked_add(items.len() as u64),
            };
            Some(next.filter(|&n| n > offset).ok_or(Error::InvalidResponse)?)
        } else {
            None
        };
        Ok(SearchPage {
            batch: self.batch(items, Some(keyword))?,
            next_offset,
            next_search_id: next_offset.and(reply.log_id),
        })
    }

    /// 按用户选定的词逐个取首页，任何一组失败即停止后续请求。
    pub async fn search_channel(
        &self,
        keywords: &[&str],
        options: SearchOptions,
    ) -> Result<VideoBatch> {
        if keywords.is_empty() {
            return Err(Error::EmptyKeyword);
        }
        let keywords = keywords
            .iter()
            .map(|word| checked_keyword(word))
            .collect::<Result<Vec<_>>>()?;
        let mut seen = HashSet::new();
        let mut groups = Vec::new();
        for word in keywords {
            if seen.insert(word.to_lowercase()) {
                groups.push(self.search(word, options, 0).await?.batch.videos);
            }
        }
        Ok(VideoBatch {
            uid: self.account().uid.clone(),
            videos: merge(groups, options.sort),
        })
    }

    /// 只代表本次服务返回的推荐批次，不预测其他客户端的播放顺序。
    pub async fn recommendations(&self) -> Result<VideoBatch> {
        let http = self.http();
        let request = http
            .web(Method::POST, "/aweme/v2/web/module/feed/")
            .header(ORIGIN, HOME)
            .header(REFERER, format!("{HOME}/"))
            .query(&[
                ("module_id", "3003101"),
                ("count", "20"),
                ("refresh_index", "1"),
                ("refer_type", "10"),
                ("pull_type", "0"),
                ("use_lite_type", "1"),
                ("pre_item_from", "sati"),
                ("xigua_user", "0"),
            ])
            .form(&[("encoded_pre_item_ids", ""), ("encoded_pre_room_ids", "")]);
        let data = http.json(request).await?.data;
        self.batch(
            data["aweme_list"]
                .as_array()
                .or_else(|| data["data"]["aweme_list"].as_array())
                .ok_or(Error::InvalidResponse)?,
            None,
        )
    }

    fn batch(&self, items: &[Value], keyword: Option<&str>) -> Result<VideoBatch> {
        let mut seen = HashSet::new();
        let videos: Vec<_> = items
            .iter()
            .filter_map(|item| Video::parse(item, keyword))
            .filter(|video| seen.insert(video.id.clone()))
            .collect();
        if videos.is_empty() && !items.is_empty() {
            return Err(Error::InvalidResponse);
        }
        Ok(VideoBatch {
            uid: self.account().uid.clone(),
            videos,
        })
    }
}

fn search_referer(keyword: &str, video: bool) -> Result<String> {
    let mut url = Url::parse(&format!("{HOME}/search")).map_err(|_| Error::Configuration)?;
    url.path_segments_mut()
        .map_err(|_| Error::Configuration)?
        .push(keyword);
    if video {
        url.set_query(Some("type=video"));
    }
    Ok(url.into())
}

fn checked_keyword(word: &str) -> Result<&str> {
    let term = word.trim();
    if term.is_empty() {
        Err(Error::EmptyKeyword)
    } else {
        Ok(term)
    }
}

pub(crate) fn merge(groups: Vec<Vec<Video>>, sort: Sort) -> Vec<Video> {
    // 综合排序按各组原排名交替取条目，同一视频保留所有命中词。
    let mut groups: Vec<_> = groups.into_iter().map(Vec::into_iter).collect();
    let mut positions = HashMap::<String, usize>::new();
    let mut videos = Vec::<Video>::new();
    while groups.iter().any(|group| group.len() > 0) {
        for video in groups.iter_mut().filter_map(Iterator::next) {
            if let Some(&index) = positions.get(&video.id) {
                videos[index].keywords.extend(video.keywords);
            } else {
                positions.insert(video.id.clone(), videos.len());
                videos.push(video);
            }
        }
    }
    match sort {
        Sort::Relevance => {}
        Sort::Latest => videos.sort_by_key(|v| Reverse(v.published_at)),
        Sort::MostLiked => videos.sort_by_key(|v| Reverse(v.likes)),
    }
    videos
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn channel_sort_is_stable_and_missing_values_come_last() {
        let groups = vec![
            vec![
                json!({"aweme_id":1}),
                json!({"aweme_id":2,"create_time":100,"statistics":{"digg_count":40}}),
            ],
            vec![
                json!({"aweme_id":3,"create_time":200,"statistics":{"digg_count":5}}),
                json!({"aweme_id":4,"create_time":100,"statistics":{"digg_count":5}}),
            ],
        ]
        .into_iter()
        .map(|items| {
            items
                .iter()
                .map(|v| Video::parse(v, None).unwrap())
                .collect()
        })
        .collect::<Vec<Vec<_>>>();
        let ids = |sort| {
            merge(groups.clone(), sort)
                .into_iter()
                .map(|v| v.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(Sort::Relevance), ["1", "3", "2", "4"]);
        assert_eq!(ids(Sort::Latest), ["3", "2", "4", "1"]);
        assert_eq!(ids(Sort::MostLiked), ["2", "3", "4", "1"]);
    }
}
