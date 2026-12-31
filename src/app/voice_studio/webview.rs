use super::service::{Service, home};
use crate::{theme, ui::motion};
use anyhow::{Context, Result};
use gpui::{AnyWindowHandle, Bounds, DevicePixels, Keystroke, Modifiers, WeakEntity};
use std::{cell::Cell, path::Path, rc::Rc};
use tokio::sync::oneshot;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
    WebMessageReceivedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::{
            Input::KeyboardAndMouse::{
                GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_J, VK_K, VK_MENU, VK_SHIFT,
            },
            WindowsAndMessaging::{GetForegroundWindow, IsChild},
        },
    },
    core::{HSTRING, Interface as _, PCWSTR, PWSTR},
};

type Surface = Rc<Cell<Option<Bounds<DevicePixels>>>>;

pub(super) struct Panel {
    parent: HWND,
    control: ICoreWebView2Controller,
    bounds: Surface,
    restore_focus: Cell<bool>,
}

pub(super) fn shortcut(key: &str) -> Option<Keystroke> {
    (key.len() == 1 && "jkm,0123456789".contains(key)).then(|| Keystroke {
        modifiers: Modifiers::control(),
        key: key.to_owned(),
        key_char: None,
    })
}

fn forward_shortcut(
    key: &str,
    studio: &WeakEntity<super::Studio>,
    window: AnyWindowHandle,
    cx: &gpui::AsyncApp,
) {
    let Some(stroke) = shortcut(key) else { return };
    let studio = studio.clone();
    cx.spawn(async move |cx| {
        let _ = window.update(cx, |_, w, cx| {
            // 网页消息异步送达，弹窗出现或应用切走后丢弃排队的按键。
            let mounted = studio.read_with(cx, |s, _| {
                s.visible && s.panel.as_ref().is_some_and(|p| p.bounds.get().is_some())
            });
            if matches!(mounted, Ok(true)) {
                w.dispatch_keystroke(stroke, cx);
            }
        });
    })
    .detach();
}

