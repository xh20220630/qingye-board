use std::sync::Mutex;
use std::time::Duration;

use cookie_store::{Cookie, CookieDomain, CookieStore};
use reqwest::{
    Client, Method, RequestBuilder, Response, StatusCode, Url,
    header::{ACCEPT, COOKIE, HeaderValue, LOCATION, ORIGIN, REFERER, SET_COOKIE},
    redirect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

pub(crate) const HOME: &str = "https://www.douyin.com";
const PASSPORT: &str = "https://login.douyin.com/passport/web";
const MAX_RESPONSE: usize = 8 * 1024 * 1024;

/// 只应随受保护的账号档案持久化。序列化后的内容包含登录凭据，不可记录或导出。
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    uid: String,
    cookies: Vec<Cookie<'static>>,
}

impl SavedSession {
    pub fn uid(&self) -> &str {
        &self.uid
    }
}

pub(crate) struct Http {
    client: Client,
    jar: Mutex<CookieStore>,
    #[cfg(test)]
    pub responder: Option<Box<dyn Fn(reqwest::Request) -> Response + Send + Sync>>,
}

pub(crate) struct Reply {
    pub data: Value,
    pub log_id: Option<String>,
}

impl Http {
    pub fn new(saved: Option<&SavedSession>) -> Result<Self> {
        let client = Client::builder()
            .https_only(true)
            .redirect(redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!(
                "QingyeBoard/douyin-brige-",
                env!("CARGO_PKG_VERSION")
            ))
            .build()
            .map_err(|_| Error::Configuration)?;
        let store = match saved {
            None => CookieStore::new(),
            Some(saved) => CookieStore::from_cookies(
                saved
                    .cookies
                    .iter()
                    .filter(|c| trusted_cookie(c))
                    .cloned()
                    .map(Ok::<_, Error>),
                false,
            )?,
        };
        Ok(Self {
            client,
            jar: Mutex::new(store),
            #[cfg(test)]
            responder: None,
        })
    }

    pub fn has_session(&self) -> Result<bool> {
        let url = Url::parse(HOME).map_err(|_| Error::Configuration)?;
        let jar = self.jar.lock().map_err(|_| Error::Configuration)?;
        Ok(jar.get_request_values(&url).any(|(key, val)| {
            matches!(key, "sessionid" | "sessionid_ss" | "sid_guard" | "sid_tt") && !val.is_empty()
        }))
    }

    pub fn snapshot(&self, uid: &str) -> Result<SavedSession> {
        if !self.has_session()? {
            return Err(Error::NotSignedIn);
        }
        let jar = self.jar.lock().map_err(|_| Error::Configuration)?;
        // 登录域的扫码临时状态不随主站会话保存。
        let home = Url::parse(HOME).map_err(|_| Error::Configuration)?;
        let mut cookies = jar
            .iter_unexpired()
            .filter(|cookie| cookie.domain.matches(&home) && !cookie.path.starts_with("/passport/"))
            .cloned()
            .collect::<Vec<_>>();
        cookies.sort_by(|a, b| (&a.domain, &a.path, a.name()).cmp(&(&b.domain, &b.path, b.name())));
        Ok(SavedSession {
            uid: uid.to_owned(),
            cookies,
        })
    }

    pub async fn start_login(&self) -> Result<()> {
        // 由主站建立匿名会话。只接收服务端下发的 Cookie，不执行页面脚本或跟随跳转。
        let response = self
            .send(self.client.get(HOME).header(ACCEPT, "text/html"))
            .await?;
        match response.status() {
            status if status.is_success() => {}
            status if status.is_redirection() => return Err(Error::UnsafeRedirect),
            status => return Err(Error::Service(status.as_u16())),
        }
        // 登录方式查询会向当前会话下发登录域可用的 CSRF Cookie。
        let request = self.login_request(
            Method::GET,
            &format!("{HOME}/passport/general/login_guiding_strategy/"),
        )?;
        self.passport_json(request, Error::LoginSetupBlocked)
            .await?;
        Ok(())
    }

    pub fn passport(&self, method: Method, action: &str) -> Result<RequestBuilder> {
        self.login_request(method, &format!("{PASSPORT}/{action}/"))
    }

