use super::{Progress, Result, engine, rows};
use reqwest::Url;
use std::{
    cell::Cell,
    path::Path,
    ptr::null_mut,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
use webview2_com::{
    ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_8, ICoreWebView2Controller},
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{HSTRING, Interface, PWSTR},
};
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Parent(HWND);
impl Drop for Parent {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0.0);
        }
    }
}

pub(super) struct Host<'a> {
    view: ICoreWebView2,
    controller: ICoreWebView2Controller,
    parent: Parent,
    _com: Apartment,
    status: Rc<Cell<Option<i32>>>,
    pub shown: bool,
    notify: &'a dyn Fn(Progress) -> bool,
}

impl Drop for Host<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.Close();
        }
    }
}

impl<'a> Host<'a> {
    // 宿主、控件、消息循环在同一专用 STA 线程上，所有返回给 GPUI 的值均为普通数据。
    pub fn open(dir: &Path, notify: &'a dyn Fn(Progress) -> bool) -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }
            .map_err(|_| "无法初始化抖音窗口线程")?;
        let apartment = Apartment;
        let parent = Parent(HWND(unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                windows_sys::core::w!("STATIC"),
                windows_sys::core::w!("青野 · 抖音登录与安全验证  |  www.douyin.com"),
                WS_OVERLAPPEDWINDOW & !(WS_THICKFRAME | WS_MAXIMIZEBOX),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1090,
                760,
                null_mut(),
                null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        }));
        if parent.0.0.is_null() {
            return Err("无法创建抖音登录窗口");
        }
        let env = engine::environment(dir, || notify(Progress::Check))
            .map_err(|_| "无法打开账号档案，请检查 WebView2 和目录权限")?;
        let controller = engine::controller(&env, parent.0, || notify(Progress::Check))
            .map_err(|_| "无法创建抖音控件，请检查 WebView2 运行环境和安装目录权限")?;
        let view = unsafe { controller.CoreWebView2() }.map_err(|_| "无法加载抖音控件")?;
        let host = Self {
            view,
            controller,
            parent,
            _com: apartment,
            status: Default::default(),
            shown: false,
            notify,
        };
        unsafe {
            host.view
                .cast::<ICoreWebView2_8>()
                .and_then(|v| v.SetIsMuted(true))
                .map_err(|_| "无法静音抖音控件，请更新 WebView2")?;
            let mut bounds = RECT::default();
            GetClientRect(host.parent.0.0, (&mut bounds as *mut RECT).cast());
            host.controller
                .SetBounds(bounds)
                .map_err(|_| "无法设置抖音控件大小")?;
        }
        engine::navigate(&host.controller, engine::SITE, host.status.clone())
            .map_err(|_| "无法打开抖音首页")?;
        Ok(host)
    }

    pub fn show(&mut self, reason: Progress) -> Result<()> {
        if !self.shown {
            if !(self.notify)(reason) {
                return Err("已取消登录或验证");
            }
            unsafe {
                ShowWindow(self.parent.0.0, SW_SHOWNORMAL);
                SetForegroundWindow(self.parent.0.0);
            }
            self.shown = true;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        if self.shown {
            unsafe {
                ShowWindow(self.parent.0.0, SW_HIDE);
            }
            self.shown = false;
            (self.notify)(Progress::Working);
        }
    }

    pub fn home(&self) -> Result<()> {
        self.status.set(None);
        unsafe { self.view.Navigate(&HSTRING::from(engine::SITE)) }
            .map_err(|_| "无法重新打开官网首页")
    }

    pub fn pump(&self, ms: u64) -> Result<()> {
        let until = Instant::now() + Duration::from_millis(ms);
        loop {
            if !(self.notify)(Progress::Check) {
                return Err("已取消操作");
            }
            if unsafe { IsWindow(self.parent.0.0) } == 0 {
                return Err("已取消登录或安全验证，原账号未变更");
            }
            let remaining = until.saturating_duration_since(Instant::now()).as_millis();
            if !engine::pump_messages(remaining.min(60) as u32) {
                return Err("已关闭抖音验证窗口");
            }
            if remaining == 0 {
                return Ok(());
            }
        }
    }

    pub fn ready(&self) -> Result<bool> {
        if self.status.get().is_none() {
            return Ok(false);
        }
        if let Some(error) = rows::page_error(self.status.get()) {
            return Err(error);
        }
        Ok(true)
    }

    pub fn on_main_site(&self) -> Result<bool> {
        let mut source = PWSTR::null();
        unsafe { self.view.Source(&mut source) }.map_err(|_| "无法确认抖音页面")?;
        let source = take_pwstr(source);
        if !engine::official(&source) {
            return Err("页面不在抖音官网，已停止读取");
        }
        Ok(Url::parse(&source).is_ok_and(|url| url.host_str() == Some("www.douyin.com")))
    }

    pub fn execute(&self, script: &str) -> Result<String> {
        if !self.on_main_site()? {
            return Err("请先完成抖音官网验证");
        }
        let (tx, rx) = mpsc::channel();
        let callback = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            let _ = tx.send(status.map(|_| json).map_err(|_| "官网页面正在切换"));
            Ok(())
        }));
        unsafe { self.view.ExecuteScript(&HSTRING::from(script), &callback) }
            .map_err(|_| "无法读取抖音页面")?;
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            self.pump(12)?;
            match rx.try_recv() {
                Ok(result) => return result,
                Err(mpsc::TryRecvError::Empty) => {}
                Err(_) => break,
            }
        }
        Err("官网页面没有响应，请重试")
    }
}
