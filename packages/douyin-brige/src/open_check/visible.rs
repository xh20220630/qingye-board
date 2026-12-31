//! 本机验证窗口只接收当前视口的作品摘要，不暴露通用脚本执行入口。

use std::{num::NonZeroIsize, sync::mpsc};

use reqwest::Url;
use webview2_com::{
    ExecuteScriptCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{HSTRING, PWSTR},
};

use crate::Video;

use crate::webview::rows::{page_error, parse};
pub use crate::webview::{
    PENDING,
    rows::{Item, Page, Viewport},
};
type Result<T> = std::result::Result<T, &'static str>;

pub const MANUAL: &str = "请在左侧官网搜索 AI，选择「视频」后点击「读取本页」。";

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    Read,
    SubmitAi,
    SelectVideos,
    ReadAi,
}

pub enum Update {
    Loaded(Viewport),
    Next(Step),
}

impl Step {
    fn script(self) -> &'static str {
        match self {
            Self::Read | Self::ReadAi => include_str!("../webview/visible.js"),
            Self::SubmitAi => concat!(include_str!("../webview/search.js"), "('submit')"),
            Self::SelectVideos => concat!(include_str!("../webview/search.js"), "('videos')"),
        }
    }

    fn decode(self, json: &str) -> Result<Update> {
        match (self, json) {
            (Self::Read | Self::ReadAi, _) => parse(json).map(Update::Loaded),
            (Self::SubmitAi, r#""submitted""#) => Ok(Update::Next(Self::SelectVideos)),
            (Self::SelectVideos, r#""selected""#) => Ok(Update::Next(Self::ReadAi)),
            (_, r#""wait""#) => Err(PENDING),
            _ => Err(MANUAL),
        }
    }
}

fn ai_videos(url: &Url) -> bool {
    let path = url.path().trim_end_matches('/');
    ["/search/AI", "/jingxuan/search/AI"]
        .iter()
        .any(|s| path.eq_ignore_ascii_case(s))
        && url.query_pairs().any(|(k, v)| k == "type" && v == "video")
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub struct Viewer {
    controller: Option<ICoreWebView2Controller>,
    _com: Apartment,
    status: std::rc::Rc<std::cell::Cell<Option<i32>>>,
}

impl Viewer {
    /// # Safety
    /// parent 必须是当前 UI 线程有效的宿主 HWND，窗口销毁前需先释放 Viewer。
    pub unsafe fn open(parent: NonZeroIsize) -> Result<Self> {
        let dir = super::window::persistent_directory()?;
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|_| "无法初始化 COM")?;
        }
        let mut viewer = Self {
            controller: None,
            _com: Apartment,
            status: Default::default(),
        };
        let env =
            super::window::environment(&dir, || true).map_err(|_| "无法创建 WebView2 环境")?;
        let control = super::window::controller(&env, HWND(parent.get() as _), || true)
            .map_err(|_| "无法创建控件，请使用验证脚本启动")?;
        viewer.controller = Some(control);
        super::window::navigate(viewer.control(), super::window::SITE, viewer.status.clone())
            .map_err(|_| "无法打开抖音官网")?;
        Ok(viewer)
    }

    fn control(&self) -> &ICoreWebView2Controller {
        self.controller.as_ref().expect("open controller")
    }

    pub fn resize(&self, width: i32, height: i32) {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: width.max(1),
            bottom: height.max(1),
        };
        unsafe {
            let _ = self.control().SetBounds(bounds);
        }
    }

    pub fn home(&self) -> Result<()> {
        let url = super::window::SITE;
        unsafe {
            self.control()
                .CoreWebView2()
                .and_then(|v| v.Navigate(&HSTRING::from(url)))
                .map_err(|_| "打开页面失败")
        }
    }

    pub fn can_reload(&self) -> bool {
        matches!(self.status.get(), Some(-1 | 500..=599))
    }

    pub fn reload(&self) -> Result<()> {
        unsafe {
            self.control()
                .CoreWebView2()
                .and_then(|v| v.Reload())
                .map_err(|_| "重新加载失败")
        }
    }

    pub fn open_work(&self, video: &Video) -> Result<()> {
        let work = Video::public_link(&video.url(), "").ok_or("作品地址无效")?;
        unsafe {
            self.control()
                .CoreWebView2()
                .and_then(|v| v.Navigate(&HSTRING::from(work.url())))
                .map_err(|_| "无法打开作品页")
        }
    }

    pub fn scan(&self, step: Step) -> Result<mpsc::Receiver<Result<Update>>> {
        if let Some(reason) = page_error(self.status.get()) {
            return Err(reason);
        }
        let view = unsafe { self.control().CoreWebView2() }.map_err(|_| "窗口已关闭")?;
        let mut source = PWSTR::null();
        unsafe { view.Source(&mut source) }.map_err(|_| "页面尚未加载")?;
        let url = Url::parse(&take_pwstr(source)).map_err(|_| "页面尚未加载")?;
        if url.origin().ascii_serialization() != "https://www.douyin.com" {
            return Err("仅支持抖音官网，请完成登录后再试");
        }
        if step == Step::ReadAi && !ai_videos(&url) {
            return Err(PENDING);
        }
        let (tx, rx) = mpsc::channel();
        let callback = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            let result = status
                .map_err(|_| "无法读取当前页面")
                .and_then(|_| step.decode(&json));
            let _ = tx.send(result);
            Ok(())
        }));
        unsafe { view.ExecuteScript(&HSTRING::from(step.script()), &callback) }
            .map_err(|_| "读取页面失败")?;
        Ok(rx)
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        if let Some(control) = self.controller.take() {
            unsafe {
                let _ = control.Close();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_search_advances_once_and_never_uses_an_unrelated_page() {
        assert!(matches!(
            Step::SubmitAi.decode(r#""submitted""#),
            Ok(Update::Next(Step::SelectVideos))
        ));
        assert!(matches!(
            Step::SelectVideos.decode(r#""selected""#),
            Ok(Update::Next(Step::ReadAi))
        ));
        assert!(Step::SelectVideos.decode(r#""submitted""#).is_err());
        assert!(Step::Read.decode(r#""submitted""#).is_err());
        for (suffix, expected) in [
            ("/jingxuan/search/AI?type=video", true),
            ("/search/AI?type=video", true),
            ("/search/AI?type=general", false),
            ("/search/other?type=video", false),
        ] {
            assert_eq!(
                ai_videos(&Url::parse(&format!("https://www.douyin.com{suffix}")).unwrap()),
                expected
            );
        }
    }

    #[test]
    fn failed_navigation_never_becomes_empty_search() {
        assert_eq!(page_error(None), Some(PENDING));
        assert_eq!(page_error(Some(200)), None);
        assert!(page_error(Some(502)).unwrap().contains("502"));
        assert!(page_error(Some(-1)).is_some());
        assert!(page_error(Some(403)).is_some());
    }

    #[test]
    fn ad_and_links_from_current_card_are_distinct() {
        let ad = parse(r#"{"page":"feed","ad":true,"rows":[]}"#).unwrap();
        assert!(ad.ad);
        assert!(ad.rows.is_empty());
        let data = parse(r#"{"page":"feed","rows":[{"text":"example","id":"7100000000000000001","derived":true}]}"#).unwrap();
        assert!(!data.ad);
        assert!(data.rows[0].derived);
        assert_eq!(
            data.rows[0].video.as_ref().unwrap().id,
            "7100000000000000001"
        );
    }

    #[test]
    fn visible_rows_do_not_invent_links_or_accept_external_urls() {
        let data = parse(r#"{"page":"feed","rows":[{"text":"A","id":"23"},{"text":"duplicate","id":"23"},{"text":"never","id":"1?x=a"},{"text":"title only","id":null},{"text":"invalid","id":"https://example.net"}]}"#).unwrap();
        assert_eq!(data.page, Page::Feed);
        assert_eq!(data.rows.len(), 2);
        assert_eq!(
            data.rows[0].video.as_ref().unwrap().url(),
            "https://www.douyin.com/video/23"
        );
        assert!(data.rows[1].video.is_none());
        assert!(parse("null").is_err());
        assert!(parse(r#"{"page":"account","rows":[]}"#).is_err());
    }
}