    fn login_request(&self, method: Method, url: &str) -> Result<RequestBuilder> {
        let url = Url::parse(url).map_err(|_| Error::Configuration)?;
        let mut request = self
            .client
            .request(method, url.clone())
            .header(ORIGIN, HOME)
            .header(REFERER, format!("{HOME}/"))
            .query(&[
                ("aid", "6383"),
                ("language", "zh"),
                ("account_app_language", "zh-CN"),
                ("request_host", HOME),
                ("account_sdk_source", "web"),
                ("is_from_ttaccountsdk", "1"),
                ("passport_jssdk_version", "3.4.4"),
                ("passport_jssdk_type", "normal"),
                ("is_from_iesaccountsaas", "1"),
                ("device_platform", "web_app"),
            ]);
        // 只回传当前会话且作用域匹配本次登录请求的 CSRF 值，发码后可能已轮换。
        let jar = self.jar.lock().map_err(|_| Error::Configuration)?;
        let mut cookies = jar.matches(&url);
        cookies.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        for name in ["passport_csrf_token", "passport_csrf_token_default"] {
            if let Some(cookie) = cookies
                .iter()
                .find(|c| c.name() == name && !c.value().is_empty())
            {
                let mut value =
                    HeaderValue::from_str(cookie.value()).map_err(|_| Error::InvalidResponse)?;
                value.set_sensitive(true);
                request = request.header("x-tt-passport-csrf-token", value);
                break;
            }
        }
        Ok(request)
    }

    pub fn web(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{HOME}{path}"))
            .query(&[
                ("device_platform", "webapp"),
                ("aid", "6383"),
                ("channel", "channel_pc_web"),
                ("version_code", "170400"),
                ("version_name", "17.4.0"),
            ])
    }

    async fn send(&self, builder: RequestBuilder) -> Result<Response> {
        let mut request = builder.build().map_err(|_| Error::Configuration)?;
        let url = request.url().clone();
        if !trusted_url(&url) {
            return Err(Error::UnsafeRedirect);
        }
        {
            let jar = self.jar.lock().map_err(|_| Error::Configuration)?;
            let mut cookies = jar.matches(&url);
            cookies.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
            if !cookies.is_empty() {
                let value = cookies
                    .iter()
                    .map(|c| format!("{}={}", c.name(), c.value()))
                    .collect::<Vec<_>>()
                    .join("; ");
                let mut value =
                    HeaderValue::from_str(&value).map_err(|_| Error::InvalidResponse)?;
                value.set_sensitive(true);
                request.headers_mut().insert(COOKIE, value);
            }
        }
        #[cfg(test)]
        let response = if let Some(mock) = &self.responder {
            mock(request)
        } else {
            self.client
                .execute(request)
                .await
                .map_err(transport_error)?
        };
        #[cfg(not(test))]
        let response = self
            .client
            .execute(request)
            .await
            .map_err(transport_error)?;
        match response.status() {
            StatusCode::TOO_MANY_REQUESTS => return Err(Error::RateLimited),
            StatusCode::UNAUTHORIZED => return Err(Error::NotSignedIn),
            StatusCode::FORBIDDEN => return Err(Error::VerificationRequired),
            _ => {}
        }
        let headers = response.headers();
        if headers.contains_key("x-vc-bdturing-parameters")
            || headers.contains_key("x-tt-verify-passport-decision")
            || headers.contains_key("verify-center")
        {
            return Err(Error::VerificationRequired);
        }
        let mut jar = self.jar.lock().map_err(|_| Error::Configuration)?;
        for value in headers.get_all(SET_COOKIE) {
            if let Ok(raw) = value.to_str()
                && let Ok(cookie) = Cookie::parse(raw, &url)
                && trusted_cookie(&cookie)
            {
                let _ = jar.insert(cookie.into_owned(), &url);
            }
        }
        Ok(response)
    }

    /// 只在本人扫码确认后完成回跳，每一跳重新按域名和路径选择 Cookie。
    pub async fn complete_login(&self, location: &str) -> Result<()> {
        let mut url = Url::parse(PASSPORT)
            .and_then(|u| u.join(location))
            .map_err(|_| Error::UnsafeRedirect)?;
        for _ in 0..5 {
            // reqwest 构造请求时会将 URL 内的用户信息提取到认证头，需先校验原始地址。
            if !trusted_url(&url) {
                return Err(Error::UnsafeRedirect);
            }
            let response = self.send(self.client.get(url.clone())).await?;
            if response.status().is_success() {
                return Ok(());
            }
            if !response.status().is_redirection() {
                return Err(Error::Service(response.status().as_u16()));
            }
            let next = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(Error::UnsafeRedirect)?;
            url = url.join(next).map_err(|_| Error::UnsafeRedirect)?;
        }
        Err(Error::UnsafeRedirect)
    }

