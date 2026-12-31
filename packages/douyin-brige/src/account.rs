use std::io::Cursor;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::prelude::*;
use image::{ImageFormat, Luma};
use qrcode::QrCode;
use reqwest::{Method, Url, header::REFERER};
use serde::Deserialize;
use serde_json::Value;

use crate::http::{HOME, Http, number};
use crate::{Error, Result, SavedSession};

/// 每个实例独占一个账号的会话。创建和恢复均不发请求。
pub struct Bridge {
    pub(crate) http: Http,
    expected_uid: Option<String>,
    verified: Option<Account>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub uid: String,
}

impl Bridge {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: Http::new(None)?,
            expected_uid: None,
            verified: None,
        })
    }

    pub fn restore(saved: &SavedSession) -> Result<Self> {
        Ok(Self {
            http: Http::new(Some(saved))?,
            expected_uid: Some(saved.uid().to_owned()),
            verified: None,
        })
    }

    pub async fn login_status(&mut self) -> Result<Option<Account>> {
        self.verified = None;
        if !self.http.has_session()? {
            return Ok(None);
        }
        let request = self
            .http
            .web(Method::GET, "/aweme/v1/web/query/user/")
            .header(REFERER, format!("{HOME}/"))
            .query(&[("publish_video_strategy_type", "2")]);
        let data = match self.http.json(request).await {
            Ok(reply) => reply.data,
            Err(Error::NotSignedIn) => return Ok(None),
            Err(e) => return Err(e),
        };
        let uid = number(&data["user_uid"]).ok_or(Error::StatusUnknown)?;
        if uid == 0 || !self.http.has_session()? {
            return Ok(None);
        }
        let account = Account {
            uid: uid.to_string(),
        };
        if self
            .expected_uid
            .as_ref()
            .is_some_and(|id| id != &account.uid)
        {
            return Err(Error::AccountMismatch);
        }
        self.verified = Some(account.clone());
        Ok(Some(account))
    }

    /// 仅在服务端确认当前登录身份后才能保存。调用方负责加密存储和用户确认。
    pub fn saved_session(&self) -> Result<SavedSession> {
        let account = self.verified.as_ref().ok_or(Error::NotSignedIn)?;
        self.http.snapshot(&account.uid)
    }

    /// 只有首次查询确认为待扫码，才把二维码交给界面。发码成功不代表能查询状态。
    pub async fn begin_login(&mut self) -> Result<Login<'_>> {
        if self.http.has_session()? {
            return Err(Error::AlreadySignedIn);
        }
        self.http.start_login().await?;
        let request = self.http.passport(Method::GET, "get_qrcode")?.query(&[
            ("next", HOME),
            ("need_short_url", "true"),
            ("need_logo", "false"),
            ("is_new_login", "1"),
        ]);
        let data = self
            .http
            .passport_json(request, Error::LoginBlocked)
            .await?;
        let token = data["token"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or(Error::InvalidResponse)?
            .to_owned();
        let png = qr_image(&data)?;
        let ttl = qr_ttl(&data);
        let login = Login {
            bridge: self,
            token,
            png,
            deadline: Instant::now() + ttl,
            state: Ok(LoginState::Waiting),
        };
        match login.check_scan(Error::QrInitialCheckBlocked).await? {
            ScanStatus::Waiting if Instant::now() < login.deadline => Ok(login),
            ScanStatus::Expired | ScanStatus::Waiting => Err(Error::QrExpired),
            // 尚未展示给本机用户，不能接受已被扫描或已确认的二维码。
            ScanStatus::Scanned | ScanStatus::Confirmed { .. } => Err(Error::InvalidResponse),
        }
    }

    pub async fn session(&mut self, expected_uid: &str) -> Result<Session<'_>> {
        if self
            .expected_uid
            .as_deref()
            .is_some_and(|uid| uid != expected_uid)
        {
            return Err(Error::AccountMismatch);
        }
        let account = self.login_status().await?.ok_or(Error::NotSignedIn)?;
        if account.uid != expected_uid {
            self.verified = None;
            return Err(Error::AccountMismatch);
        }
        Ok(Session {
            bridge: self,
            account,
        })
    }
}

fn qr_ttl(data: &Value) -> Duration {
    let expiry = number(&data["expire_time"]).unwrap_or(60);
    let seconds = match expiry {
        0..=300 => expiry,
        timestamp => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let end = if timestamp > 10_000_000_000 {
                timestamp / 1000
            } else {
                timestamp
            };
            end.saturating_sub(now)
        }
    };
    Duration::from_secs(seconds.min(120))
}

