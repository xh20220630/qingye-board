use crate::ui::workspace as ws;
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use gpui_component::button::ButtonVariants;

use crate::store::PersistentState;
use crate::theme::*;

mod account_ui;
pub(crate) mod assistant;
mod bookmarks_ui;
mod cast;
mod desktop;
use desktop::{Desktop, DesktopApp};
mod dialogs;
mod entertainment;
mod feedback;
mod files;
mod floating;
mod home_ui;
mod live_ui;
mod logic_canvas;
mod ops_extra_ui;
#[cfg(test)]
pub(crate) use ops_extra_ui::{deployment_batch, remote_text};
mod acp;
mod menus;
mod notebook;
mod ops_ui;
mod panes;
mod recovery;
mod services;
mod settings_ui;
mod state;
mod storage;
mod studio;
mod terminal;
mod toolbox_ui;
mod voice_studio;
#[cfg(all(test, feature = "workspace-tests"))]
mod workspace_tests;

// 自绘标题栏不会显示系统标题，额外标记开发版，避免在错误的工作区录入数据。
const APP_NAME: &str = if crate::DEVELOPMENT {
    "青野 Board  Dev"
} else {
    "青野 Board"
};

// 老模块继续从 app 引入；预览端直接依赖 ui，避免互相构造宿主窗口。
pub(crate) use crate::ui::{command_button, kit_icon};

#[derive(IntoElement)]
struct SessionTabs {
    id: &'static str,
    active: usize,
    count: usize,
    bar: gpui_component::tab::TabBar,
}

impl RenderOnce for SessionTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tracking = window.use_keyed_state(format!("reveal-{}", self.id), cx, |_, _| {
            (ScrollHandle::new(), std::cell::Cell::new(None))
        });
        let (scroll, last) = tracking.read(cx);
        let selection = (self.active, self.count, window.viewport_size().width);
        // Kit reveals clicks. For shortcuts and newly created tabs, request a reveal once
        // so subsequent renders leave manual horizontal scrolling alone.
        if last.replace(Some(selection)) != Some(selection) && self.active < self.count {
            scroll.scroll_to_item(self.active);
        }
        self.bar.track_scroll(scroll)
    }
}

fn session_tabs(
    id: &'static str,
    active: usize,
    items: impl IntoIterator<Item = impl Into<gpui_component::tab::Tab>>,
    cx: &mut Context<GxboardApp>,
    choose: impl Fn(&mut GxboardApp, usize, &mut Window, &mut Context<GxboardApp>) + 'static,
) -> SessionTabs {
    let items = items
        .into_iter()
        .map(Into::into)
        .collect::<Vec<gpui_component::tab::Tab>>();
    let count = items.len();
    let bar = gpui_component::tab::TabBar::new(id)
        // GPUI 原生文件夹页签保留关闭、溢出菜单和键盘切换后的滚动定位。
        .folder()
        .min_w_0()
        .max_width(px(210.))
        .menu(true)
        .children(items)
        .selected_index(active)
        .on_click(cx.listener(move |app, i: &usize, window, cx| {
            choose(app, *i, window, cx);
            cx.notify();
        }));
    SessionTabs {
        id,
        active,
        count,
        bar,
    }
}

fn tabs(
    id: &'static str,
    index: usize,
    items: impl IntoIterator<Item = impl Into<gpui_component::tab::Tab>>,
    cx: &mut Context<GxboardApp>,
    choose: impl Fn(&mut GxboardApp, usize, &mut Context<GxboardApp>) + 'static,
) -> gpui_component::tab::TabBar {
    use gpui_component::Sizable;
    gpui_component::tab::TabBar::new(id)
        .small()
        .underline()
        .min_w_0()
        .children(items)
        .selected_index(index)
        .on_click(cx.listener(move |app, i: &usize, _, cx| {
            choose(app, *i, cx);
            cx.notify()
        }))
}