    pub async fn json(&self, request: RequestBuilder) -> Result<Reply> {
        self.read_json(request, None).await
    }

    pub async fn passport_json(&self, request: RequestBuilder, blocked: Error) -> Result<Value> {
        let mut response = self.read_json(request, Some(blocked)).await?.data;
        if [&response, &response["data"]].iter().any(|node| {
            node.get("error_code")
                .is_some_and(|code| number(code) != Some(0))
        }) {
            return Err(Error::Rejected);
        }
        let data = response
            .get_mut("data")
            .ok_or(Error::InvalidResponse)?
            .take();
        if response["message"] == "error" || !data.is_object() {
            return Err(Error::Rejected);
        }
        Ok(data)
    }

    async fn read_json(
        &self,
        request: RequestBuilder,
        passport_blocked: Option<Error>,
    ) -> Result<Reply> {
        let mut response = self
            .send(request.header(ACCEPT, "application/json"))
            .await?;
        let status = response.status();
        if status.is_redirection() {
            return Err(Error::UnsafeRedirect);
        }
        let log_id = response
            .headers()
            .get("x-tt-logid")
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .map(str::to_owned);
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
            if bytes.len() + chunk.len() > MAX_RESPONSE {
                return Err(Error::InvalidResponse);
            }
            bytes.extend_from_slice(&chunk);
        }
        if status.is_success() && bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(Error::EmptyResponse);
        }
        let data: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) if !status.is_success() => return Err(Error::Service(status.as_u16())),
            Err(_) => {
                let text = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]);
                check_message(&text)?;
                return Err(Error::InvalidResponse);
            }
        };
        if !data.is_object() {
            return Err(Error::InvalidResponse);
        }
        // Passport 可能用 HTTP 200 返回拒绝。明确的业务码优先于描述中的模糊关键词。
        if let Some(blocked) = passport_blocked {
            for node in [&data["data"], &data] {
                match number(&node["error_code"]) {
                    Some(4031) => return Err(blocked),
                    Some(7) => return Err(Error::RateLimited),
                    _ => {}
                }
            }
        }
        for node in [&data, &data["data"]] {
            for key in [
                "status_msg",
                "description",
                "message",
                "error_msg",
                "error",
                "prompts",
            ] {
                if let Some(text) = node[key].as_str() {
                    check_message(text)?;
                }
            }
            if node["verify_center_decision_conf"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
                || node["need_verify"] == true
                || node["verify_required"] == true
            {
                return Err(Error::VerificationRequired);
            }
        }
        if !status.is_success() {
            return Err(Error::Service(status.as_u16()));
        }
        if let Some(code) = data.get("status_code")
            && number(code) != Some(0)
        {
            return Err(Error::Rejected);
        }
        if data["message"] == "error" && data["data"].get("error_code").is_none() {
            return Err(Error::Rejected);
        }
        Ok(Reply { data, log_id })
    }
}

fn trusted_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(
            url.host_str(),
            Some(
                "login.douyin.com"
                    | "www.douyin.com"
                    | "sso.douyin.com"
                    | "passport.douyin.com"
                    | "douyin.com"
            )
        )
}

fn trusted_cookie(cookie: &Cookie<'_>) -> bool {
    matches!(&cookie.domain, CookieDomain::HostOnly(domain) | CookieDomain::Suffix(domain)
        if domain == "douyin.com" || domain.ends_with(".douyin.com"))
}

fn transport_error(error: reqwest::Error) -> Error {
    if error.is_timeout() {
        Error::Timeout
    } else {
        Error::Unavailable
    }
}

fn check_message(text: &str) -> Result<()> {
    let text = text.to_ascii_lowercase();
    if ["验证", "verify", "captcha", "bdturing", "风控"]
        .iter()
        .any(|msg| text.contains(msg))
    {
        Err(Error::VerificationRequired)
    } else if text.contains("频繁")
        || text.contains("rate_limit")
        || text.contains("too many requests")
    {
        Err(Error::RateLimited)
    } else if text.contains("未登录")
        || text.contains("登录已失效")
        || text.contains("请先登录")
        || text.contains("login_required")
    {
        Err(Error::NotSignedIn)
    } else {
        Ok(())
    }
}

pub(crate) fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}
