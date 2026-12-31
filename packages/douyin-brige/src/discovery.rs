use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::Video;

const TOPICS: &[&[&str]] = &[
    &[
        "AI资讯",
        "AI",
        "人工智能",
        "大模型",
        "GPT",
        "ChatGPT",
        "Claude",
        "Gemini",
        "DeepSeek",
        "Codex",
        "AI编程",
        "NotebookLM",
        "豆包",
    ],
    &[
        "数码评测",
        "数码",
        "手机评测",
        "影像实测",
        "数码新品",
        "手机",
        "耳机",
        "平板",
        "键盘",
        "摄影",
        "降噪",
    ],
    &[
        "旅行灵感",
        "旅行",
        "旅游",
        "城市漫游",
        "徒步路线",
        "旅行攻略",
        "杭州",
        "成都",
        "云南",
        "骑行",
        "公园",
    ],
];

fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<String>().to_lowercase()
}

pub fn expand_topic(term: &str) -> Vec<String> {
    let key = normalized(term);
    if key.is_empty() {
        return Vec::new();
    }
    if let Some(topic) = TOPICS.iter().find(|group| {
        group.iter().any(|v| {
            let tag = normalized(v);
            tag == key || (tag.len() >= 3 && key.contains(&tag))
        })
    }) {
        return topic
            .iter()
            .filter(|v| normalized(v) != key)
            .map(|v| (*v).to_owned())
            .collect();
    }
    ["入门", "实测", "教程", "最新进展"]
        .into_iter()
        .map(|suffix| format!("{} {suffix}", term.trim()))
        .collect()
}

impl Video {
    /// 公开索引仅提供候选链接，始终由作品编号构造打开地址。
    pub fn public_link(raw: &str, title: &str) -> Option<Self> {
        let url = Url::parse(raw).ok()?;
        if url.scheme() != "https"
            || !matches!(url.host_str(), Some("www.douyin.com" | "douyin.com"))
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let id = url.path().trim_end_matches('/').strip_prefix("/video/")?;
        if !id.bytes().all(|b| b.is_ascii_digit())
            || id.starts_with('0')
            || id.parse::<u64>().is_err()
        {
            return None;
        }
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let title: String = title
            .trim_end_matches(" - 抖音")
            .trim()
            .chars()
            .take(240)
            .collect();
        let lower = normalized(&title);
        let keywords = TOPICS
            .iter()
            .flat_map(|topic| topic.iter())
            .filter(|t| lower.contains(&normalized(t)))
            .map(|t| (*t).to_owned())
            .collect();
        Some(Self {
            id: id.into(),
            title,
            keywords,
            author: String::new(),
            published_at: None,
            likes: None,
        })
    }
}

fn featured() -> &'static [Video] {
    static ITEMS: OnceLock<Vec<Video>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        include_str!("featured.tsv")
            .lines()
            .map(|line| {
                let mut cols = line.split('\t');
                Video {
                    id: cols.next().unwrap().into(),
                    title: cols.next().unwrap().into(),
                    keywords: cols
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect(),
                    author: String::new(),
                    published_at: None,
                    likes: None,
                }
            })
            .collect()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preference {
    More,
    Less,
}

#[derive(Clone, Serialize, Deserialize)]
struct Feedback {
    id: String,
    terms: Vec<String>,
    preference: Preference,
}

/// 每个本地档案独享。默认只从显式反馈推断喜好，点击过的链接只降低重复率。
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Discovery {
    imports: Vec<Video>,
    feedback: Vec<Feedback>,
    opened: Vec<String>,
}

impl Discovery {
    pub fn featured_count() -> usize {
        featured().len()
    }

    pub fn import(&mut self, video: &Video) -> &Video {
        let entry = if video.title.is_empty() {
            self.imports
                .iter()
                .chain(featured())
                .find(|v| v.id == video.id && !v.title.is_empty())
                .unwrap_or(video)
        } else {
            video
        }
        .clone();
        self.imports.retain(|v| v.id != video.id);
        self.imports.insert(0, entry);
        self.imports.truncate(500);
        &self.imports[0]
    }

    pub fn import_count(&self) -> usize {
        self.imports.len()
    }

    pub fn clear_imports(&mut self) {
        self.imports.clear();
    }