fn qr_image(data: &Value) -> Result<Vec<u8>> {
    for field in ["qrcode", "qr_code", "qrcode_img"] {
        if let Some(encoded) = data[field].as_str().map(str::trim) {
            let base64 = encoded
                .strip_prefix("data:image/png;base64,")
                .unwrap_or(encoded);
            if base64.len() < 512 * 1024
                && let Ok(bytes) = BASE64_STANDARD.decode(base64)
                && let Ok((width, height)) =
                    image::ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Png)
                        .into_dimensions()
                && width == height
                && (1..=1024).contains(&width)
            {
                return Ok(bytes);
            }
        }
    }
    // 部分响应只有供手机扫码的地址。仅本地编码，不访问该地址。
    let raw = data["qrcode_index_url"]
        .as_str()
        .ok_or(Error::InvalidResponse)?;
    let url = Url::parse(raw).map_err(|_| Error::InvalidResponse)?;
    if url.scheme() != "https"
        || !url
            .host_str()
            .is_some_and(|h| h == "douyin.com" || h.ends_with(".douyin.com"))
    {
        return Err(Error::InvalidResponse);
    }
    let code = QrCode::new(raw).map_err(|_| Error::InvalidResponse)?;
    let image = code.render::<Luma<u8>>().min_dimensions(320, 320).build();
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|_| Error::InvalidResponse)?;
    Ok(output.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginState {
    Waiting,
    Scanned,
    /// 手机已确认，尚未验证新的登录会话。
    Confirmed,
    SignedIn(Account),
    Expired,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum ScanStatus {
    #[serde(alias = "new")]
    Waiting,
    Scanned,
    Confirmed {
        redirect_url: Option<String>,
    },
    #[serde(alias = "cancelled", alias = "canceled")]
    Expired,
}

pub struct Login<'a> {
    bridge: &'a mut Bridge,
    token: String,
    png: Vec<u8>,
    deadline: Instant,
    state: Result<LoginState>,
}

impl Login<'_> {
    pub fn png(&self) -> &[u8] {
        &self.png
    }

    pub fn poll_interval(&self) -> Duration {
        Duration::from_secs(5).min(self.deadline.saturating_duration_since(Instant::now()))
    }

    async fn check_scan(&self, blocked: Error) -> Result<ScanStatus> {
        if Instant::now() >= self.deadline {
            return Ok(ScanStatus::Expired);
        }
        let http = &self.bridge.http;
        let request = http.passport(Method::POST, "check_qrconnect")?.form(&[
            ("need_logo", "false"),
            ("is_frontier", "true"),
            ("token", &self.token),
            ("is_new_login", "1"),
            ("next", HOME),
            ("need_short_url", "true"),
        ]);
        let data = http.passport_json(request, blocked).await?;
        serde_json::from_value(data).map_err(|_| Error::InvalidResponse)
    }

    /// 失败会终止本轮登录，重复调用只返回原错误。手机确认后不再次提交二维码令牌。
    pub async fn poll(&mut self) -> Result<LoginState> {
        let current = self.state.clone()?;
        if matches!(current, LoginState::SignedIn(_) | LoginState::Expired) {
            return Ok(current);
        }
        self.state = self.poll_once(current).await;
        self.state.clone()
    }

    async fn poll_once(&mut self, current: LoginState) -> Result<LoginState> {
        if Instant::now() >= self.deadline {
            return Ok(LoginState::Expired);
        }
        if current != LoginState::Confirmed {
            match self.check_scan(Error::QrCheckBlocked).await? {
                ScanStatus::Waiting => return Ok(LoginState::Waiting),
                ScanStatus::Scanned => return Ok(LoginState::Scanned),
                ScanStatus::Expired => return Ok(LoginState::Expired),
                ScanStatus::Confirmed { redirect_url } => {
                    if let Some(url) = redirect_url.filter(|s| !s.is_empty()) {
                        self.bridge.http.complete_login(&url).await?;
                    }
                }
            }
        }
        Ok(match self.bridge.login_status().await? {
            Some(account) => LoginState::SignedIn(account),
            None => LoginState::Confirmed,
        })
    }
}

pub struct Session<'a> {
    bridge: &'a mut Bridge,
    account: Account,
}

impl Session<'_> {
    pub fn account(&self) -> &Account {
        &self.account
    }

    pub(crate) fn http(&self) -> &Http {
        &self.bridge.http
    }

    /// 只释放本实例的会话。调用方需同时删除已保存的档案。
    pub fn logout(self) -> Result<()> {
        *self.bridge = Bridge::new()?;
        Ok(())
    }
}
