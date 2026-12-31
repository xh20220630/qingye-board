//! WebView2 页面验证与开放平台搜索对照。两条路径不交换任何会话信息。

#[cfg(windows)]
pub mod visible;
#[cfg(windows)]
pub mod window;

use reqwest::{Client, Request, header::HeaderValue, redirect};
use serde_json::Value;
use std::time::Duration;

const SEARCH: &str = "https://open.douyin.com/dy_open_api/v1/search/video/";

#[derive(Debug, PartialEq, Eq)]
pub struct SearchObservation {
    pub status: u16,
    pub code: Option<i64>,
    pub videos: Option<usize>,
}

fn request(client: &Client, app: Option<(&str, i64)>) -> Result<Request, &'static str> {
    let mut req = client
        .get(SEARCH)
        .header("content-type", "application/json")
        .query(&[("keyword", "AI"), ("count", "1"), ("cursor", "0")]);
    if let Some((token, device)) = app {
        if token.trim().is_empty() || device <= 0 {
            return Err("应用参数不完整");
        }
        let mut header = HeaderValue::from_str(token).map_err(|_| "应用凭证格式错误")?;
        header.set_sensitive(true);
        req = req
            .header("access-token", header)
            .query(&[("device_id", device)]);
    }
    req.build().map_err(|_| "无法创建开放平台查询")
}

fn observe(status: u16, bytes: &[u8]) -> SearchObservation {
    let data: Value = serde_json::from_slice(bytes).unwrap_or(Value::Null);
    let code = ["/err_no", "/data/error_code", "/error_code", "/code"]
        .into_iter()
        .find_map(|path| {
            let v = data.pointer(path)?;
            v.as_i64().or_else(|| v.as_str()?.parse().ok())
        });
    let videos = if (200..300).contains(&status) && code == Some(0) {
        data.pointer("/data/data/video_list")
            .or_else(|| data.pointer("/data/video_list"))
            .and_then(Value::as_array)
            .map(Vec::len)
    } else {
        None
    };
    SearchObservation {
        status,
        code,
        videos,
    }
}

/// 有应用授权时只接受开放平台的 client_token 与设备 ID。缺少授权时仅执行一次无凭据对照。
pub async fn search(app: Option<(&str, i64)>) -> Result<SearchObservation, &'static str> {
    let client = Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "无法启动 HTTPS 客户端")?;
    let mut response = client.execute(request(&client, app)?).await.map_err(|e| {
        if e.is_timeout() {
            "请求超时"
        } else {
            "无法连接开放平台"
        }
    })?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "响应读取失败")? {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Err("响应超出限制");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(observe(response.status().as_u16(), &bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_and_authorized_requests_are_isolated() {
        let client = Client::new();
        let control = request(&client, None).unwrap();
        assert_eq!(control.url().host_str(), Some("open.douyin.com"));
        assert!(!control.headers().contains_key("cookie"));
        assert!(!control.headers().contains_key("access-token"));
        assert!(!control.url().as_str().contains("device_id"));
        let authorized = request(&client, Some(("test-only", 42))).unwrap();
        assert!(authorized.headers()["access-token"].is_sensitive());
        assert!(!authorized.headers().contains_key("cookie"));
        assert!(!authorized.url().as_str().contains("test-only"));
        assert!(authorized.url().as_str().contains("device_id=42"));
    }

    #[test]
    fn failure_and_unknown_bodies_are_not_empty_results() {
        let failed = observe(200, br#"{"err_no":28001003,"data":{"video_list":[]}}"#);
        assert_eq!(failed.code, Some(28001003));
        assert_eq!(failed.videos, None);
        assert_eq!(observe(403, b"").videos, None);
        assert_eq!(observe(200, b"{}").videos, None);
        let ok = observe(
            200,
            br#"{"err_no":0,"data":{"data":{"video_list":[{"item_id":"1"}]}}}"#,
        );
        assert_eq!(ok.videos, Some(1));
    }
}
