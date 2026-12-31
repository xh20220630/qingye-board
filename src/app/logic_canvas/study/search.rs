use super::Source;
use crate::{app::assistant::redact, net::request_bytes};
use serde_json::{Value, json};
use url::Url;

#[derive(Clone)]
pub(super) struct Material {
    pub source: Source,
    pub excerpt: String,
}

pub(super) fn web_key() -> Option<String> {
    std::env::var("QINGYE_TAVILY_API_KEY")
        .ok()
        .filter(|key| !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic()))
}

pub(super) fn public_term(text: &str) -> Result<&str, String> {
    let term = text.trim();
    if !(1..=64).contains(&term.chars().count())
        || term != redact(term)
        || !term.chars().any(char::is_alphabetic)
        || !term
            .chars()
            .all(|c| c.is_alphanumeric() || " -()+#".contains(c))
        || term
            .split_whitespace()
            .any(|s| s.len() >= 28 && s.is_ascii())
        || term
            .split(|c: char| !c.is_numeric())
            .any(|digits| digits.len() > 6)
    {
        return Err("无法提取安全的公开检索词，请改用简短的知识点名称".into());
    }
    Ok(term)
}

pub(super) fn safe_url(text: &str) -> bool {
    text.len() <= 2048
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>\\\"".contains(c))
        && Url::parse(text).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url
                    .domain()
                    .is_some_and(|host| host.contains('.') && !host.ends_with(".local"))
        })
}

fn get_json(url: &str, key: Option<&str>, payload: &[u8]) -> Result<Value, String> {
    let (method, headers) = match key {
        Some(key) => (
            "POST",
            format!("Authorization: Bearer {key}\nContent-Type: application/json"),
        ),
        None => ("GET", String::new()),
    };
    let response = request_bytes(method, url, &headers, payload, 14, false);
    if response.error.is_some() || response.status != Some(200) {
        return Err(match (key, response.status) {
            (Some(_), Some(401 | 403)) => "资料检索授权失败，请检查 QINGYE_TAVILY_API_KEY",
            (_, Some(429)) => "资料检索请求过多，请稍后重试",
            _ => "暂时无法连接资料源，请检查网络后重试",
        }
        .into());
    }
    serde_json::from_str(&response.body).map_err(|_| "资料源返回格式异常，请稍后重试".into())
}

fn material(item: &Value, url: String, field: &str) -> Option<Material> {
    let title = item["title"]
        .as_str()?
        .trim()
        .chars()
        .take(150)
        .collect::<String>();
    let excerpt = item[field]
        .as_str()?
        .trim()
        .chars()
        .take(1200)
        .collect::<String>();
    if title.is_empty() || excerpt.chars().count() < 15 || !safe_url(&url) {
        return None;
    }
    Some(Material {
        source: Source { title, url },
        excerpt,
    })
}

pub(super) fn wiki_pages(value: &Value, lang: &str) -> Vec<Material> {
    let mut hits: Vec<_> = value["query"]["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    hits.sort_by_key(|p| p["index"].as_u64().unwrap_or(u64::MAX));
    hits.into_iter()
        .filter_map(|p| {
            let id = p["pageid"].as_u64()?;
            material(
                p,
                format!("https://{lang}.wikipedia.org/?curid={id}"),
                "extract",
            )
        })
        .take(3)
        .collect()
}

fn wiki(lang: &str, term: &str) -> Result<Vec<Material>, String> {
    let mut url = Url::parse(&format!("https://{lang}.wikipedia.org/w/api.php")).unwrap();
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("generator", "search"),
        ("gsrsearch", term),
        ("gsrlimit", "3"),
        ("prop", "extracts"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("exchars", "850"),
        ("exlimit", "3"),
        ("formatversion", "2"),
        ("format", "json"),
    ]);
    if lang == "zh" {
        url.query_pairs_mut().append_pair("variant", "zh-hans");
    }
    let data = get_json(url.as_str(), None, &[])?;
    if data.get("error").is_some() {
        return Err("维基百科暂时无法提供资料，请稍后重试".into());
    }
    let mut pages = wiki_pages(&data, lang);
    // 命中同名词条时，不让相近的上位词或应用挤占定义所需的上下文。
    if let Some(i) = pages
        .iter()
        .position(|page| page.source.title.eq_ignore_ascii_case(term))
    {
        return Ok(vec![pages.swap_remove(i)]);
    }
    Ok(pages)
}

pub(super) fn web_pages(value: &Value) -> Vec<Material> {
    value["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| material(p, p["url"].as_str()?.to_string(), "content"))
        .take(5)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Provider {
    Chinese,
    English,
    Tavily,
}

impl Provider {
    pub(super) fn configured() -> &'static [Self] {
        if web_key().is_some() {
            &[Self::Tavily]
        } else {
            &[Self::Chinese, Self::English]
        }
    }

    pub(super) fn initial(text: &str) -> Self {
        if web_key().is_some() {
            Self::Tavily
        } else if text.is_ascii() {
            Self::English
        } else {
            Self::Chinese
        }
    }

    pub(super) fn query(self, zh: &str, en: &str) -> String {
        match self {
            Self::Chinese => zh.to_owned(),
            Self::English => en.to_owned(),
            Self::Tavily if zh.eq_ignore_ascii_case(en) => zh.to_owned(),
            Self::Tavily => format!("{zh} {en}"),
        }
    }

    pub(super) fn fetch(self, query: &str) -> Result<Vec<Material>, String> {
        match self {
            Self::Chinese => wiki("zh", query),
            Self::English => wiki("en", query),
            Self::Tavily => {
                let key = web_key().ok_or("资料检索授权已变化，请重试")?;
                let body = json!({"query":query,"search_depth":"basic","max_results":5});
                Ok(web_pages(&get_json(
                    "https://api.tavily.com/search",
                    Some(&key),
                    body.to_string().as_bytes(),
                )?))
            }
        }
    }
}
