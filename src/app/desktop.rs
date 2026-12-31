use super::*;
use crate::ui::{desktop::app_icon, home::ResourceLayout, motion};
use gpui_component::ElementExt;
use gpui_component::tooltip::Tooltip;

pub(super) use crate::ui::desktop::DesktopApp;

#[derive(Clone, Copy, Default)]
struct AppWindow {
    open: bool,
    slot: usize,
    maximized: bool,
    restored: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn fitted(self, width: f32, height: f32) -> Self {
        let w = self.width.clamp(width.min(740.), width);
        let h = self.height.clamp(height.min(475.), height);
        Self {
            x: self.x.clamp(0., width - w),
            y: self.y.clamp(0., height - h),
            width: w,
            height: h,
        }
    }
}

struct Drag {
    app: DesktopApp,
    origin: Point<Pixels>,
    start: Rect,
    resize: bool,
}

#[derive(Default)]
pub(super) struct Desktop {
    // 从后向前排列。单独最小化会离栈，显示桌面只暂时隐藏整叠窗口。
    stack: Vec<DesktopApp>,
    showing_desktop: bool,
    layout: Option<DesktopApp>,
    scopes: [Option<FocusHandle>; DesktopApp::ALL.len()],
    windows: [AppWindow; DesktopApp::ALL.len()],
    drag: Option<Drag>,
}

impl Desktop {
    pub(super) fn active(&self) -> Option<DesktopApp> {
        if self.showing_desktop {
            None
        } else {
            self.stack.last().copied()
        }
    }
    pub(super) fn page(&self) -> DesktopApp {
        self.active().unwrap_or(DesktopApp::Home)
    }
    pub(super) fn layout_page(&self) -> DesktopApp {
        self.layout.unwrap_or_else(|| self.page())
    }
    pub(super) fn visible(&self, app: DesktopApp) -> bool {
        !self.showing_desktop && self.stack.contains(&app)
    }
    pub(super) fn open(&self, app: DesktopApp) -> bool {
        self.windows[app as usize].open
    }
    pub(super) fn maximized(&self, app: DesktopApp) -> bool {
        self.windows[app as usize].maximized
    }
    pub(super) fn activate(&mut self, app: DesktopApp) {
        self.drag = None;
        self.showing_desktop = app == DesktopApp::Home;
        if self.showing_desktop {
            return;
        }
        if !self.open(app) {
            let slot = self
                .stack
                .last()
                .map_or(0, |top| (self.windows[*top as usize].slot + 1) % 3);
            self.windows[app as usize] = AppWindow {
                open: true,
                slot,
                ..Default::default()
            };
        }
        self.stack.retain(|&p| p != app);
        self.stack.push(app);
    }
    // 窗口缩小时只裁剪本帧的外框，切换 Dock 位置或恢复大屏后仍沿用上次手调的位置。
    pub(super) fn bounds(&self, width: f32, height: f32) -> Rect {
        let app = self.layout_page();
        let window = self.windows[app as usize];
        if window.maximized || app == DesktopApp::Home {
            return Rect {
                x: 0.,
                y: 0.,
                width,
                height,
            };
        }
        let (max_w, max_h): (f32, f32) = match app {
            DesktopApp::Settings | DesktopApp::Library | DesktopApp::Images => (1020., 710.),
            DesktopApp::Cast => (1060., 740.),
            DesktopApp::Canvas | DesktopApp::Servers | DesktopApp::Projects => (1600., 1050.),
            _ => (1360., 900.),
        };
        let w = (width * 0.89).min(max_w).max(width.min(970.) - 12.);
        let side = (width - w) / 2.;
        let shift = (side * 0.82).min(66.);
        let available = (height - 475.).max(0.);
        let y = (height * 0.04).min(available * 0.18)
            + (available * 0.41).min(43.) * window.slot as f32;
        let h = (height * 0.91)
            .min(max_h)
            .max(height.min(650.) - 8.)
            .min(height - y - (available * 0.12).min(12.));
        window
            .restored
            .unwrap_or(Rect {
                x: side + [0., shift, -shift][window.slot],
                y,
                width: w,
                height: h,
            })
            .fitted(width, height)
    }
}

impl GxboardApp {
    pub(super) fn launch_activity(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        self.features.studio.palette = false;
        self.features.active_input = None;
        cx.notify();
        // 工作台也能以单文件分发，独立进程不依赖旁边另有一个 exe。
        std::env::current_exe()
            .and_then(|exe| {
                std::process::Command::new(exe)
                    .arg("--activity")
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
            })
            .map(|_| ())
            .map_err(|err| format!("无法打开青野足迹 · {err}"))
    }