fn section_tabs(
    id: &'static str,
    index: usize,
    items: impl IntoIterator<Item = impl Into<gpui_component::tab::Tab>>,
    cx: &mut Context<GxboardApp>,
    choose: impl Fn(&mut GxboardApp, usize, &mut Context<GxboardApp>) + 'static,
) -> gpui_component::tab::TabBar {
    // 只处理已经确定宽度的互斥短标签，组件库和正式工作区使用同一种分段样式。
    crate::ui::segments(id, index, items).on_click(cx.listener(move |app, i: &usize, _, cx| {
        choose(app, *i, cx);
        cx.notify()
    }))
}

fn color_svg(source: &str, width: f32, height: f32) -> impl IntoElement + use<> {
    let surface = if is_dark() { "#1a1a1a" } else { "#ffffff" };
    let bytes = source
        .replace(
            "var(--xb-primary-soft)",
            if is_dark() { "#303030" } else { "#e9e9e9" },
        )
        .replace("var(--xb-surface)", surface)
        .replace(
            "currentColor",
            &format!("#{:06x}", crate::theme::accent_rgb()),
        )
        .into_bytes();
    img(std::sync::Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        bytes,
    )))
    .w(px(width))
    .h(px(height))
    .flex_none()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Home,
    LocalProjects,
    Ops,
    Tools,
    Entertainment,
    Settings,
}

impl Route {
    const ALL: [Route; 6] = [
        Route::Home,
        Route::LocalProjects,
        Route::Ops,
        Route::Tools,
        Route::Entertainment,
        Route::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Home => "桌面",
            Self::LocalProjects => "本机 TCP 项目",
            Self::Ops => "服务器",
            Self::Tools => "浏览器书签",
            Self::Entertainment => "娱乐",
            Self::Settings => "设置",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Home => "house",
            Self::LocalProjects => "network",
            Self::Ops => "server",
            Self::Tools => "bookmark",
            Self::Entertainment => "popcorn",
            Self::Settings => "settings",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::LocalProjects => "local-projects",
            Self::Ops => "ops",
            Self::Tools => "tools",
            Self::Entertainment => "entertainment",
            Self::Settings => "settings",
        }
    }
}

pub struct GxboardApp {
    route: Route,
    desktop: Desktop,
    focus_handle: FocusHandle,
    dialog: Option<(dialogs::Kind, gpui_component::dialog::DialogId)>,
    toast: Option<String>,
    save_error: Option<String>,
    toast_sequence: u64,
    state: PersistentState,
    features: state::FeatureState,
    recovery: recovery::Recovery,
    bookmarks: bookmarks_ui::Panel,
    services: services::Services,
}