    pub fn preference(&self, id: &str) -> Option<Preference> {
        self.feedback
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.preference)
    }

    pub fn toggle(&mut self, video: &Video, preference: Preference) -> bool {
        let reset = self.preference(&video.id) == Some(preference);
        self.feedback.retain(|v| v.id != video.id);
        if !reset {
            self.feedback.insert(
                0,
                Feedback {
                    id: video.id.clone(),
                    terms: video.keywords.clone(),
                    preference,
                },
            );
            self.feedback.truncate(200);
        }
        !reset
    }

    pub fn opened(&mut self, id: &str) {
        self.opened.retain(|item| item != id);
        self.opened.insert(0, id.to_owned());
        self.opened.truncate(100);
    }

    pub fn clear_preferences(&mut self) {
        self.feedback.clear();
        self.opened.clear();
    }

    fn candidates<'a>(&'a self, online: &'a [Video]) -> impl Iterator<Item = &'a Video> {
        let mut seen = HashSet::new();
        self.imports
            .iter()
            .chain(online)
            .chain(featured())
            .filter(move |v| seen.insert(v.id.as_str()))
    }

    pub fn search(&self, terms: &[String], online: &[Video]) -> Vec<Video> {
        let terms: Vec<_> = terms
            .iter()
            .map(|s| normalized(s))
            .filter(|s| !s.is_empty())
            .collect();
        let mut matches: Vec<_> = self
            .candidates(online)
            .filter_map(|v| {
                let title = normalized(&v.title);
                let tags: Vec<_> = v.keywords.iter().map(|k| normalized(k)).collect();
                let score: usize = terms
                    .iter()
                    .map(|term| {
                        if title.contains(term) {
                            2
                        } else if tags.iter().any(|k| k.contains(term)) {
                            1
                        } else {
                            0
                        }
                    })
                    .sum();
                (score > 0).then_some((Reverse(score), v))
            })
            .collect();
        matches.sort_by_key(|(key, _)| *key);
        matches.into_iter().map(|(_, v)| v.clone()).collect()
    }

    pub fn recommend(&self, online: &[Video], round: usize) -> Vec<Video> {
        self.ranked(online, round).take(12).cloned().collect()
    }

    pub fn recommend_more(
        &self,
        online: &[Video],
        round: usize,
        queue: &crate::WatchQueue,
    ) -> Vec<Video> {
        self.ranked(online, round)
            .filter(|video| !queue.has_seen(&video.id))
            .take(12)
            .cloned()
            .collect()
    }

    fn ranked<'a>(&'a self, online: &'a [Video], round: usize) -> impl Iterator<Item = &'a Video> {
        let mut weights = HashMap::<String, i32>::new();
        for feedback in &self.feedback {
            let change = if feedback.preference == Preference::More {
                1
            } else {
                -1
            };
            for term in &feedback.terms {
                *weights.entry(normalized(term)).or_default() += change;
            }
        }
        let mut pool: Vec<_> = self
            .candidates(online)
            .filter(|v| self.preference(&v.id) != Some(Preference::Less))
            .collect();
        let len = pool.len().max(1);
        pool.rotate_left(round.wrapping_mul(11) % len);
        pool.sort_by_cached_key(|v| {
            let score: i32 = v
                .keywords
                .iter()
                .filter_map(|k| weights.get(&normalized(k)))
                .sum();
            (self.opened.contains(&v.id), Reverse(score))
        });
        pool.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_links_are_strict_and_topics_work_without_credentials() {
        let library = Discovery::default();
        assert_eq!(featured().len(), 24);
        assert_eq!(library.candidates(&[]).count(), 24);
        for v in featured() {
            assert_eq!(Video::public_link(&v.url(), &v.title).unwrap().id, v.id);
        }
        for url in [
            "http://www.douyin.com/video/1",
            "https://douyin.com:444/video/12",
            "https://a@douyin.com/video/12",
            "https://douyin.com.evil/video/12",
            "https://douyin.com/shipin/12",
            "https://douyin.com/video/123/4",
            "https://douyin.com/video/0",
        ] {
            assert!(Video::public_link(url, "").is_none());
        }
        assert!(expand_topic("AI 资讯").contains(&"Gemini".to_owned()));
        assert_eq!(library.search(&["AI 资讯".into()], &[]).len(), 8);
        assert!(library.search(&["claude code".into()], &[]).len() >= 2);
        assert!(library.search(&["离线缺少该主题".into()], &[]).is_empty());
    }

    #[test]
    fn feedback_and_opened_items_change_local_ranking_only() {
        let mut library = Discovery::default();
        let a = library.recommend(&[], 0);
        assert_ne!(a, library.recommend(&[], 1));
        let travel = &a[2];
        assert!(library.toggle(travel, Preference::More));
        let next = library.recommend(&[], 0);
        assert_eq!(next[0].id, travel.id);
        library.opened(&travel.id);
        assert_ne!(library.recommend(&[], 0)[0].id, travel.id);
        assert!(library.toggle(travel, Preference::Less));
        assert!(!library.recommend(&[], 0).contains(travel));
        assert!(!library.toggle(travel, Preference::Less));
        library.clear_preferences();
        assert_eq!(library.recommend(&[], 0), a);
        let copy = Video::public_link(&travel.url(), "收藏的路线").unwrap();
        let bare = Video::public_link(&travel.url(), "").unwrap();
        assert_eq!(library.import(&bare), travel);
        library.import(&copy);
        assert_eq!(library.import(&bare), &copy);
        assert_eq!(library.candidates(&[copy.clone()]).count(), 24);
        assert_eq!(library.search(&["收藏的路线".into()], &[]), [copy]);
    }
}
