mod devices;

use super::{DesktopApp, GxboardApp, floating};
use crate::{theme::*, ui};
use gpui::{prelude::*, *};
use qingye_cast::{Phase, Receiver, Scale, Snapshot};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::Cell,
    ptr::null_mut,
    sync::Arc,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::POINT, Graphics::Gdi::ScreenToClient, UI::WindowsAndMessaging::*,
};

pub(super) const TOOL: usize = 7;
const BAR: f32 = 54.;
const METRICS: f32 = 64.;
const PICTURE: f32 = 52.;

#[derive(Default)]
pub(super) struct Desktop {
    view: Option<Entity<Panel>>,
    visible: bool,
}

impl Desktop {
    pub(super) fn set_visible(&mut self, visible: bool, cx: &mut App) {
        self.visible = visible;
        if let Some(view) = &self.view {
            view.update(cx, |panel, _| {
                panel.visible = visible;
                if !visible {
                    panel.hide_video();
                    panel.inbox.revealed = false;
                }
            });
        }
    }

    pub(super) fn close(&mut self, cx: &mut App) -> bool {
        self.set_visible(false, cx);
        self.view = None;
        true
    }
}

impl GxboardApp {
    pub(crate) fn open_cast(&mut self, cx: &mut Context<Self>) {
        self.open_desktop_app(DesktopApp::Cast, cx);
        self.remember("tool:cast".into());
    }

    pub(super) fn render_cast_app(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.desktop.active() != Some(DesktopApp::Cast) {
            return Self::native_app_preview(DesktopApp::Cast, "点击窗口查看设备");
        }
        let desktop = &mut self.features.cast;
        let view = desktop.view.get_or_insert_with(|| {
            let owner = cx.weak_entity();
            cx.new(|cx| Panel::new(owner, window, cx))
        });
        view.update(cx, |panel, cx| {
            panel.visible = desktop.visible;
            panel.viewport = size;
            panel.maximized = self.desktop.maximized(DesktopApp::Cast);
            if !panel.maximized {
                panel.hide_bar = false;
            }
            if panel.visible
                && let Some(focus) = &panel.focus
                && self.focus_handle.is_focused(window)
            {
                window.focus(focus, cx);
            }
        });
        view.clone().into_any_element()
    }
}

#[derive(Default)]
struct Panel {
    owner: Option<WeakEntity<GxboardApp>>,
    visible: bool,
    maximized: bool,
    viewport: Size<Pixels>,
    video: Cell<Option<Bounds<DevicePixels>>>,
    parent: isize,
    child: isize,
    receiver: Option<Receiver>,
    view: Snapshot,
    qr: Option<Arc<Image>>,
    error: Option<String>,
    confirm: bool,
    scale: Scale,
    center: bool,
    tune: bool,
    hide_bar: bool,
    show_code: bool,
    details: bool,
    focus: Option<FocusHandle>,
    inbox: devices::Inbox,
}