impl GxboardApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut state = PersistentState::load();
        assistant::recover(&mut state);
        crate::theme::apply_theme(&state.settings.theme, &state.settings.accent);
        crate::tray::configure(state.settings.tray_enabled, state.settings.close_to_tray);
        crate::theme::sync_components(cx);
        cx.set_reduce_motion(state.settings.reduced_motion);
        let mut features = state::FeatureState::default();
        settings_ui::init_providers(&mut state.settings, &mut features);
        features.forms.dav_folder = state.webdav.folder.clone();
        features.forms.dav_user = state.webdav.username.clone();
        features.forms.dav_password = state.webdav.password.clone();
        features.notes.load_drafts(&state.notes);
        Self::start_background_checks(cx);
        let local_ssh = cx.background_spawn(async { crate::remote::local_profiles() });
        cx.spawn(async move |this, cx| {
            let profiles = local_ssh.await;
            if !profiles.is_empty() {
                let _ = this.update(cx, |app, cx| {
                    app.state.ssh_profiles.extend(profiles);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                let now = chrono::Local::now().timestamp_millis();
                let delay = 60_000 - now.rem_euclid(60_000);
                cx.background_executor()
                    .timer(Duration::from_millis(delay as u64))
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        let app = Self::from_workspace(state, features, cx);
        cx.on_app_quit(|app, _| {
            crate::tray::confirm_exit();
            app.flush_drafts();
            app.stop_douyin();
            async {}
        })
        .detach();
        #[cfg(all(debug_assertions, feature = "dev-tools"))]
        let app = {
            let mut app = app;
            // 只恢复一级导航，连接、操作中的表单和命令不会随重启重放。
            if let Some(page) = crate::development::last_page() {
                app.visit_page(page, cx);
            }
            app
        };
        app
    }

    fn from_workspace(
        state: PersistentState,
        features: state::FeatureState,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            route: Route::Home,
            desktop: Desktop::default(),
            focus_handle: cx.focus_handle(),
            dialog: None,
            toast: None,
            save_error: state.load_error.clone(),
            toast_sequence: 0,
            state,
            features,
            recovery: Default::default(),
            bookmarks: bookmarks_ui::Panel::default(),
            services: services::Services::default(),
        }
    }

    fn snapshot_for_save(&self) -> PersistentState {
        let mut snapshot = self.state.clone();
        snapshot.ssh_profiles.retain(|p| !p.is_local_config());
        snapshot
    }

    fn persist(&mut self) {
        self.save_error = self.snapshot_for_save().save().err();
    }

    /// 紧凑工具栏使用图标加文字，图标跟随按钮前景，主按钮反色时也能保持对比。
    /// 纯图标动作使用 ui::mini，保留悬停说明与读屏名称。
    fn icon_action(
        &self,
        id: impl Into<ElementId>,
        icon: &'static str,
        label: impl Into<SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui_component::button::Button {
        self.action(id, label, primary, cx, run)
            .icon(gpui_component::Icon::default().path(format!("icons/{icon}.svg")))
    }

    fn action(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui_component::button::Button {
        Self::bind_action(command_button(id, primary), label, cx, run)
    }

    fn dialog_action(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui_component::button::Button {
        // 弹窗动作和输入框同高，主次样式由表单组件统一提供。
        let button = crate::ui::form::action(id, primary);
        Self::bind_action(button, label, cx, run)
    }

    fn bind_action(
        button: gpui_component::button::Button,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui_component::button::Button {
        button
            .label(label.into())
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                run(app, cx)
            }))
    }

    fn set_toast(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        cx.notify();
        self.toast_sequence = self.toast_sequence.wrapping_add(1);
        let sequence = self.toast_sequence;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2600))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_sequence == sequence {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        let app = match route {
            Route::Home => DesktopApp::Home,
            Route::Ops => DesktopApp::Servers,
            Route::LocalProjects => DesktopApp::Projects,
            Route::Entertainment => DesktopApp::Entertainment,
            Route::Tools => DesktopApp::Bookmarks,
            Route::Settings => DesktopApp::Settings,
        };
        self.open_desktop_app(app, cx);
    }

    fn window_buttons(&self) -> AnyElement {
        const MINIMIZE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><path d="M1 6.5h10" fill="none" stroke="currentColor" stroke-width="1"/></svg>"#;
        const MAXIMIZE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><rect x="1" y="1" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1"/></svg>"#;
        const CLOSE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 12 12"><path d="M1.5 1.5l9 9M10.5 1.5l-9 9" fill="none" stroke="currentColor" stroke-width="1"/></svg>"#;

        let caption = fg_secondary();
        let button =
            |id: &'static str, glyph: &'static str, area: WindowControlArea| -> AnyElement {
                // GPUI's Windows backend maps these hit-test areas to the native
                // HTMINBUTTON / HTMAXBUTTON / HTCLOSE handling. This also gives
                // the maximize button Windows' normal maximize/restore action.
                div()
                    .id(id)
                    .debug_selector(|| id.into())
                    .window_control_area(area)
                    .w(px(46.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(if id == "titlebar-close" {
                            danger_text().opacity(0.23)
                        } else {
                            picked_color()
                        })
                    })
                    .child(
                        svg()
                            .size(px(12.0))
                            .data(glyph.as_bytes())
                            .text_color(caption),
                    )
                    .into_any_element()
            };

        div()
            .flex()
            .h_full()
            .flex_none()
            .child(button(
                "titlebar-minimize",
                MINIMIZE_SVG,
                WindowControlArea::Min,
            ))
            .child(button(
                "titlebar-maximize",
                MAXIMIZE_SVG,
                WindowControlArea::Max,
            ))
            .child(button(
                "titlebar-close",
                CLOSE_SVG,
                WindowControlArea::Close,
            ))
            .into_any_element()
    }
}

impl Render for GxboardApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_assistant_focus(window, cx);
        if self.dialog.is_none()
            && (std::mem::take(&mut self.features.studio.refocus) || window.focused(cx).is_none())
        {
            window.focus(&self.focus_handle, cx);
        }
        self.update_motion(window, cx);
        #[cfg(all(debug_assertions, feature = "dev-tools"))]
        crate::development::remember_page(self.desktop.page() as usize);
        let frame = self.frame(window);
        self.prepare_host_apps(cx);
        self.sync_dialog(window, cx);
        let stage = self.desktop_stage(window, cx);
        let ai = self
            .features
            .assistant
            .visible
            .then(|| self.render_assistant(window, cx));
        if self.dialog.is_none() {
            self.features.active_input = None;
        }
        let toast = self
            .save_error
            .as_ref()
            .map(|e| format!("本地状态未保存 · {e}"))
            .or_else(|| self.toast.clone());

        let motion = !self.state.settings.reduced_motion && crate::ui::motion::enabled(window, cx);
        let content = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(stage)
            .when_some(ai, |s, pane| s.child(pane))
            .when_some(toast, |el, text| {
                el.child(
                    div()
                        .absolute()
                        .when(self.features.assistant.visible, |s| s.top(px(12.)))
                        .when(!self.features.assistant.visible, |s| s.bottom(px(16.)))
                        .left(px(24.0))
                        .max_w(px(590.))
                        .id("toast")
                        .px(px(14.0))
                        .py(px(9.0))
                        .rounded(px(9.0))
                        .bg(relief(picked_color(), rail_color()))
                        .text_color(fg_color())
                        .border_1()
                        .border_color(if self.save_error.is_some() {
                            danger_text()
                        } else {
                            border()
                        })
                        .text_size(px(13.0))
                        .shadow_lg()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(kit_icon(
                            if self.save_error.is_some() {
                                "circle-alert"
                            } else {
                                "info"
                            },
                            16.,
                            if self.save_error.is_some() {
                                danger_text()
                            } else {
                                // 通知仅标识信息，不根据提示文案猜测操作成功与否。
                                tone(0)
                            },
                        ))
                        .child(div().min_w_0().child(text))
                        .with_animation(
                            format!("toast-in-{}", self.toast_sequence),
                            studio::ease(crate::ui::motion::FEEDBACK, motion),
                            |el, v| el.opacity(v),
                        ),
                )
            });

        div()
            .id("gxboard-root")
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::studio_keys))
            .flex()
            .flex_col()
            .size_full()
            .bg(bg_color())
            .text_color(fg_color())
            // 窗口正文继承与原生控件相同的字体，独立的字标和等宽区保留自己的覆盖。
            .font_family(ui_font(cx))
            .text_size(px(typography().body))
            .relative()
            .child(crate::ui::desktop::wallpaper())
            .child(self.studio_bar(window, cx))
            .when(frame.top(), |s| s.child(self.horizontal_nav(frame, cx)))
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .when(frame.side, |s| s.child(self.side_nav(frame, cx)))
                    .child(content),
            )
            .when(frame.bottom, |s| s.child(self.horizontal_nav(frame, cx)))
            .when_some(self.desktop_drag(cx), |s, drag| s.child(drag))
    }
}
