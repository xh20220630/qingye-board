pub(super) mod service;
mod webview;

use super::{DesktopApp, GxboardApp, floating};
use crate::{theme::*, ui};
use gpui::{prelude::*, *};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use service::Service;
use std::time::Duration;
use webview::Panel;
use windows::Win32::Foundation::HWND;

pub(super) const TOOL: usize = 6;

#[derive(Default)]
pub(super) struct Desktop {
    view: Option<Entity<Studio>>,
    visible: bool,
}

impl Desktop {
    pub(super) fn set_visible(&mut self, visible: bool, assistant: bool, cx: &mut App) {
        self.visible = visible;
        if let Some(view) = &self.view {
            view.update(cx, |studio, _| {
                studio.visible = visible;
                if !visible && let Some(panel) = &studio.panel {
                    panel.hide(assistant);
                }
            });
        }
    }

    pub(super) fn close(&mut self, cx: &mut App) -> bool {
        self.set_visible(false, false, cx);
        self.view = None;
        true
    }
}

impl GxboardApp {
    pub(super) fn native_app_preview(app: DesktopApp, hint: &'static str) -> AnyElement {
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .bg(surface_color())
            .child(ui::desk_texture())
            .child(ui::desktop::app_icon(app, 60.))
            .child(
                div()
                    .text_color(fg_color())
                    .text_size(px(17.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child(app.name()),
            )
            .child(
                div()
                    .text_color(fg_secondary())
                    .text_size(px(13.))
                    .child(hint),
            )
            .into_any_element()
    }

    pub(crate) fn open_voice_studio(&mut self, cx: &mut Context<Self>) {
        self.open_desktop_app(DesktopApp::Voice, cx);
        self.remember("tool:voice-studio".into());
    }

    pub(super) fn render_voice_app(
        &mut self,
        _size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.desktop.active() != Some(DesktopApp::Voice) {
            return Self::native_app_preview(DesktopApp::Voice, "点击窗口回到工作室");
        }
        let desktop = &mut self.features.voice;
        let view = desktop
            .view
            .get_or_insert_with(|| cx.new(|cx| Studio::new(window, cx)));
        view.update(cx, |studio, _| {
            studio.visible = desktop.visible;
            studio.root_focused = desktop.visible
                && self.features.active_input.is_none()
                && self.focus_handle.is_focused(window);
        });
        view.clone().into_any_element()
    }
}

#[derive(Default)]
struct Studio {
    visible: bool,
    root_focused: bool,
    panel: Option<Panel>,
    service: Option<Service>,
    error: Option<String>,
    task: Option<Task<()>>,
}

impl Studio {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<gpui_component::Theme>(|studio, _| {
            if let Some(panel) = &studio.panel {
                panel.sync_theme();
            }
        })
        .detach();
        cx.observe_window_bounds(window, |studio, _, _| {
            if let Some(view) = &studio.panel {
                view.moved();
            }
        })
        .detach();
        let mut studio = Self::default();
        studio.start(window, cx);
        studio
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window)
            .ok()
            .map(|h| h.as_raw())
        else {
            self.error = Some("此功能需要 Windows WebView2。".into());
            return;
        };
        self.error = None;
        cx.notify();
        let hwnd = HWND(handle.hwnd.get() as _);
        let parent = Window::window_handle(window);
        let dark = is_dark();
        // WebView2 失败时保留已就绪的服务。重试复用同一会话，避免争抢端口或丢失音轨。
        let previous = self.service.take();
        let job = cx.background_spawn(async move {
            if let Some(mut service) = previous
                && !service.exited()
            {
                return Ok(service);
            }
            Service::start()
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let service = match job.await {
                Ok(service) => service,
                Err(error) => {
                    let _ = this.update(cx, |studio, cx| {
                        studio.error = Some(error.to_string());
                        cx.notify();
                    });
                    return;
                }
            };
            let result = Panel::load(hwnd, &service, dark, cx.clone(), parent, this.clone()).await;
            let started = this
                .update(cx, |studio, cx| {
                    studio.service = Some(service);
                    match result {
                        Ok(panel) => studio.panel = Some(panel),
                        Err(error) => studio.error = Some(format!("{error:#}")),
                    }
                    cx.notify();
                })
                .is_ok();
            if !started {
                return;
            }
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let running = this.update(cx, |studio, cx| {
                    if studio.service.as_mut().is_some_and(Service::exited) {
                        studio.panel = None;
                        studio.service = None;
                        studio.error = Some("本机语音服务已退出。请检查可用内存后重试。".into());
                        cx.notify();
                        return false;
                    }
                    true
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        }));
    }

    fn place(&self, bounds: Bounds<DevicePixels>) {
        if self.visible
            && let Some(panel) = &self.panel
        {
            panel.place(bounds, self.root_focused);
        }
    }

    fn open_browser(&mut self, cx: &mut Context<Self>) {
        if let Some(service) = &mut self.service {
            if service.exited() {
                self.service = None;
                self.error = Some("本机语音服务已退出，请重新连接。".into());
                cx.notify();
                return;
            }
            // 浏览器命令行和访问历史只包含回环地址，不携带密钥。
            cx.write_to_clipboard(ClipboardItem::new_string(service.session.clone()));
            cx.open_url(&service.page(is_dark()));
        }
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.panel.is_some() {
            return div()
                .size_full()
                .relative()
                .bg(surface_color())
                .when(!self.visible, |s| {
                    s.child(floating::hidden_surface(DesktopApp::Voice))
                })
                .child(floating::native_surface(cx, Self::place));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .bg(surface_color())
            .text_color(fg_secondary())
            .child(ui::kit_icon("audio-lines", 36., fg_color()))
            .child(
                self.error
                    .clone()
                    .unwrap_or_else(|| "正在连接本机语音服务…".into()),
            )
            .when(self.error.is_some() && self.service.is_some(), |s| {
                s.child(
                    div().text_sm().child(
                        "本机服务已就绪。可在浏览器中粘贴临时密钥连接，使用期间请保留此窗口。",
                    ),
                )
            })
            .when(self.error.is_some(), |s| {
                let online = self.service.is_some();
                s.child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .child(
                            ui::action_button("voice-retry", "refresh-cw", "重新连接", !online)
                                .on_click(
                                    cx.listener(|studio, _, window, cx| studio.start(window, cx)),
                                ),
                        )
                        .when(online, |row| {
                            row.child(
                                ui::action_button(
                                    "voice-browser",
                                    "external-link",
                                    "复制临时密钥并打开浏览器",
                                    true,
                                )
                                .on_click(cx.listener(|studio, _, _, cx| studio.open_browser(cx))),
                            )
                        }),
                )
            })
    }
}

#[cfg(all(test, feature = "workspace-tests"))]
mod tests {
    use super::{DesktopApp, GxboardApp, webview};
    use gpui::{AppContext, TestAppContext, VisualTestContext, px, size};
    #[gpui::test]
    fn voice_shortcuts_hide_and_restore_the_same_studio(cx: &mut TestAppContext) {
        use crate::app::PersistentState;
        use gpui_component::{Root, WindowExt};

        cx.update(|app| {
            gpui_component::init(app);
            crate::theme::sync_components(app);
            app.set_reduce_motion(true);
        });
        let board = cx.new(|cx| {
            let mut app =
                GxboardApp::from_workspace(PersistentState::default(), Default::default(), cx);
            app.open_desktop_app(DesktopApp::Voice, cx);
            app
        });
        let (_, cx) = cx.add_window_view(|w, cx| Root::new(board.clone(), w, cx));
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, app| window.simulate_next_frame(app));
            cx.run_until_parked();
            cx.update(|window, app| window.draw(app).clear(app));
        };
        cx.simulate_resize(size(px(1200.), px(800.)));
        draw(cx);
        let studio = board.read_with(cx, |app, _| app.features.voice.view.clone().unwrap());
        assert!(studio.read_with(cx, |s, _| s.visible));
        assert!(webview::shortcut("jk").is_none());
        for (key, close) in [("j", "ctrl-j"), ("k", "escape")] {
            cx.update(|w, app| w.dispatch_keystroke(webview::shortcut(key).unwrap(), app));
            draw(cx);
            assert!(!studio.read_with(cx, |s, _| s.visible));
            board.read_with(cx, |app, _| {
                assert_eq!(app.features.assistant.visible, key == "j");
                assert_eq!(app.features.studio.palette, key == "k");
            });
            assert!(cx.update(|w, app| w.focused_input(app).is_some()));
            cx.simulate_keystrokes(close);
            draw(cx);
            assert!(studio.read_with(cx, |s, _| s.visible));
            if key == "j" {
                assert!(studio.read_with(cx, |s, _| s.root_focused));
            }
        }
    }
}