impl Panel {
    fn new(owner: WeakEntity<GxboardApp>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let parent = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let mut panel = Self::default();
        panel.parent = parent;
        panel.owner = Some(owner);
        let mut args = std::env::args_os().skip(1);
        if args.next().is_some_and(|arg| arg == "--cast") {
            for arg in args {
                if arg == "--4k" {
                    panel.scale = Scale::Uhd;
                } else if arg == "--stats" {
                    panel.details = true;
                }
            }
        }
        let focus = cx.focus_handle();
        panel.focus = Some(focus);
        panel.start();
        let handle = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                let mut last_hover = Instant::now();
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    let result = cx.update(|window, cx| {
                        handle.update(cx, |panel, cx| {
                            if panel.inbox.revealed && !window.is_window_active() {
                                panel.inbox.revealed = false;
                                cx.notify();
                            }
                            let hidden = panel.fullscreen_video(window, &mut last_hover);
                            if hidden != panel.hide_bar {
                                panel.hide_bar = hidden;
                                cx.notify();
                            }
                            let Some(server) = &panel.receiver else {
                                return;
                            };
                            let mut snapshot = server.snapshot();
                            if !panel.show_code && !snapshot.paired.is_empty() {
                                snapshot.expires_in = 0;
                            }
                            if snapshot != panel.view {
                                if snapshot.phase == Phase::Idle && panel.view.phase != Phase::Idle
                                {
                                    panel.center = false;
                                    panel.tune = false;
                                    server.set_output(panel.scale, false);
                                }
                                if snapshot.qr != panel.view.qr {
                                    panel.qr = None;
                                }
                                if snapshot.phone != panel.view.phone
                                    || snapshot.credential_count != panel.view.credential_count
                                {
                                    panel.inbox.reconcile(
                                        &snapshot.devices,
                                        panel.show_code.then_some(&panel.view.devices),
                                    );
                                    panel.confirm = false;
                                    panel.show_code = false;
                                    if snapshot.phone != panel.view.phone {
                                        panel.inbox.open_in_cast = false;
                                        panel.inbox.revealed = false;
                                    }
                                }
                                if panel.view.phase != snapshot.phase
                                    || panel.view.phone != snapshot.phone
                                {
                                    panel.hide_bar = false;
                                    last_hover = Instant::now();
                                    if snapshot.phase != Phase::Live {
                                        panel.hide_video();
                                    }
                                }
                                panel.view = snapshot;
                                cx.notify();
                            }
                        })
                    });
                    if !matches!(result, Ok(Ok(()))) {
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
                    // 视频子窗口只绘制画面，焦点与快捷键始终留给 GPUI。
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
                self.qr = None;
                server.set_output(self.scale, self.center);
                self.receiver = Some(server)
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    fn fullscreen_video(&self, window: &Window, last_hover: &mut Instant) -> bool {
        if !self.visible
            || !self.maximized
            || self.view.phase != Phase::Live
            || self.inbox.open_in_cast
            || self.tune
            || self.details
        {
            *last_hover = Instant::now();
            return false;
        }
        let Some(bounds) = self.video.get() else {
            *last_hover = Instant::now();
            return false;
        };
        let mut cursor = POINT::default();
        let top = bounds.origin.y.0;
        let bar = (BAR * window.scale_factor()).ceil() as i32;
        let hot_zone = if self.hide_bar {
            top..top + (8. * window.scale_factor()).ceil() as i32
        } else {
            top - bar..top
        };
        let at_top = unsafe {
            GetCursorPos(&mut cursor) != 0
                && ScreenToClient(self.parent as _, &mut cursor) != 0
                && (bounds.origin.x.0..bounds.origin.x.0 + bounds.size.width.0).contains(&cursor.x)
                && hot_zone.contains(&cursor.y)
        };
        if at_top {
            *last_hover = Instant::now();
        }
        last_hover.elapsed() >= Duration::from_millis(1400)
    }

    fn toggle_zoom(&mut self, cx: &mut Context<Self>) {
        self.tune = false;
        self.details = false;
        self.hide_bar = false;
        if let Some(owner) = &self.owner {
            let _ = owner.update(cx, |app, cx| app.toggle_desktop_zoom(cx));
        }
    }

    fn hide_video(&self) {
        if self.video.take().is_some() {
            unsafe {
                ShowWindow(self.child as _, SW_HIDE);
            }
        }
    }

    fn place_video(&self, bounds: Bounds<DevicePixels>) {
        if !self.visible
            || self.inbox.open_in_cast
            || bounds.is_empty()
            || self.view.phase != Phase::Live
        {
            self.hide_video();
            return;
        }
        if self.child == 0 || self.video.get() == Some(bounds) {
            return;
        }
        let placed = unsafe {
            SetWindowPos(
                self.child as _,
                HWND_TOP,
                bounds.origin.x.0,
                bounds.origin.y.0,
                bounds.size.width.0,
                bounds.size.height.0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        if placed != 0 {
            self.video.set(Some(bounds));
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

fn scene(width: f32) -> Img {
    static SCENE: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    img(SCENE
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../../packages/qingye-cast/art/cast.svg").to_vec(),
            ))
        })
        .clone())
    .w(px(width))
    .h(px(width / 2.))
    .flex_none()
    .object_fit(ObjectFit::Contain)
}

fn row() -> Div {
    div().flex().items_center().gap(px(8.)).min_w_0()
}

fn label(text: impl Into<SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(color)
        .child(text.into())
}

fn indicator(text: &'static str, color: Rgba) -> Div {
    row()
        .child(div().size(px(7.)).rounded_full().bg(color))
        .child(label(text, 13., color).font_weight(FontWeight::MEDIUM))
}

impl Panel {
    fn top(&self, cx: &mut Context<Self>) -> Div {
        let view = &self.view;
        let connected = view.phone.is_some();
        let live = view.phase == Phase::Live;
        let compact = self.viewport.width < px(810.);
        let maximized = self.maximized;
        let (status, color) = match view.phase {
            Phase::Starting => ("连接中", fg_secondary()),
            Phase::Buffering => ("正在缓冲", warning_text()),
            Phase::Reconnecting => ("正在重连", warning_text()),
            Phase::Live => ("投屏中", success_text_color()),
            Phase::Idle if self.receiver.is_none() || view.addresses.is_empty() => {
                ("接收不可用", danger_text())
            }
            Phase::Idle => ("可被发现", success_text_color()),
        };
        let mut bar = row()
            .w_full()
            .flex_none()
            .h(px(BAR))
            .px(px(if compact { 14. } else { 22. }))
            .gap(px(if compact { 8. } else { 14. }))
            .border_b_1()
            .border_color(border_soft())
            .bg(rail_color())
            .child(
                row()
                    .gap(px(10.))
                    .child(ui::kit_icon(
                        if connected { "smartphone" } else { "cast" },
                        19.,
                        fg_color(),
                    ))
                    .child(
                        label(
                            view.phone.clone().unwrap_or_else(|| "青野设备".into()),
                            16.,
                            fg_color(),
                        )
                        .max_w(px(if compact { 108. } else { 220. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                    ),
            );
        if connected {
            bar = bar.child(indicator(status, color));
            if live {
                let fps = if view.sampled {
                    format!("{} FPS", view.fps)
                } else {
                    "统计中".into()
                };
                let size = view
                    .format
                    .split(" · ")
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                bar = bar
                    .child(div().h(px(16.)).w(px(1.)).bg(border()))
                    .child(label(size, 13., fg_secondary()).truncate())
                    .child(
                        label(fps, 14., fg_color())
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_none(),
                    );
            }
        }
        bar = bar.child(div().flex_1());
        if !connected {
            bar = bar.child(indicator(status, color));
        }
        let mut tools = row().flex_none().gap(px(4.));
        if connected {
            let label = if self.inbox.open_in_cast {
                "返回投屏"
            } else if view.devices.iter().any(|d| d.pending) {
                "待接收"
            } else {
                "设备"
            };
            tools = tools.child(
                ui::action_button(
                    "cast-devices",
                    if self.inbox.open_in_cast {
                        "cast"
                    } else {
                        "smartphone"
                    },
                    label,
                    false,
                )
                .h(px(32.))
                .on_click(cx.listener(|panel, _, _, cx| {
                    panel.inbox.open_in_cast = !panel.inbox.open_in_cast;
                    panel.inbox.revealed = false;
                    panel.inbox.remove = None;
                    panel.tune = false;
                    panel.hide_video();
                    cx.notify();
                })),
            );
        }
        if live && !self.inbox.open_in_cast {
            let mode = match self.scale {
                Scale::Standard => "标准",
                _ if !view.enhanced => "标准缩放",
                Scale::Automatic => "自动超分",
                Scale::Qhd => "2K 超分",
                Scale::Uhd => "4K 超分",
            };
            tools = tools
                .child(
                    ui::mini(
                        "cast-stats",
                        "activity",
                        if self.details {
                            "收起性能数据"
                        } else {
                            "查看性能数据"
                        },
                    )
                    .when(self.details && !self.tune, |b| b.bg(border_soft()))
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.details = panel.tune || !panel.details;
                        panel.tune = false;
                        cx.notify();
                    })),
                )
                .child(
                    (if compact {
                        ui::mini("cast-picture", "sparkles", "调整超分与画面范围")
                    } else {
                        ui::action_button("cast-picture", "sparkles", mode, false)
                            .h(px(32.))
                            .px(px(10.))
                            .text_size(px(13.))
                    })
                    .when(self.tune, |b| b.bg(border_soft()))
                    .tooltip("调整电脑端超分和画面范围")
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.tune = !panel.tune;
                        cx.notify();
                    })),
                );
        }
        tools = tools.child(
            ui::mini(
                "cast-full",
                if maximized { "minimize" } else { "maximize" },
                if maximized {
                    "还原窗口 · Esc"
                } else {
                    "最大化窗口"
                },
            )
            .on_click(cx.listener(|panel, _, _, cx| panel.toggle_zoom(cx))),
        );
        bar = bar.child(tools);
        if connected {
            bar = bar.child(
                ui::action_button(
                    "cast-stop",
                    "unplug",
                    if view.phase == Phase::Reconnecting {
                        "取消重连"
                    } else {
                        "结束投屏"
                    },
                    true,
                )
                .h(px(34.))
                .on_click(cx.listener(|panel, _, _, _| {
                    if let Some(r) = &panel.receiver {
                        r.disconnect()
                    }
                })),
            );
        }
        bar
    }