impl Panel {
    // GPUI 主线程已经初始化 OLE。异步等待 COM 回调，避免在窗口初始化时嵌套消息循环。
    pub(super) async fn load(
        hwnd: HWND,
        service: &Service,
        dark: bool,
        cx: gpui::AsyncApp,
        window: AnyWindowHandle,
        studio: WeakEntity<super::Studio>,
    ) -> Result<Self> {
        let (tx, rx) = oneshot::channel();
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, env| {
                let _ = tx.send(status.map(|_| env));
                Ok(())
            }));
        let profile = HSTRING::from(home().join("WebView").as_path());
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, None, &handler)
                .context("启动 WebView2 环境失败")?;
        }
        let env = rx
            .await?
            .context("初始化 WebView2 环境失败")?
            .context("未取得 WebView2 环境")?;
        let (tx, rx) = oneshot::channel();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |status, control| {
                let _ = tx.send(status.map(|_| control));
                Ok(())
            },
        ));
        unsafe {
            env.CreateCoreWebView2Controller(hwnd, &handler)
                .context("创建 WebView2 控件失败")?
        };
        let control = rx
            .await?
            .context("初始化 WebView2 控件失败")?
            .context("未取得 WebView2 控件")?;
        let panel = Self {
            parent: hwnd,
            control,
            bounds: Surface::default(),
            restore_focus: Cell::new(false),
        };
        // 初始化期间可能已切到其他应用，等待当前内容区实际绘制后再显示。
        unsafe {
            panel
                .control
                .SetIsVisible(false)
                .context("隐藏 WebView2 控件失败")?;
        }
        let port = service.port;
        let uri = HSTRING::from(format!("{}#{}", service.page(dark), service.session));
        let mut token = 0;
        unsafe {
            let view = panel
                .control
                .CoreWebView2()
                .context("获取 WebView2 视图失败")?;
            let settings = view.Settings().context("访问 WebView2 设置失败")?;
            settings
                .SetAreDevToolsEnabled(false)
                .context("关闭开发工具失败")?;
            settings
                .SetAreHostObjectsAllowed(false)
                .context("禁用宿主对象失败")?;
            settings
                .SetIsStatusBarEnabled(false)
                .context("隐藏状态栏失败")?;
            let privacy = settings.cast::<ICoreWebView2Settings4>()?;
            privacy
                .SetIsPasswordAutosaveEnabled(false)
                .context("关闭自动保存密码失败")?;
            privacy
                .SetIsGeneralAutofillEnabled(false)
                .context("关闭自动填充失败")?;
            // 禁用浏览器自己的下载和搜索快捷键，是否转发给工作台仍由网页检查输入法、弹窗与连按。
            panel
                .control
                .add_AcceleratorKeyPressed(
                    &AcceleratorKeyPressedEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            let mut key = 0;
                            args.VirtualKey(&mut key)?;
                            if (key == u32::from(VK_J.0) || key == u32::from(VK_K.0))
                                && GetKeyState(VK_CONTROL.0.into()) < 0
                                && GetKeyState(VK_SHIFT.0.into()) >= 0
                                && GetKeyState(VK_MENU.0.into()) >= 0
                                && let Ok(args) =
                                    args.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()
                            {
                                args.SetIsBrowserAcceleratorKeyEnabled(false)?;
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .context("注册工作台快捷键失败")?;
            let shortcuts = cx.clone();
            let download_surface = panel.bounds.clone();
            view.cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            save_audio(args, &cx, download_surface.clone())?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .context("注册音频导出失败")?;
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut uri = PWSTR::null();
                        args.Uri(&mut uri)?;
                        args.SetCancel(!local(&take_pwstr(uri), port))?;
                    }
                    Ok(())
                })),
                &mut token,
            )
            .context("注册页面导航限制失败")?;
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )
            .context("注册弹窗限制失败")?;
            let permission_surface = panel.bounds.clone();
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                        let mut uri = PWSTR::null();
                        args.PermissionKind(&mut kind)?;
                        args.Uri(&mut uri)?;
                        if !local(&take_pwstr(uri), port)
                            || permission_surface.get().is_none()
                            || kind != COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                        {
                            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )
            .context("注册录音权限请求失败")?;
            let message_surface = panel.bounds.clone();
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |view, args| {
                    if let Some(args) = args {
                        let mut source = PWSTR::null();
                        args.Source(&mut source)?;
                        if local(&take_pwstr(source), port) {
                            let mut message = PWSTR::null();
                            args.TryGetWebMessageAsString(&mut message)?;
                            match take_pwstr(message).as_str() {
                                "theme" => {
                                    if let Some(view) = view {
                                        send_theme(&view)?;
                                    }
                                }
                                _ if message_surface.get().is_none() => {}
                                "models" => {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(home().join("models"))
                                        .spawn();
                                }
                                key => forward_shortcut(key, &studio, window, &shortcuts),
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )
            .context("注册工作台消息失败")?;
            view.Navigate(&uri).context("打开本机工作室页面失败")?;
        }
        Ok(panel)
    }

    pub(super) fn sync_theme(&self) {
        if let Ok(view) = unsafe { self.control.CoreWebView2() } {
            let _ = send_theme(&view);
        }
    }

    pub(super) fn hide(&self, assistant: bool) {
        if !assistant {
            self.restore_focus.set(false);
        }
        if self.bounds.take().is_none() {
            return;
        }
        unsafe {
            // 隐藏 WebView2 不一定会把键盘交还给主窗口，助手输入前需显式归还。
            if GetForegroundWindow() == self.parent && IsChild(self.parent, GetFocus()).as_bool() {
                self.restore_focus.set(assistant);
                let _ = SetFocus(Some(self.parent));
            }
            let _ = self.control.SetIsVisible(false);
        }
    }

    pub(super) fn moved(&self) {
        let _ = unsafe { self.control.NotifyParentWindowPositionChanged() };
    }

    pub(super) fn place(&self, bounds: Bounds<DevicePixels>, root_focused: bool) {
        if bounds.is_empty() {
            self.hide(false);
            return;
        }
        if self.bounds.get() == Some(bounds) {
            return;
        }
        let rect = RECT {
            left: bounds.origin.x.0,
            top: bounds.origin.y.0,
            right: bounds.origin.x.0 + bounds.size.width.0,
            bottom: bounds.origin.y.0 + bounds.size.height.0,
        };
        unsafe {
            if self.control.SetBounds(rect).is_ok()
                && (self.bounds.get().is_some() || self.control.SetIsVisible(true).is_ok())
            {
                self.bounds.set(Some(bounds));
                self.moved();
                if self.restore_focus.take()
                    && root_focused
                    && GetForegroundWindow() == self.parent
                    && GetFocus() == self.parent
                {
                    let _ = self
                        .control
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
        }
    }
}

// 只有工作台外观跨过 WebView 边界。切换主题不刷新文稿、录音或播放进度。
fn send_theme(view: &ICoreWebView2) -> windows::core::Result<()> {
    let space = theme::spacing();
    let font = theme::typography();
    let appearance = serde_json::json!({
        "theme": if theme::is_dark() { "dark" } else { "light" },
        "tokens": {
            "bg": theme::bg_color(), "paper": theme::surface_color(),
            "rail": theme::rail_color(), "raised": theme::dialog_color(),
            "inset": theme::inset_color(), "selected": theme::picked_color(),
            "text": theme::fg_color(), "sub": theme::fg_secondary(), "muted": theme::fg_muted(),
            "line": theme::border_soft(), "border": theme::border(), "field-line": theme::field_border(),
            "accent": theme::accent_color(), "ink": theme::on_accent(), "focus": theme::accent_ink(),
            "hover": theme::hover_fill(), "success": theme::success_color(), "danger": theme::danger_text(),
            "blue": theme::tone(0), "green": theme::tone(1), "coral": theme::tone(2),
            "gold": theme::tone(3), "pink": theme::tone(4), "cyan": theme::tone(5),
            "radius": format!("{}px", space.radius), "corner": format!("{}px", space.radius_lg),
            "dialog-pad": format!("{}px", space.dialog_padding), "button-pad": format!("{}px", space.button_padding_x),
            "body": format!("{}px", font.body), "button": format!("{}px", font.button),
            "fast": format!("{}ms", motion::FEEDBACK), "reveal": format!("{}ms", motion::REVEAL),
            "settle": format!("{}ms", motion::SETTLE)
        }
    });
    unsafe { view.PostWebMessageAsJson(&HSTRING::from(appearance.to_string())) }
}

fn save_audio(
    args: ICoreWebView2DownloadStartingEventArgs,
    cx: &gpui::AsyncApp,
    surface: Surface,
) -> windows::core::Result<()> {
    unsafe {
        if surface.get().is_none() {
            return args.SetCancel(true);
        }
        let mut raw = PWSTR::null();
        args.ResultFilePath(&mut raw)?;
        let path = take_pwstr(raw);
        let suggested = Path::new(&path);
        if !matches!(
            suggested.extension().and_then(|s| s.to_str()),
            Some("wav" | "mp4")
        ) {
            return args.SetCancel(true);
        }
        let name = suggested
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let pending = args.GetDeferral()?;
        args.SetHandled(true)?;
        // 等待系统保存对话框时释放 WebView 回调，文件内容始终由原下载写入。
        cx.spawn(async move |cx| {
            if surface.get().is_none() {
                let _ = args.SetCancel(true);
                let _ = pending.Complete();
                return;
            }
            let folder = home().join("exports");
            let _ = std::fs::create_dir_all(&folder);
            let prompt = cx.update(|cx| cx.prompt_for_new_path(&folder, Some(&name)));
            let saved = match prompt.await {
                Ok(Ok(Some(path))) => args
                    .SetResultFilePath(&HSTRING::from(path.as_path()))
                    .is_ok(),
                _ => false,
            };
            if !saved {
                let _ = args.SetCancel(true);
            }
            let _ = pending.Complete();
        })
        .detach();
    }
    Ok(())
}

fn local(uri: &str, port: u16) -> bool {
    uri.starts_with(&format!("http://127.0.0.1:{port}/"))
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.bounds.set(None);
        let _ = unsafe { self.control.Close() };
    }
}