    pub(super) fn open_desktop_app(&mut self, app: DesktopApp, cx: &mut Context<Self>) {
        if app == DesktopApp::Activity {
            if let Err(message) = self.launch_activity(cx) {
                self.set_toast(message, cx);
            }
            return;
        }
        self.desktop.activate(app);
        self.sync_desktop_route(cx);
    }

    fn sync_desktop_route(&mut self, cx: &mut Context<Self>) {
        use DesktopApp::*;
        let app = self.desktop.page();
        let route = match app {
            Home | Library => Route::Home,
            Servers => Route::Ops,
            Projects => Route::LocalProjects,
            Entertainment => Route::Entertainment,
            Settings => Route::Settings,
            _ => Route::Tools,
        };
        if route == Route::Entertainment {
            self.load_douyin();
            let owner = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |app, cx| app.maybe_account_feed(cx));
            });
        }
        if self.route == Route::Settings && route != self.route {
            self.cancel_pairing();
        }
        if self.route == Route::Ops && self.features.ops.tab == ops_ui::ENV {
            self.mask_environment();
        }
        self.features.studio.refocus = true;
        self.features.studio.palette = false;
        self.features.assistant.follow = false;
        self.features.studio.tools_editor = false;
        self.features.active_input = None;
        self.route = route;
        if route == Route::Tools {
            self.features.toolbox.category = match app {
                Notes => 1,
                Images => 2,
                Bookmarks => 3,
                Canvas => logic_canvas::TOOL,
                Voice => voice_studio::TOOL,
                Cast => cast::TOOL,
                _ => unreachable!(),
            };
        }
        match app {
            Bookmarks => {
                self.load_bookmarks(cx);
                self.remember("tool:bookmarks".into());
            }
            Images => self.remember("tool:data-url".into()),
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn minimize_desktop_app(&mut self, app: DesktopApp, cx: &mut Context<Self>) {
        let active = self.desktop.active() == Some(app);
        self.desktop.stack.retain(|&p| p != app);
        self.desktop.drag = None;
        if active {
            self.sync_desktop_route(cx);
        }
        cx.notify();
    }

    pub(super) fn close_desktop_app(&mut self, app: DesktopApp, cx: &mut Context<Self>) {
        let can_close = match app {
            DesktopApp::Notes => self.close_notebook_app(cx),
            DesktopApp::Canvas => self.features.logic.close(cx),
            DesktopApp::Cast => self.features.cast.close(cx),
            DesktopApp::Voice => self.features.voice.close(cx),
            DesktopApp::Entertainment => {
                self.stop_douyin();
                true
            }
            _ => true,
        };
        if can_close {
            self.desktop.windows[app as usize] = AppWindow::default();
            self.minimize_desktop_app(app, cx);
            self.desktop.scopes[app as usize] = None;
        } else if self.desktop.active() != Some(app) {
            self.open_desktop_app(app, cx);
        }
        cx.notify();
    }

    pub(super) fn toggle_desktop_zoom(&mut self, cx: &mut Context<Self>) {
        if let Some(app) = self.desktop.active() {
            let frame = &mut self.desktop.windows[app as usize];
            frame.maximized = !frame.maximized;
            self.desktop.drag = None;
            cx.notify();
        }
    }

    fn start_drag(
        &mut self,
        app: DesktopApp,
        e: &MouseDownEvent,
        resize: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.desktop.active() != Some(app) {
            self.open_desktop_app(app, cx);
        }
        if e.click_count == 2 && !resize {
            self.toggle_desktop_zoom(cx);
        } else if !self.desktop.maximized(app) {
            let frame = self.frame(w);
            self.desktop.drag = Some(Drag {
                app,
                origin: e.position,
                resize,
                start: frame.rect,
            });
            cx.notify();
        }
        cx.stop_propagation();
    }

    pub(super) fn desktop_drag(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.desktop.drag.as_ref()?;
        let end = |a: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            a.desktop.drag = None;
            cx.notify();
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .id("desktop-drag")
                .occlude()
                .cursor(if drag.resize {
                    CursorStyle::ResizeUpLeftDownRight
                } else {
                    CursorStyle::ClosedHand
                })
                .on_mouse_move(cx.listener(|a, e: &MouseMoveEvent, w, cx| {
                    let Some(d) = &a.desktop.drag else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        a.desktop.drag = None;
                    } else {
                        let f = a.frame(w);
                        let delta = e.position - d.origin;
                        let mut r = d.start;
                        if d.resize {
                            r.width = (r.width + delta.x.as_f32()).min(f.stage_width - r.x);
                            r.height = (r.height + delta.y.as_f32()).min(f.stage_height - r.y);
                        } else {
                            r.x += delta.x.as_f32();
                            r.y += delta.y.as_f32();
                        }
                        a.desktop.windows[d.app as usize].restored =
                            Some(r.fitted(f.stage_width, f.stage_height));
                    }
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(end))
                .on_mouse_up_out(MouseButton::Left, cx.listener(end))
                .into_any_element(),
        )
    }

    fn window_lights(&self, app: DesktopApp, cx: &mut Context<Self>) -> Div {
        let active = self.desktop.active() == Some(app);
        let zoom = self.desktop.maximized(app);
        let controls = [
            ("close", "关闭窗口", 0xff6059, "x"),
            ("hide", "最小化到 Dock    Ctrl+M", 0xffbd44, "minus"),
            (
                "zoom",
                if zoom {
                    "还原窗口"
                } else {
                    "最大化窗口"
                },
                0x2acb58,
                if zoom { "minimize-2" } else { "maximize-2" },
            ),
        ];
        div()
            .flex()
            .group("lights")
            .children(controls.map(|(id, label, color, icon)| {
                div()
                    .id(format!("window-{id}"))
                    .debug_selector(move || {
                        if active {
                            format!("window-{id}")
                        } else {
                            format!("window-{id}-{}", app as usize)
                        }
                    })
                    .aria_label(label)
                    .focusable()
                    .tab_stop(active)
                    // 点击窗口控件时保留编辑器焦点，关闭被拦截后仍能用 Esc 取消编辑。
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .focus_visible(|s| s.rounded(px(9.)).border_1().border_color(accent_ink()))
                    .cursor_pointer()
                    .w(px(22.))
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                    .active(|s| s.opacity(0.65))
                    .child(
                        div()
                            .size(px(13.))
                            .rounded_full()
                            .bg(if active {
                                rgb(color)
                            } else {
                                fg_muted().opacity(0.44)
                            })
                            .group_hover("lights", move |s| s.bg(rgb(color)))
                            .border_1()
                            .border_color(rgba(0x00000018))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                kit_icon(icon, 9., rgba(0x1a120bd8))
                                    .opacity(0.)
                                    .group_hover("lights", |s| s.opacity(1.)),
                            ),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| match id {
                        "close" => a.close_desktop_app(app, cx),
                        "hide" => a.minimize_desktop_app(app, cx),
                        _ => {
                            if !active {
                                a.open_desktop_app(app, cx);
                            }
                            a.toggle_desktop_zoom(cx)
                        }
                    }))
            }))
    }

    pub(super) fn desktop_stage(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use DesktopApp::*;
        let f = self.frame(w);
        let page = self.desktop.page();
        let clear = self.dialog.is_none()
            && !self.features.studio.palette
            && !self.nav_locked()
            && self.desktop.drag.is_none()
            && !self.features.assistant.visible;
        self.features.cast.set_visible(clear && page == Cast, cx);
        self.features.voice.set_visible(
            clear && page == Voice,
            page == Voice && self.features.assistant.visible,
            cx,
        );
        if page == Home {
            return self.launchpad(size(px(f.stage_width), px(f.stage_height)), cx);
        }
        let mut stage = div()
            .relative()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_hidden();
        let mut inactive = Vec::new();
        for index in 0..self.desktop.stack.len() {
            let app = self.desktop.stack[index];
            let scope = self.desktop.scopes[app as usize]
                .get_or_insert_with(|| cx.focus_handle())
                .clone();
            if app != page {
                inactive.push(scope.clone());
            }
            // 后台窗口按自身尺寸排版，快捷键、权限和原生子窗口始终只认前台应用。
            self.desktop.layout = Some(app);
            stage = stage.child(self.desktop_window(app, scope, w, cx));
        }
        self.desktop.layout = None;
        stage
            .on_prepaint(move |_, w, cx| {
                let mut visited = Vec::new();
                while inactive.iter().any(|scope| scope.contains_focused(w, cx)) {
                    let focus = w.focused(cx);
                    if visited.contains(&focus) {
                        w.blur(cx);
                        break;
                    }
                    visited.push(focus);
                    if w.modifiers().shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                }
            })
            .into_any_element()
    }

    fn desktop_window(
        &mut self,
        page: DesktopApp,
        scope: FocusHandle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use DesktopApp::*;
        let f = self.frame(w);
        let active = self.desktop.active() == Some(page);
        self.features.panes.short = f.height < 638.;
        self.features.panes.compact = Some(f.content_width < 790.);
        let extent = size(px(f.content_width), px(f.height));
        let content = match page {
            Home | Activity => unreachable!(),
            Library => self
                .recent_view(ResourceLayout::new(extent.width.as_f32()), cx)
                .into_any_element(),
            Notes => self.render_notebook_app(extent, w, cx),
            Canvas => self.render_canvas_app(extent, w, cx),
            Cast => self.render_cast_app(extent, w, cx),
            Voice => self.render_voice_app(extent, w, cx),
            Projects => self.local_projects(w, cx),
            Servers => self.render_ops_workspace(w, cx),
            Bookmarks | Images => self.render_toolbox_workspace(extent.width.as_f32(), cx),
            Entertainment => self.render_entertainment(w, cx),
            Settings => self.render_settings_workspace(w, cx),
        };
        let zoom = self.desktop.maximized(page);
        let round = if zoom { 0. } else { 17. };
        let header = div()
            .flex()
            .items_center()
            .w_full()
            .flex_none()
            .h(px(f.title))
            .pl(px(12.))
            .pr(px(12.))
            .rounded_t(px(round))
            .bg(if active {
                relief(picked_color().opacity(0.66), rail_color())
            } else {
                rail_color().into()
            })
            .when(!active, |s| s.text_color(fg_muted()))
            .border_b_1()
            .border_color(border_soft())
            .child(self.window_lights(page, cx))
            .child(
                div()
                    .id("app-title")
                    .debug_selector(move || window_id(page, active, "app-title"))
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .when(!zoom, |s| s.cursor(CursorStyle::OpenHand))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |a, e, w, cx| a.start_drag(page, e, false, w, cx)),
                    )
                    .child(app_icon(page, 20.))
                    .child(page.name()),
            )
            .child(div().w(px(66.)).h_full().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |a, e, w, cx| a.start_drag(page, e, false, w, cx)),
            ));
        let frame = div()
            .id(("app-window",page as usize))
            .track_focus(&scope)
            .debug_selector(move || window_id(page, active, "app-window"))
            .absolute()
            .top(px(f.rect.y))
            .left(px(f.rect.x))
            .w(extent.width + px(2.))
            .h(px(f.rect.height))
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .border_1()
            .border_color(if is_dark() { rgba(0xffffff40) } else { rgba(0x17263338) })
            .rounded(px(round))
            .bg(surface_color())
            .when(!zoom && active, |s| s.shadow_2xl())
            .when(!zoom && !active, |s| s.shadow_lg())
            .pb(px(f.bottom_inset))
            .child(header)
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(content)
                    .when(!active, |s| s.child(
                        div().absolute().inset_0().id("raise-window")
                            .occlude().bg(if is_dark() { rgba(0x080b1030) } else { rgba(0xe2e7ef38) })
                            .aria_label(format!("切换到{}", page.name()))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |app, _, w, cx| {
                                w.prevent_default();
                                cx.stop_propagation();
                                app.open_desktop_app(page, cx);
                            }))
                    )),
            )
            .when(!zoom, |s| {
                let grip = svg()
                    .size(px(14.))
                    .text_color(fg_muted())
                    .data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14"><path d="M2 11L11 2M7 11L11 7" stroke="currentColor"/></svg>"#);
                s.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .id("app-resize")
                        .debug_selector(move || window_id(page, active, "app-resize"))
                        .size(px(15.))
                        .cursor(CursorStyle::ResizeUpLeftDownRight)
                        .tooltip(|w, cx| Tooltip::new("调整窗口大小").build(w, cx))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |a, e, w, cx| a.start_drag(page, e, true, w, cx)),
                        )
                        .child(grip),
                )
            });
        let animate = motion::enabled(w, cx) && !matches!(page, Cast | Voice);
        frame
            .with_animation(
                format!("window-in-{}", page as usize),
                studio::ease(motion::REVEAL, animate),
                |el, t| el.opacity(0.7 + 0.3 * t),
            )
            .into_any_element()
    }
}

fn window_id(page: DesktopApp, active: bool, name: &str) -> String {
    if active {
        name.to_owned()
    } else {
        format!("{name}-{}", page as usize)
    }
}