    fn picture(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = row()
            .w_full()
            .h(px(PICTURE))
            .flex_none()
            .px(px(14.))
            .gap(px(5.))
            .bg(surface_color())
            .border_b_1()
            .border_color(border_soft());
        for (id, name, icon, value, hint) in [
            (
                "cast-standard",
                "标准",
                "image",
                Scale::Standard,
                "使用显卡标准缩放",
            ),
            (
                "cast-auto",
                "自动",
                "sparkles",
                Scale::Automatic,
                "根据显示器分辨率自动选择处理尺寸",
            ),
            (
                "cast-qhd",
                "2K",
                "monitor",
                Scale::Qhd,
                "在 2560 × 1440 范围内按比例重建",
            ),
            (
                "cast-uhd",
                "4K",
                "monitor",
                Scale::Uhd,
                "在 3840 × 2160 范围内按比例重建，显卡负载更高",
            ),
        ] {
            bar = bar.child(
                ui::action_button(id, icon, name, self.scale == value)
                    .h(px(32.))
                    .px(px(9.))
                    .text_size(px(13.))
                    .tooltip(hint)
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.scale = value;
                        if let Some(r) = &panel.receiver {
                            r.set_output(value, panel.center)
                        }
                        cx.notify()
                    })),
            );
        }
        bar = bar
            .child(div().w(px(1.)).h(px(16.)).mx(px(6.)).bg(border()))
            .child(
                ui::action_button(
                    "cast-crop",
                    if self.center { "minimize" } else { "maximize" },
                    if self.center {
                        "恢复整屏"
                    } else {
                        "放大中间视频"
                    },
                    false,
                )
                .h(px(32.))
                .px(px(10.))
                .text_size(px(13.))
                .tooltip("只放大画面中央的 16∶9 区域，边缘会裁切")
                .on_click(cx.listener(|panel, _, _, cx| {
                    panel.center = !panel.center;
                    if let Some(r) = &panel.receiver {
                        r.set_output(panel.scale, panel.center)
                    }
                    cx.notify()
                })),
            )
            .child(div().flex_1());
        let [w, h] = self.view.render_size;
        let [dw, dh] = self.view.display_size;
        let text = if !self.view.enhanced && self.scale != Scale::Standard {
            "已回退到标准缩放".into()
        } else if self.view.enhanced && self.viewport.width >= px(840.) {
            format!("处理 {w} × {h}    显示 {dw} × {dh}")
        } else if self.view.enhanced {
            format!("处理 {w} × {h}")
        } else {
            format!("显示 {dw} × {dh}")
        };
        bar.child(label(text, 13., fg_secondary()).truncate())
            .child(
                ui::mini("cast-tune-close", "x", "收起画面设置").on_click(cx.listener(
                    |panel, _, _, cx| {
                        panel.tune = false;
                        cx.notify()
                    },
                )),
            )
    }

    fn metrics(&self) -> Div {
        let v = &self.view;
        let wide = self.viewport.width >= px(940.);
        let strip = div()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(5.))
            .flex_none()
            .w_full()
            .h(px(METRICS))
            .px(px(18.))
            .border_b_1()
            .border_color(border_soft())
            .bg(surface_color());
        if !v.sampled {
            return strip.child(label("正在采集性能数据…", 13., fg_secondary()));
        }
        let mut path = vec![];
        if let Some(fps) = v.encoded {
            path.push(format!("编码 {fps}"));
        }
        if let Some(flow) = v.flow {
            path.push(format!("发出 {}", flow.sent));
        }
        path.push(format!("接收 {}", v.received));
        path.push(format!("显示 {} FPS", v.fps));

        let mut source = vec![];
        if let Some((_, limit)) = v.format.split_once(" · ") {
            source.push(limit.to_owned());
        }
        if v.phone_hz > 0 {
            source.push(format!("手机 {} Hz", v.phone_hz));
        }
        if v.capture_hz > 0 {
            source.push(format!("虚拟屏 {} Hz", v.capture_hz));
        }
        let mut pipeline = vec![];
        if let Some(flow) = v.flow {
            if let Some(ms) = flow.rtt_ms {
                pipeline.push(format!("往返 {ms} ms"));
            }
            if flow.tier == 5 {
                pipeline.push("温控限帧".to_string());
            } else if flow.tier > 0 && wide {
                pipeline.push("网络降档".to_string());
            }
            if wide {
                pipeline.push(format!("手机排队峰值 {} ms", flow.peak_ms));
                pipeline.push(format!("发送前丢弃 {} 帧", flow.dropped));
            } else {
                pipeline.push(format!("排队峰值 {} ms", flow.peak_ms));
                pipeline.push(format!("丢弃 {} 帧", flow.dropped));
            }
        }
        if v.skipped > 0 {
            pipeline.push(format!("电脑跳过 {} 帧", v.skipped));
        }
        let gpu = match (v.enhanced, v.gpu_us) {
            (false, _) => "标准缩放".to_owned(),
            (true, 0) => "超分 GPU —".to_owned(),
            (true, us) => format!(
                "超分 GPU {:.2} ms{}",
                us as f32 / 1000.,
                if v.gpu_fast { " · 轻量" } else { "" }
            ),
        };
        let rates = row()
            .w_full()
            .child(
                label(path.join("   →   "), 13., fg_color())
                    .font_weight(FontWeight::MEDIUM)
                    .flex_none(),
            )
            .child(div().flex_1())
            .when(wide, |r| {
                r.child(label(source.join("    "), 12., fg_secondary()).truncate())
            })
            .child(label(format!("{:.1} Mbps", v.mbps), 13., fg_secondary()).flex_none());
        let network = if wide {
            format!("请求补发 {} 包    校验修复 {} 包", v.retries, v.repaired)
        } else {
            format!("补发请求 {}    修复 {}", v.retries, v.repaired)
        };
        let status = row()
            .w_full()
            .child(
                label(
                    gpu,
                    12.,
                    if v.gpu_fast {
                        warning_text()
                    } else {
                        fg_color()
                    },
                )
                .flex_none(),
            )
            .child(div().mx(px(3.)).w(px(1.)).h(px(12.)).bg(border()))
            .child(label(pipeline.join("    "), 12., fg_secondary()).truncate())
            .child(div().flex_1())
            .child(label(network, 12., fg_secondary()).flex_none())
            .child(
                label(
                    format!("未恢复 {} 包", v.lost),
                    12.,
                    if v.lost == 0 {
                        fg_secondary()
                    } else {
                        warning_text()
                    },
                )
                .flex_none(),
            );
        strip.child(rates).child(status)
    }

    fn refresh(&self, retry: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        ui::action_button(
            "cast-refresh",
            "refresh-cw",
            if retry { "重试" } else { "刷新二维码" },
            retry,
        )
        .on_click(cx.listener(|panel, _, _, cx| {
            panel.error = None;
            if let Some(server) = &panel.receiver {
                if let Err(e) = server.refresh() {
                    panel.error = Some(e.to_string())
                }
            } else {
                panel.start()
            }
            cx.notify();
        }))
    }

    fn pairing(&self, cx: &mut Context<Self>) -> Div {
        let size = self.viewport;
        let scale = (f32::from(size.width) / 990.)
            .min(f32::from(size.height) / 650.)
            .clamp(0.81, 1.42);
        let code = (248. * scale).round();
        let remaining = self.view.expires_in;
        let short = size.height < px(565.);
        let left = div()
            .flex()
            .flex_col()
            .items_center()
            .w(px(388. * scale))
            .gap(px(if short { 8. } else { 15. }))
            .child(scene(if short { 274. } else { 362. * scale }))
            .child(
                label("扫码连接这台电脑", (26. * scale).max(22.), fg_color())
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.))
                    .child(label(
                        "手机与电脑连接同一局域网",
                        (15. * scale).max(14.),
                        fg_secondary(),
                    ))
                    .child(label(
                        "打开「青野设备」，点「扫码配对」",
                        (15. * scale).max(14.),
                        fg_secondary(),
                    )),
            );
        let mut right = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .child(
                div()
                    .size(px(code))
                    .rounded(px(16.))
                    .overflow_hidden()
                    .bg(rgb(0xffffff))
                    .when_some(self.qr.clone(), |d, q| d.child(img(q).size_full())),
            )
            .child(
                row()
                    .child(ui::kit_icon("clock", 15., fg_secondary()))
                    .child(label(
                        format!("{:02}:{:02} 后自动更新", remaining / 60, remaining % 60),
                        13.,
                        fg_secondary(),
                    )),
            );
        if self.view.paired.is_empty() {
            right = right.child(self.refresh(false, cx));
        } else {
            right = right.child(
                row()
                    .child(
                        ui::action_button("cast-back", "arrow-left", "返回", false).on_click(
                            cx.listener(|panel, _, _, cx| {
                                panel.show_code = false;
                                cx.notify()
                            }),
                        ),
                    )
                    .child(self.refresh(false, cx)),
            );
        }
        row()
            .justify_center()
            .gap(px(54. * scale))
            .child(left)
            .child(right)
    }

    fn waiting(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.view;
        let size = self.viewport;
        let scale = (f32::from(size.width) / 990.)
            .min(f32::from(size.height) / 650.)
            .clamp(0.75, 1.52);
        let no_link = self.receiver.is_none() || v.addresses.is_empty();
        let (title, hint) = match v.phase {
            Phase::Reconnecting => (
                "正在重新连接",
                "请保持手机联网，恢复后会自动继续投屏。".to_owned(),
            ),
            Phase::Buffering => ("正在恢复画面", "连接仍在，正在请求新的画面。".to_owned()),
            Phase::Starting => ("正在接收画面", "已连接手机，正在准备第一帧。".to_owned()),
            _ => (
                "暂时无法连接设备",
                self.error
                    .clone()
                    .unwrap_or_else(|| "请连接 Wi-Fi 或网线，再重新检测。".into()),
            ),
        };
        let mut body = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12. * scale))
            .max_w(px(670. * scale))
            .child(scene(408. * scale))
            .child(
                label(title, (28. * scale).max(23.), fg_color())
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(6. * scale)),
            )
            .child(
                label(
                    hint,
                    (15. * scale).max(14.),
                    if v.error || no_link {
                        warning_text()
                    } else {
                        fg_secondary()
                    },
                )
                .text_center(),
            );
        if no_link {
            body = body.child(div().mt(px(10.)).child(self.refresh(true, cx)));
        }
        body
    }

    fn bottom(&self, cx: &mut Context<Self>) -> Div {
        let mut footer = row()
            .px(px(24.))
            .h(px(60.))
            .flex_none()
            .w_full()
            .border_t_1()
            .border_color(border_soft())
            .bg(rail_color());
        if self.confirm {
            return footer
                .child(ui::kit_icon("triangle-alert", 17., warning_text()))
                .child(label(
                    "所有手机下次都需重新扫码，确定解除？",
                    14.,
                    fg_color(),
                ))
                .child(div().flex_1())
                .child(
                    ui::action_button("cast-cancel", "x", "取消", false).on_click(cx.listener(
                        |panel, _, _, cx| {
                            panel.confirm = false;
                            cx.notify()
                        },
                    )),
                )
                .child(
                    ui::action_button("cast-forget", "unlink", "确认解除", true)
                        .on_click(cx.listener(|panel, _, _, cx| panel.clear(cx))),
                );
        }
        footer = footer
            .child(ui::kit_icon("monitor", 17., fg_secondary()))
            .child(
                label(
                    format!("{} · {}", self.view.name, self.view.computer_code),
                    14.,
                    fg_secondary(),
                )
                .truncate()
                .max_w(px(274.)),
            );
        if self.view.paired.is_empty() {
            return footer
                .child(div().flex_1())
                .child(ui::kit_icon("shield-check", 16., fg_secondary()))
                .child(label("局域网加密直连", 13., fg_secondary()));
        }
        footer
            .child(div().w(px(1.)).h(px(16.)).mx(px(6.)).bg(border()))
            .child(ui::kit_icon("shield-check", 16., fg_secondary()))
            .child(label("局域网加密直连", 13., fg_secondary()).truncate())
            .child(div().flex_1())
            .child(
                ui::action_button("cast-unlink", "unlink", "解除全部配对", false)
                    .h(px(32.))
                    .text_size(px(13.))
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.confirm = true;
                        panel.inbox.remove = None;
                        cx.notify()
                    })),
            )
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(fg_color())
            .bg(bg_color())
            .when_some(self.focus.as_ref(), |d, f| d.track_focus(f))
            .on_key_down(cx.listener(|panel, e: &KeyDownEvent, _, cx| {
                if panel.visible && e.keystroke.key == "escape" {
                    if panel.tune {
                        panel.tune = false;
                    } else if panel.inbox.remove.take().is_some() {
                        panel.error = None;
                    } else if panel.confirm {
                        panel.confirm = false
                    } else if panel.show_code {
                        panel.show_code = false
                    } else if panel.inbox.revealed {
                        panel.inbox.revealed = false;
                    } else if panel.inbox.open_in_cast {
                        panel.inbox.open_in_cast = false;
                    } else if panel.maximized {
                        panel.toggle_zoom(cx)
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .when(!self.hide_bar, |page| page.child(self.top(cx)));
        if (!self.show_code || self.view.addresses.is_empty())
            && !self.view.devices.is_empty()
            && (self.view.phase == Phase::Idle || self.inbox.open_in_cast)
        {
            return page
                .child(self.device_page(window, cx))
                .when(self.view.phase == Phase::Idle, |d| d.child(self.bottom(cx)))
                .into_any_element();
        }
        if self.view.phase == Phase::Live {
            if self.tune {
                page = page.child(self.picture(cx))
            } else if self.details {
                page = page.child(self.metrics())
            }
            return page
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .bg(rgb(0x000000))
                        .when(!self.visible, |s| {
                            s.child(floating::hidden_surface(DesktopApp::Cast))
                        })
                        .child(floating::native_surface(cx, Self::place_video)),
                )
                .into_any_element();
        }
        let pairing = self.view.phase == Phase::Idle
            && self.receiver.is_some()
            && !self.view.addresses.is_empty()
            && (self.view.paired.is_empty() || self.show_code);
        let body = if pairing {
            if self.qr.is_none() {
                self.qr = qr_image(&self.view.qr);
            }
            self.pairing(cx)
        } else {
            self.waiting(cx)
        };
        let mut stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(ui::desk_texture())
            .child(body);
        if pairing && (self.error.is_some() || self.view.error && self.view.paired.is_empty()) {
            stage = stage.child(
                div().absolute().bottom(px(8.)).child(label(
                    self.error
                        .clone()
                        .unwrap_or_else(|| self.view.notice.clone()),
                    13.,
                    warning_text(),
                )),
            );
        }
        page.child(stage)
            .when(
                self.view.phase == Phase::Idle && self.receiver.is_some(),
                |d| d.child(self.bottom(cx)),
            )
            .into_any_element()
    }
}
