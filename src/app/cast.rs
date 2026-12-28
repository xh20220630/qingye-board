use super::GxboardApp;
use crate::{theme::*, ui};
use gpui::{prelude::*, *};
use qingye_cast::{Receiver, Snapshot};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ptr::null_mut, sync::Arc, time::Duration};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};

pub(super) const TOOL: usize = 7;
const BAR: f32 = 64.;
#[derive(Default)]
pub(super) struct Desktop {
    opening: bool,
    window: Option<AnyWindowHandle>,
}

impl GxboardApp {
    pub(crate) fn open_cast(&mut self, cx: &mut Context<Self>) {
        self.features.studio.palette = false;
        let state = &mut self.features.cast;
        if state.opening
            || state.window.is_some_and(|handle| {
                handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            })
        {
            cx.notify();
            return;
        }
        state.opening = true;
        let mut extent = size(px(960.), px(650.));
        if let Some(display) = cx.primary_display() {
            let available = display.visible_bounds().size;
            extent.width = extent.width.min((available.width - px(40.)).max(px(700.)));
            extent.height = extent
                .height
                .min((available.height - px(64.)).max(px(510.)));
        }
        let bounds = Bounds::centered(None, extent, cx);
        let pending = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(700.), px(510.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("青野投屏".into()),
                    appears_transparent: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Panel::new(window, cx));
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            },
        );
        cx.spawn(async move |this, cx| {
            let result = pending.await;
            let _ = this.update(cx, |app, cx| {
                app.features.cast.opening = false;
                match result {
                    Ok(handle) => {
                        app.features.cast.window = Some(handle.into());
                        app.remember("tool:cast".into());
                    }
                    Err(e) => app.set_toast(format!("打开投屏失败 · {e}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[derive(Default)]
struct Panel {
    parent: isize,
    child: isize,
    receiver: Option<Receiver>,
    view: Snapshot,
    qr: Option<Arc<Image>>,
    error: Option<String>,
    confirm: bool,
    natural: bool,
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parent = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let mut panel = Self::default();
        panel.parent = parent;
        panel.start();
        cx.observe_window_bounds(window, |panel, window, _| {
            panel.layout(window.scale_factor())
        })
        .detach();
        let handle = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    if handle
                        .update_in(cx, |panel, window, cx| {
                            let Some(server) = &panel.receiver else {
                                return;
                            };
                            let snapshot = server.snapshot();
                            if snapshot != panel.view {
                                if snapshot.qr != panel.view.qr {
                                    panel.qr = qr_image(&snapshot.qr);
                                }
                                if snapshot.phone != panel.view.phone {
                                    panel.confirm = false;
                                }
                                panel.view = snapshot;
                                panel.layout(window.scale_factor());
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        panel
    }
    fn start(&mut self) {
        self.error = None;
        if self.parent != 0 && self.child == 0 {
            self.child = unsafe {
                CreateWindowExW(
                    0,
                    windows_sys::w!("STATIC"),
                    std::ptr::null(),
                    WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
                    0,
                    0,
                    1,
                    1,
                    self.parent as _,
                    null_mut(),
                    null_mut(),
                    std::ptr::null(),
                ) as isize
            };
        }
        if self.child == 0 {
            self.error = Some("无法创建 Windows 视频窗口".into());
            return;
        }
        let dir = crate::store::PersistentState::store_dir().join("cast");
        match Receiver::listen(
            self.child,
            dir.join("devices.bin"),
            crate::secrets::transform,
        ) {
            Ok(server) => {
                self.view = server.snapshot();
                self.qr = qr_image(&self.view.qr);
                server.set_enhancement(!self.natural);
                self.receiver = Some(server)
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    fn layout(&self, scale: f32) {
        if self.child == 0 {
            return;
        }
        unsafe {
            let mut rect = RECT::default();
            if self.view.phone.is_some() && GetClientRect(self.parent as _, &mut rect) != 0 {
                let top = (BAR * scale).round() as i32;
                SetWindowPos(
                    self.child as _,
                    HWND_TOP,
                    0,
                    top,
                    rect.right,
                    (rect.bottom - top).max(1),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                ShowWindow(self.child as _, SW_HIDE);
            }
        }
    }
    fn clear(&mut self, cx: &mut Context<Self>) {
        if let Some(receiver) = &self.receiver {
            self.error = receiver.forget().err().map(|e| e.to_string());
        }
        self.confirm = false;
        cx.notify()
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.receiver.take();
        if self.child != 0 {
            unsafe {
                DestroyWindow(self.child as _);
            }
        }
    }
}

fn qr_image(payload: &str) -> Option<Arc<Image>> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let side = (code.width() + 8) * 6;
    let image = ::image::GrayImage::from_fn(side as u32, side as u32, |x, y| {
        let x = (x / 6) as usize;
        let y = (y / 6) as usize;
        let dark = x >= 4
            && y >= 4
            && x < code.width() + 4
            && y < code.width() + 4
            && code[(x - 4, y - 4)] == qrcode::Color::Dark;
        ::image::Luma([if dark { 0 } else { 255 }])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, ::image::ImageFormat::Png).ok()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        bytes.into_inner(),
    )))
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = &self.view;
        let active = view.phone.is_some();
        let narrow = window.viewport_size().width < px(810.);
        let wide = window.viewport_size().width >= px(1020.);
        let title = if !active {
            view.name.clone()
        } else if view.format.is_empty() {
            "正在接收手机画面…".into()
        } else {
            let mobile = view
                .encoded
                .map(|fps| format!("编码 {fps}  ·  "))
                .unwrap_or_default();
            let dimensions = if wide {
                view.format.as_str()
            } else {
                view.format.split(" · ").next().unwrap_or_default()
            };
            format!(
                "{dimensions}    {mobile}接收 {}  ·  显示 {} FPS",
                view.received, view.fps
            )
        };
        let detail = if wide && view.encoded.is_some() {
            format!(
                "手机 {} Hz  ·  虚拟屏 {} Hz  ·  {:.1} Mbps  ·  已修复 {} 包  ·  未恢复 {} 包",
                view.phone_hz, view.capture_hz, view.mbps, view.repaired, view.lost
            )
        } else {
            format!(
                "{:.1} Mbps  ·  已修复 {} 包  ·  未恢复 {} 包",
                view.mbps, view.repaired, view.lost
            )
        };
        let bar = div()
            .w_full()
            .h(px(BAR))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(20.))
            .bg(surface_color())
            .border_b_1()
            .border_color(border_soft())
            .child(ui::kit_icon("cast", 22., fg_color()))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .max_w(px(if narrow { 92. } else { 164. }))
                    .truncate()
                    .child(view.phone.clone().unwrap_or_else(|| "青野投屏".into())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(fg_secondary())
                            .child(title),
                    )
                    .when(active && !view.format.is_empty(), |col| {
                        col.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(fg_muted())
                                .child(detail),
                        )
                    }),
            )
            .when(active, |bar| {
                let label = if self.natural {
                    "开启清晰增强"
                } else if !view.enhanced && !view.format.is_empty() {
                    "显卡未启用增强，当前使用标准缩放"
                } else {
                    "关闭清晰增强"
                };
                bar.child(
                    ui::mini(
                        "cast-sharp",
                        if self.natural { "image" } else { "sparkles" },
                        label,
                    )
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.natural = !panel.natural;
                        if let Some(r) = &panel.receiver {
                            r.set_enhancement(!panel.natural)
                        }
                        cx.notify();
                    })),
                )
                .child(
                    ui::mini("cast-full", "maximize", "切换全屏")
                        .on_click(cx.listener(|_, _, w, _| w.toggle_fullscreen())),
                )
                .child(
                    ui::action_button("cast-stop", "unplug", "断开投屏", true).on_click(
                        cx.listener(|panel, _, _, _| {
                            if let Some(r) = &panel.receiver {
                                r.disconnect()
                            }
                        }),
                    ),
                )
            });
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(fg_color())
            .bg(rail_color())
            .child(bar);
        if active {
            return page.bg(rgb(0x101112)).into_any_element();
        }
        let error = self
            .error
            .as_deref()
            .or_else(|| view.error.then_some(view.notice.as_str()));
        let body = div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.));
        let refresh = ui::action_button(
            "cast-refresh",
            "refresh-cw",
            if self.receiver.is_none() {
                "重新启动"
            } else {
                "刷新配对码"
            },
            false,
        )
        .on_click(cx.listener(|panel, _, _, cx| {
            panel.error = None;
            if let Some(r) = &panel.receiver {
                if let Err(e) = r.refresh() {
                    panel.error = Some(e.to_string())
                }
            } else {
                panel.start()
            }
            cx.notify();
        }));
        if self.receiver.is_none() || view.addresses.is_empty() {
            return page
                .child(
                    body.child(ui::kit_icon("wifi-off", 38., fg_secondary()))
                        .child(
                            error
                                .unwrap_or("未检测到局域网地址，请连接 Wi-Fi 或网线后重试。")
                                .to_owned(),
                        )
                        .child(refresh),
                )
                .into_any_element();
        }
        let size = if narrow { 220. } else { 246. };
        let qr = div()
            .size(px(size))
            .rounded(px(14.))
            .bg(rgb(0xffffff))
            .overflow_hidden()
            .when_some(self.qr.clone(), |card, image| {
                card.child(img(image).size_full())
            });
        let count = view.addresses.split(',').count();
        let network = if count > 1 {
            format!("局域网直连 · 已检测到 {count} 个本机地址")
        } else {
            view.addresses.clone()
        };
        let mut info=div().flex().flex_col().w(px(if narrow{336.}else{394.})).gap(px(14.))
            .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child("把手机画面投到这台电脑"))
            .child(div().text_sm().line_height(px(24.)).text_color(fg_secondary())
                .child("手机和电脑连入同一局域网，打开安卓版「青野投屏」，选择「扫码配对」。已配对的手机可直接选择这台电脑。"))
            .child(div().flex().items_center().gap(px(6.)).child(ui::kit_icon("wifi",16.,fg_secondary()))
                .child(div().flex_1().truncate().text_sm().child(network)))
            .child(div().text_sm().text_color(fg_muted()).child("二维码 2 分钟后自动更新，关闭窗口即停止接收。"));
        if self.confirm {
            info = info
                .child(
                    div()
                        .text_sm()
                        .child("解除所有手机配对？再次连接需要重新扫码。"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            ui::action_button("cast-cancel", "x", "取消", false).on_click(
                                cx.listener(|panel, _, _, cx| {
                                    panel.confirm = false;
                                    cx.notify()
                                }),
                            ),
                        )
                        .child(
                            ui::action_button("cast-forget", "unlink", "确认解除", true)
                                .on_click(cx.listener(|panel, _, _, cx| panel.clear(cx))),
                        ),
                );
        } else {
            info = info.child(div().flex().gap(px(8.)).child(refresh).when(
                !view.paired.is_empty(),
                |row| {
                    row.child(
                        ui::action_button("cast-unlink", "unlink", "解除配对", false).on_click(
                            cx.listener(|panel, _, _, cx| {
                                panel.confirm = true;
                                cx.notify()
                            }),
                        ),
                    )
                },
            ));
        }
        page.child(
            body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(if narrow { 22. } else { 38. }))
                    .child(qr)
                    .child(info),
            )
            .when(!view.paired.is_empty(), |s| {
                s.child(
                    div()
                        .text_sm()
                        .truncate()
                        .max_w(px(580.))
                        .text_color(fg_secondary())
                        .child(format!("已配对   {}", view.paired.join("  ·  "))),
                )
            })
            .when(error.is_some() || !view.notice.is_empty(), |s| {
                s.child(
                    div()
                        .max_w(px(610.))
                        .text_sm()
                        .text_color(if error.is_some() {
                            danger_text()
                        } else {
                            fg_secondary()
                        })
                        .child(error.unwrap_or(&view.notice).to_owned()),
                )
            }),
        )
        .into_any_element()
    }
}
