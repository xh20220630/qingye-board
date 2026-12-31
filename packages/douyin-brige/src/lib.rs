#![doc = include_str!("../README.md")]

mod account;
mod discovery;
mod http;
#[cfg(feature = "webview-check")]
pub mod open_check;
mod public_search;
mod queue;
mod video;
#[cfg(all(windows, feature = "webview"))]
pub mod webview;

#[cfg(test)]
mod tests;

pub use account::{Account, Bridge, Login, LoginState, Session};
pub use discovery::{Discovery, Preference, expand_topic};
pub use http::SavedSession;
pub use public_search::{PublicSearch, SearchError};
pub use queue::{BlockedVideo, Rules, WatchQueue};
pub use video::{PublishTime, SearchOptions, SearchPage, Sort, Video, VideoBatch};

pub type Result<T> = std::result::Result<T, Error>;

/// 提示只包含固定文字和状态码，避免把凭证、二维码或登录跳转地址传给界面。
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("无法初始化抖音 HTTPS 客户端")]
    Configuration,
    #[error("无法连接抖音，请检查网络后重试")]
    Unavailable,
    #[error("抖音响应超时")]
    Timeout,
    #[error("请在抖音端完成安全验证后再试")]
    VerificationRequired,
    #[error("请求过于频繁，请稍后再试")]
    RateLimited,
    #[error("抖音请求失败，HTTP 状态码 {0}")]
    Service(u16),
    #[error("抖音返回了无法识别的数据，请稍后再试")]
    InvalidResponse,
    #[error("抖音没有返回响应内容，无法确认结果，原清单已保留")]
    EmptyResponse,
    #[error("抖音拒绝了本次请求，请稍后再试")]
    Rejected,
    #[error("抖音拒绝初始化登录（4031）。未发起扫码，仍可使用本地清单。")]
    LoginSetupBlocked,
    #[error("抖音拒绝发放登录二维码（4031）。账号未变更，仍可使用本地清单。")]
    LoginBlocked,
    #[error("抖音安全策略阻止了首次状态查询（4031）。未显示二维码，仍可使用本地清单。")]
    QrInitialCheckBlocked,
    #[error("抖音拒绝查询扫码状态（4031）。已停止登录，仍可使用本地清单。")]
    QrCheckBlocked,
    #[error("登录跳转地址不受信任或跳转次数过多，已停止登录")]
    UnsafeRedirect,
    #[error("当前已登录，请使用独立档案添加账号")]
    AlreadySignedIn,
    #[error("抖音会话不可用，请到多账号管理重新扫码")]
    NotSignedIn,
    #[error("未能确认抖音登录身份，已保留原账号")]
    StatusUnknown,
    #[error("当前抖音账号与所选账号不一致")]
    AccountMismatch,
    #[error("搜索词不能为空")]
    EmptyKeyword,
    #[error("二维码已过期，请重新扫码")]
    QrExpired,
}
