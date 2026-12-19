use std::time::Duration;

use gpui::prelude::*;
use gpui::*;
use gpui_component::button::ButtonVariants;

use crate::brand_assets::{brand, ui_icon};
use crate::model::{CATEGORIES, Software, StatusFilter, load_catalog};
use crate::store::PersistentState;
use crate::theme::*;

mod account_ui;
mod ai_catalog_ui;
mod api_capture_ui;
mod api_cases;
mod api_suite_ui;
mod api_ui;
pub(crate) mod assistant;
mod database_ui;
mod db_actions;
mod db_engines;
mod db_export;
mod db_grid;
mod db_transport;
mod designer;
mod files;
mod home_ui;
mod insights;
mod ops_extra_ui;
#[cfg(test)]
pub(crate) use ops_extra_ui::{deployment_batch, remote_text};
mod menus;
mod notebook;
mod ops_ui;
mod panes;
mod redis_ui;
mod services;
mod settings_ui;
mod software_runtime;
mod state;
mod storage;
mod studio;
mod terminal;
mod toolbox_ui;

const APP_NAME: &str = "GXboard";

fn kit_icon(icon: &'static str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(format!("icons/{icon}.svg"))
        .size(px(size))
        .text_color(color)
}

fn command_button(id: impl Into<ElementId>, primary: bool) -> gpui_component::button::Button {
    use gpui_component::{Sizable, button::Button};
    Button::new(id)
        .small()
        .h(px(30.))
        .px(px(10.))
        .text_size(px(13.))
        .when(primary, |b| b.primary())
}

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
        .outline()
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

fn welcome_glow() -> impl IntoElement + use<> {
    let soft = primary_soft();
    let gradient = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600"><defs><radialGradient id="a" cx="50%" cy="45%" r="67%"><stop stop-color="#{:06x}" stop-opacity="{}"/><stop offset="1" stop-color="#{:06x}" stop-opacity="0"/></radialGradient></defs><rect width="800" height="600" fill="url(#a)"/></svg>"##,
        u32::from(soft) >> 8,
        if is_dark() { soft.a } else { 0.05 },
        u32::from(soft) >> 8
    );
    let bg = std::sync::Arc::new(Image::from_bytes(ImageFormat::Svg, gradient.into_bytes()));
    img(bg)
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .object_fit(ObjectFit::Fill)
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
    Database,
    Ops,
    Test,
    Software,
    Tools,
    Settings,
}

impl Route {
    const ALL: [Route; 7] = [
        Route::Home,
        Route::Database,
        Route::Ops,
        Route::Test,
        Route::Software,
        Route::Tools,
        Route::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Home => "工作台",
            Self::Database => "数据库",
            Self::Ops => "服务器",
            Self::Test => "接口测试",
            Self::Software => "软件服务",
            Self::Tools => "工具箱",
            Self::Settings => "设置",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Home => "house",
            Self::Database => "database",
            Self::Ops => "server",
            Self::Test => "send",
            Self::Software => "layers",
            Self::Tools => "blocks",
            Self::Settings => "settings",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Database => "database",
            Self::Ops => "ops",
            Self::Test => "test",
            Self::Software => "software",
            Self::Tools => "tools",
            Self::Settings => "settings",
        }
    }

    fn footer_hints(self) -> &'static [&'static str] {
        match self {
            Self::Home => &[
                "从左侧进入开发、运维或测试工作区",
                "双击一条连接，直接打开数据库或 SSH",
                "首页右侧可以用 AI 查库、写语句",
                "搜索框可按名称或地址过滤连接",
            ],
            Self::Database => &[
                "支持 SQL 和自然语言查询",
                "F5 或 Ctrl+Enter 执行，选中一段只跑选中内容",
                "结果可导出 JSON、Excel、CSV",
            ],
            Self::Ops => &[
                "连接服务器后可部署网站、管理 Docker、申请 SSL 证书",
                "网页监控从本机定时检查站点，异常时发飞书或 Webhook",
                "终端和文件可以并排使用，支持上传下载",
            ],
            Self::Test => &[
                "点右上角「开始抓包」，搜索框可筛选请求",
                "支持导入 cURL、导出代码，并保存到集合",
                "当前请求可以加入压测，或生成测试用例",
                "抓到的请求可以回放到编辑器里再发一次",
            ],
            Self::Software => &[
                "一键下载并管理本地 Nginx、MySQL、Redis、Caddy、Node.js、Go、Python 等多版本环境",
                "左侧开关可直接启停本地服务，右侧可在线编辑配置文件与查看日志",
                "在版本管理中用选定的运行时打开终端",
            ],
            Self::Tools => &[
                "收藏常用的 AI 工具",
                "图床上传后可复制链接",
                "笔记中输入 / 可以插入表格和代码块",
            ],
            Self::Settings => &[
                "可切换主题、强调色和菜单布局",
                "在这里配置 AI 模型和 API Key",
                "关闭窗口时可以选择最小化到托盘",
            ],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailTab {
    Service,
    Versions,
    Config,
    Logs,
}

enum Overlay {
    Root,
    Drawer { id: String, tab: DetailTab },
}

pub struct GxboardApp {
    route: Route,
    catalog: Vec<Software>,
    status_filter: StatusFilter,
    category: String,
    focus_handle: FocusHandle,
    software_scroll: ScrollHandle,
    drawer_scroll: ScrollHandle,
    overlay: Option<Overlay>,
    toast: Option<String>,
    save_error: Option<String>,
    toast_sequence: u64,
    hint: usize,
    hint_paused: bool,
    state: PersistentState,
    features: state::FeatureState,
    services: services::Services,
    software_processes: std::collections::HashMap<String, std::process::Child>,
    visibility_subscription: Option<Subscription>,
}

impl GxboardApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut state = PersistentState::load();
        assistant::recover(&mut state);
        crate::theme::apply_theme(&state.settings.theme, &state.settings.accent);
        crate::tray::configure(
            state.settings.tray_enabled,
            state.settings.close_to_tray,
            state.settings.minimize_to_tray,
        );
        crate::theme::sync_components(cx);
        cx.set_reduce_motion(state.settings.reduced_motion);
        let catalog = services::catalog(
            &state.install_root,
            state.software.as_deref().unwrap_or_default(),
            false,
        );
        let mut features = state::FeatureState::default();
        features.forms.ai_base = state.settings.ai_base_url.clone();
        features.forms.ai_model = state.settings.ai_model.clone();
        features.forms.ai_key = state.settings.ai_api_key.clone();
        features.forms.dav_folder = state.webdav.folder.clone();
        features.forms.dav_user = state.webdav.username.clone();
        features.forms.dav_password = state.webdav.password.clone();
        features.api.tab = 1;
        Self::start_background_checks(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(4200))
                    .await;
                if this
                    .update(cx, |app, cx| {
                        if !app.hint_paused {
                            app.hint = (app.hint + 1) % app.route.footer_hints().len();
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
        Self {
            route: Route::Home,
            catalog,
            status_filter: StatusFilter::All,
            category: "all".to_string(),
            focus_handle: cx.focus_handle(),
            software_scroll: ScrollHandle::new(),
            drawer_scroll: ScrollHandle::new(),
            overlay: None,
            toast: None,
            save_error: state.load_error.clone(),
            toast_sequence: 0,
            hint: 0,
            hint_paused: false,
            state,
            features,
            services: services::Services::default(),
            software_processes: std::collections::HashMap::new(),
            visibility_subscription: None,
        }
    }

    fn persist(&mut self) {
        let mut snapshot = self.state.clone();
        snapshot.software = Some(self.catalog.clone());
        self.save_error = snapshot.save().err();
    }

    fn action(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        primary: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui_component::button::Button {
        command_button(id, primary)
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
        self.features.studio.refocus = true;
        self.features.studio.palette = false;
        self.features.assistant.follow = false;
        self.features.studio.terminal_open = false;
        self.features.studio.tools_editor = false;
        self.route = route;
        self.hint = 0;
        self.overlay = None;
        self.features.active_input = None;
        self.software_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn open_drawer(&mut self, id: &str, tab: DetailTab, cx: &mut Context<Self>) {
        self.prepare_detail(id, tab, cx);
        self.overlay = Some(Overlay::Drawer {
            id: id.to_string(),
            tab,
        });
        self.drawer_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn close_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        cx.notify();
    }

    fn reset_filters(&mut self, cx: &mut Context<Self>) {
        self.features.forms.software_search.clear();
        self.status_filter = StatusFilter::All;
        self.category = "all".to_string();
        self.software_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn counts(&self) -> (usize, usize, usize) {
        let total = self.catalog.len();
        let installed = self.catalog.iter().filter(|s| s.installed()).count();
        let running = self.catalog.iter().filter(|s| s.running).count();
        (total, installed, running)
    }

    fn visible_indices(&self) -> Vec<usize> {
        let needle = self.features.forms.software_search.trim().to_lowercase();
        self.catalog
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                (self.category == "all" || s.category == self.category)
                    && match self.status_filter {
                        StatusFilter::All => true,
                        StatusFilter::Installed => s.installed(),
                        StatusFilter::Running => s.running,
                    }
                    && (needle.is_empty()
                        || s.name.to_lowercase().contains(&needle)
                        || s.description.to_lowercase().contains(&needle))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "f5"
            && self.route == Route::Database
            && !self.nav_locked()
            && !self.features.studio.palette
            && !self.features.studio.terminal_open
            && !self.composer_focused(_window, cx)
            && self.features.db.panel.view < 3
            && self.features.db.wizard.confirm.is_none()
            && self
                .selected_db_profile()
                .is_some_and(|p| p.kind != "redis")
        {
            self.db_run_sql(cx);
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key != "escape" {
            return;
        }
        if self.features.home.account {
            self.close_profile(cx);
        } else if self.features.home.connection_info.take().is_some()
            || self.features.settings.guide.take().is_some()
        {
            cx.notify();
        } else if self.features.db.adding {
            self.db_cancel_draft(cx);
        } else if !self.features.ops.detail.wizard_kind.is_empty() {
            self.close_server_wizard(cx);
        } else if self.overlay.is_some() {
            self.close_overlay(cx);
        } else if self.features.home.panel {
            self.features.home.panel = false;
            cx.notify()
        }
    }

    fn switch_detail_tab(&mut self, id: &str, tab: DetailTab, cx: &mut Context<Self>) {
        self.prepare_detail(id, tab, cx);
        self.overlay = Some(Overlay::Drawer {
            id: id.to_string(),
            tab,
        });
        self.drawer_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn use_version(&mut self, id: &str, version: &str, cx: &mut Context<Self>) {
        if let Some(sw) = self.catalog.iter_mut().find(|s| s.id == id) {
            if !sw
                .versions
                .iter()
                .any(|item| item.version == version && item.installed)
            {
                return;
            }
            sw.active_version = Some(version.to_string());
            for item in &mut sw.versions {
                item.active = item.version == version;
            }
        }
        self.persist();
        cx.notify();
    }

    fn render_drawer(&self, id: &str, tab: DetailTab, cx: &mut Context<Self>) -> AnyElement {
        let Some(sw) = self.catalog.iter().find(|s| s.id == id) else {
            return div().into_any_element();
        };
        let asset = brand(&sw.id);
        let icon_bg = asset.map(|a| a.bg).unwrap_or(0xf1f1f1);
        let icon = asset
            .map(|a| {
                svg()
                    .size(px(20.0))
                    .data(a.svg.as_bytes())
                    .text_color(rgb(a.fg))
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                svg()
                    .size(px(20.0))
                    .data(ui_icon("software").as_bytes())
                    .text_color(accent_color())
                    .into_any_element()
            });

        let badge = |label: String, live: bool| -> AnyElement {
            div()
                .h(px(20.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .bg(if live {
                    rgba(0x10b9811a)
                } else {
                    rgba(0x0000000d)
                })
                .text_size(px(11.0))
                .text_color(if live {
                    success_text_color()
                } else {
                    fg_secondary()
                })
                .flex()
                .items_center()
                .child(label)
                .into_any_element()
        };

        let mut title_row = div().flex().items_center().gap(px(8.0)).child(
            div()
                .text_size(px(15.0))
                .font_weight(WEIGHT_SEMIBOLD)
                .text_color(fg_color())
                .child(sw.name.clone()),
        );
        if sw.is_service {
            let running_versions = sw.running_versions().len();
            if running_versions > 1 {
                title_row =
                    title_row.child(badge(format!("{running_versions} 个版本运行中"), true));
            } else if sw.running {
                title_row = title_row.child(badge("运行中".to_string(), true));
            } else {
                title_row = title_row.child(badge("已停止".to_string(), false));
            }
            if let Some(port) = sw.default_port {
                title_row = title_row.child(badge(format!("端口 {port}"), false));
            }
        } else if sw.installed() {
            title_row = title_row.child(badge("已安装".to_string(), false));
        }

        let header = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .h(px(67.0))
            .flex_none()
            .px(px(24.0))
            .border_b_1()
            .border_color(border())
            .child(
                div()
                    .size(px(34.0))
                    .rounded(px(8.0))
                    .bg(rgb(icon_bg))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(title_row)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(fg_muted())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(sw.description.clone()),
                    ),
            )
            .child(
                studio::mini("drawer-close", "x", "关闭详情")
                    .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
            );

        let mut tabs: Vec<(DetailTab, &'static str)> = vec![
            (
                DetailTab::Service,
                if sw.is_service { "服务" } else { "已安装" },
            ),
            (DetailTab::Versions, "版本管理"),
        ];
        if sw.is_service {
            tabs.push((DetailTab::Config, "配置文件"));
        }
        if sw.is_service {
            tabs.push((DetailTab::Logs, "日志"));
        }

        let current = tabs.iter().position(|(v, _)| *v == tab).unwrap_or(0);
        let software_id = sw.id.clone();
        let labels = tabs.iter().map(|(_, t)| *t).collect::<Vec<_>>();
        let tab_buttons = self::tabs("software-details", current, labels, cx, move |a, i, cx| {
            a.switch_detail_tab(&software_id, tabs[i].0, cx)
        })
        .segmented();
        let website = sw.website.clone();
        let tabs_row = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_none()
            .gap(px(10.0))
            .child(div().flex_1().min_w_0().child(tab_buttons))
            .child(
                crate::app::command_button("drawer-website", false)
                    .ghost()
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&website)))
                    .child(
                        svg()
                            .size(px(14.0))
                            .data(ui_icon("globe").as_bytes())
                            .text_color(fg_muted()),
                    )
                    .child("官网"),
            );

        let content = match tab {
            DetailTab::Service => self.render_detail_service(sw, cx),
            DetailTab::Versions => self.render_detail_versions(sw, cx),
            DetailTab::Config => self.render_detail_config(sw, cx),
            DetailTab::Logs => self.render_detail_logs(sw, cx),
        };

        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .px(px(24.0))
            .pt(px(16.0))
            .pb(px(16.0))
            .child(tabs_row)
            .when(self.services.installs.contains_key(id), |s| {
                s.child(self.install_status(id, cx))
            })
            .child(
                div()
                    .id("drawer-content")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .pt(px(14.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.drawer_scroll)
                    .child(content),
            );

        div()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .id("drawer-panel")
                    .occlude()
                    .w(px(680.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(surface_color())
                    .shadow_lg()
                    .child(header)
                    .child(body),
            )
            .into_any_element()
    }

    fn render_detail_versions(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        if sw.versions.is_empty() {
            return div()
                .py(px(60.0))
                .flex()
                .justify_center()
                .text_size(px(13.0))
                .text_color(fg_muted())
                .child("暂无可用版本")
                .into_any_element();
        }

        let header = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(30.0))
            .flex_none()
            .border_b_1()
            .border_color(border())
            .text_size(px(12.0))
            .font_weight(WEIGHT_SEMIBOLD)
            .text_color(fg_secondary())
            .child(div().w(px(210.0)).child("库"))
            .child(div().w(px(110.0)).child("版本"))
            .child(div().flex_1().child("是否安装"))
            .child(div().w(px(58.0)).flex().justify_end().child("操作"));

        let rows = sw
            .versions
            .iter()
            .map(|version| {
                let is_installed = version.installed;
                let is_active = version.active;
                let software_id = sw.id.clone();
                let version_id = version.version.clone();
                let label = version.label.clone();
                let version_number = version.version.clone();

                let action: AnyElement = if is_installed {
                    if is_active {
                        div()
                            .text_size(px(12.0))
                            .text_color(fg_muted())
                            .child("使用中")
                            .into_any_element()
                    } else {
                        crate::app::command_button(format!("use-{}-{}", sw.id, version_id), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.use_version(&software_id, &version_id, cx);
                            }))
                            .child("使用")
                            .into_any_element()
                    }
                } else {
                    let install_id = sw.id.clone();
                    let install_version = version.version.clone();
                    crate::app::command_button(
                        format!("install-version-{}-{}", sw.id, version.version),
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.start_install(install_id.clone(), install_version.clone(), cx);
                    }))
                    .child("安装")
                    .into_any_element()
                };

                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .w_full()
                    .h(px(36.0))
                    .border_b_1()
                    .border_color(border_soft())
                    .child(
                        div()
                            .w(px(210.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .overflow_hidden()
                            .child(
                                svg()
                                    .flex_none()
                                    .size(px(14.0))
                                    .data(ui_icon("cloud-download").as_bytes())
                                    .text_color(fg_muted()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.0))
                                    .child(label),
                            ),
                    )
                    .child(div().w(px(110.0)).text_size(px(13.0)).child(version_number))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(13.0))
                            .text_color(if is_installed {
                                success_text_color()
                            } else {
                                fg_muted()
                            })
                            .child(if is_installed { "已安装" } else { "—" }),
                    )
                    .child(div().w(px(58.0)).flex().justify_end().child(action))
                    .into_any_element()
            })
            .collect::<Vec<_>>();

        div()
            .flex()
            .flex_col()
            .w_full()
            .child(header)
            .children(rows)
            .into_any_element()
    }

    fn render_detail_service(&self, sw: &Software, cx: &mut Context<Self>) -> AnyElement {
        let installed_versions = sw.installed_versions();
        let mut panel = div().flex().flex_col().gap(px(14.0)).w_full();

        if sw.is_service {
            let (status_text, detail_text) = if sw.running {
                (
                    format!("运行中 {}", sw.running_port_label())
                        .trim()
                        .to_string(),
                    format!("{} 个运行版本", sw.running_versions().len()),
                )
            } else if installed_versions.is_empty() {
                (
                    "未安装".to_string(),
                    "安装一个版本后即可启动本地服务".to_string(),
                )
            } else {
                (
                    "已停止".to_string(),
                    format!("{} 个已安装版本", installed_versions.len()),
                )
            };
            let status_id = sw.id.clone();
            let service_button = if installed_versions.is_empty() {
                div().into_any_element()
            } else {
                crate::app::command_button(format!("drawer-toggle-{}", sw.id), true)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_service_running(&status_id, cx);
                    }))
                    .child(if sw.running {
                        "停止服务"
                    } else {
                        "启动服务"
                    })
                    .into_any_element()
            };

            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(inset_color())
                    .border_1()
                    .border_color(border())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child("服务状态")
                                    .child(
                                        div()
                                            .mt(px(4.0))
                                            .text_size(px(12.0))
                                            .font_weight(WEIGHT_REGULAR)
                                            .text_color(if sw.running {
                                                success_text_color()
                                            } else {
                                                fg_secondary()
                                            })
                                            .child(status_text),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(fg_muted())
                                    .child(detail_text),
                            ),
                    )
                    .child(service_button),
            );
        }

        if sw.is_service && sw.installed() {
            panel = panel.child(self.service_actions(sw, cx));
            if sw.supports_auth || sw.id == "mongodb" {
                panel = panel.child(self.service_account(sw, cx));
            }
        }
        let title = if sw.is_service {
            "已安装版本"
        } else {
            "已安装的运行时"
        };
        panel = panel.child(
            div()
                .text_size(px(12.0))
                .font_weight(WEIGHT_SEMIBOLD)
                .text_color(fg_secondary())
                .child(title),
        );

        if installed_versions.is_empty() {
            let id = sw.id.clone();
            let version = sw.versions.first().map(|v| v.version.clone());
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .py(px(46.0))
                    .w_full()
                    .rounded(px(10.0))
                    .border_1()
                    .border_color(border())
                    .bg(inset_color())
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(fg_secondary())
                            .child("尚未安装任何版本"),
                    )
                    .when_some(version, |el, version| {
                        el.child(
                            crate::app::command_button(format!("drawer-install-{}", id), true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.start_install(id.clone(), version.clone(), cx);
                                }))
                                .child("一键安装"),
                        )
                    }),
            );
        } else {
            for version in installed_versions {
                let active = version.active;
                let bin = if version.bin_path.is_empty() {
                    version.install_dir.clone()
                } else {
                    version.bin_path.clone()
                };
                panel = panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(border_soft())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(WEIGHT_MEDIUM)
                                        .child(version.version.clone()),
                                )
                                .when(active, |s| {
                                    s.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(success_text_color())
                                            .child("当前使用"),
                                    )
                                })
                                .when(sw.running && version.running, |s| {
                                    s.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(success_text_color())
                                            .child("运行中"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(px(11.0))
                                .text_color(fg_muted())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(bin),
                        )
                        .child(self.version_actions(sw, version, cx)),
                );
            }
        }

        panel.into_any_element()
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
                    .window_control_area(area)
                    .w(px(46.0))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| {
                        s.bg(if is_dark() {
                            primary_soft()
                        } else {
                            rgb(0xf0f0f0)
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

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .w_full()
            .h(px(28.0))
            .px(px(12.0))
            .pl(px(14.0))
            .bg(surface_color())
            .border_t_1()
            .border_color(border_soft())
            .child(
                div()
                    .id("footer-status")
                    .size(px(24.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(primary_soft()))
                    .on_click(|_, window, _| {
                        window.zoom_window();
                    })
                    .child(
                        svg()
                            .size(px(15.0))
                            .data(ui_icon("footer").as_bytes())
                            .text_color(fg_muted()),
                    ),
            )
            .child(
                div()
                    .ml(px(8.0))
                    .flex_1()
                    .text_right()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.0))
                    .text_color(fg_muted())
                    .id("footer-hint")
                    .on_hover(cx.listener(|app, hovered: &bool, _, _| app.hint_paused = *hovered))
                    .child(
                        match (
                            self.route,
                            self.features.toolbox.category,
                            self.features.api.tab,
                        ) {
                            (Route::Tools, 1, _) => {
                                "Ctrl+S 保存到本机  ·  切换笔记保留草稿，退出前请保存"
                            }
                            (Route::Test, _, 2) => {
                                "延迟包含本机客户端开销  ·  停止后等待在途请求结束"
                            }
                            (Route::Test, _, 1) => "可粘贴 cURL，按 Enter 发送请求",
                            (Route::Test, _, 3) => "先选择测试用例，再运行并查看结果",
                            _ => self.route.footer_hints()
                                [self.hint % self.route.footer_hints().len()],
                        },
                    ),
            )
            .into_any_element()
    }

    fn render_software(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::Sizable;
        let viewport = window.viewport_size();
        let width = viewport.width.as_f32() - self.rail_width(window);
        let (total, installed, running) = self.counts();
        let counts = [total, installed, running];
        let status_tabs = StatusFilter::ALL
            .into_iter()
            .enumerate()
            .map(|(i, filter)| {
                let active = self.status_filter == filter;
                let count = counts[i];
                let color = if active { fg_color() } else { fg_secondary() };
                let icon = match filter {
                    StatusFilter::All => svg()
                        .size(px(15.0))
                        .data(ui_icon("layers").as_bytes())
                        .text_color(color)
                        .into_any_element(),
                    StatusFilter::Installed => svg()
                        .size(px(15.0))
                        .data(ui_icon("check").as_bytes())
                        .text_color(color)
                        .into_any_element(),
                    StatusFilter::Running => div()
                        .size(px(15.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(5.0)).rounded_full().bg(rgb(0xbdbdbd)))
                        .into_any_element(),
                };

                gpui_component::tab::Tab::new()
                    .prefix(icon)
                    .label(filter.label())
                    .suffix(
                        div()
                            .text_size(px(12.))
                            .opacity(0.8)
                            .child(count.to_string()),
                    )
            })
            .collect::<Vec<_>>();
        let selected = StatusFilter::ALL
            .iter()
            .position(|f| *f == self.status_filter)
            .unwrap_or_default();
        let filters = tabs("software-status", selected, status_tabs, cx, |a, i, _| {
            a.status_filter = StatusFilter::ALL[i];
            a.software_scroll.set_offset(point(px(0.), px(0.)));
        })
        .segmented()
        .with_size(gpui_component::Size::Medium);
        let search_width = (width * 0.21).clamp(155.0, 300.0);
        let header_right = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .flex_none()
            .child(div().w(px(search_width)).child(self.input_box(
                state::InputId::SoftwareSearch,
                "搜索软件名称或描述",
                cx,
            )))
            .child(self.header_text_button(
                "software-install-root",
                "folder",
                "安装目录",
                cx.listener(|this, _, _, cx| {
                    this.features.forms.install_root = services::root(&this.state.install_root)
                        .display()
                        .to_string();
                    this.overlay = Some(Overlay::Root);
                    cx.notify();
                }),
            ))
            .child(self.header_text_button(
                "software-refresh",
                "refresh",
                "刷新",
                cx.listener(|this, _, _, cx| {
                    this.refresh_software(cx);
                }),
            ));

        let category = CATEGORIES
            .iter()
            .position(|(k, _)| *k == self.category)
            .unwrap_or_default();
        let categories = tabs(
            "software-categories",
            category,
            CATEGORIES.iter().map(|(_, label)| *label),
            cx,
            |a, i, _| {
                a.category = CATEGORIES[i].0.to_owned();
                a.software_scroll.set_offset(point(px(0.), px(0.)));
            },
        )
        .with_size(gpui_component::Size::Medium)
        .menu(true);

        let visible = self.visible_indices();
        let body = if visible.is_empty() {
            self.render_empty_software(cx)
        } else {
            let inner_width = width - 40.0;
            let gap = 14.0;
            let columns = ((inner_width + gap) / (276.0 + gap)).floor() as usize;
            let columns = columns.clamp(1, 6);
            let card_width =
                (inner_width - gap * (columns.saturating_sub(1) as f32)) / columns as f32;
            let cards = visible
                .into_iter()
                .map(|index| {
                    let sw = &self.catalog[index];
                    self.render_software_card(sw, card_width, cx)
                })
                .collect::<Vec<_>>();

            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_stretch()
                .gap(px(gap))
                .w_full()
                .children(cards)
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .bg(surface_color())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .w_full()
                    .px(px(20.0))
                    .pt(px(14.0))
                    .pb(px(6.0))
                    .bg(surface_color())
                    .child(div().w(px(355.)).max_w_full().child(filters))
                    .child(header_right),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(44.0))
                    .px(px(22.0))
                    .bg(surface_color())
                    .border_b_1()
                    .border_color(border())
                    .child(categories),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .px(px(20.0))
                    .pt(px(16.0))
                    .bg(inset_color())
                    .child(
                        div()
                            .id("software-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.software_scroll)
                            .child(body),
                    ),
            )
            .into_any_element()
    }

    fn header_text_button(
        &self,
        id: &'static str,
        icon_name: &'static str,
        label: &'static str,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        command_button(id, false)
            .ghost()
            .on_click(handler)
            .child(
                svg()
                    .size(px(18.0))
                    .data(ui_icon(icon_name).as_bytes())
                    .text_color(fg_secondary()),
            )
            .child(label)
            .into_any_element()
    }

    fn render_empty_software(&self, cx: &mut Context<Self>) -> AnyElement {
        let filtered = !self.features.forms.software_search.trim().is_empty()
            || self.status_filter != StatusFilter::All
            || self.category != "all";
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .py(px(110.0))
            .w_full()
            .child(studio::illustration(0).w(px(160.)).h(px(100.)))
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(fg_secondary())
                    .child("暂无匹配的软件服务"),
            )
            .when(filtered, |s| {
                s.child(
                    crate::app::command_button("clear-software-filters", false)
                        .on_click(cx.listener(|this, _, _, cx| this.reset_filters(cx)))
                        .child("清除筛选"),
                )
            })
            .into_any_element()
    }

    fn render_software_card(
        &self,
        sw: &Software,
        card_width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let asset = brand(&sw.id);
        let icon = asset
            .map(|a| {
                svg()
                    .size(px(24.0))
                    .data(a.svg.as_bytes())
                    .text_color(rgb(a.fg))
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                svg()
                    .size(px(24.0))
                    .data(ui_icon("software").as_bytes())
                    .text_color(accent_color())
                    .into_any_element()
            });
        let icon_bg = asset.map(|a| a.bg).unwrap_or(0xf1f1f1);

        let installed = sw.installed();
        let running = sw.running;
        let state_label = sw.state_label();
        let version_label = sw.version_label();

        let website = sw.website.clone();
        let globe_website = website.clone();
        let card_click_id = sw.id.clone();

        let mut meta = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .mt(px(3.0))
            .flex_wrap()
            .text_size(px(11.0))
            .text_color(if running {
                success_text_color()
            } else {
                fg_secondary()
            });

        if let Some(label) = state_label {
            meta = meta
                .child(
                    div()
                        .size(px(7.0))
                        .flex_none()
                        .rounded_full()
                        .bg(if running { success_color() } else { fg_muted() }),
                )
                .child(label);
        }
        if !version_label.is_empty() {
            if installed || running {
                meta = meta.child(div().w(px(1.0)).h(px(10.0)).flex_none().bg(border()));
            }
            meta = meta.child(
                div()
                    .font_family(MONO)
                    .text_size(px(11.0))
                    .child(version_label),
            );
        }

        // Top-right action: the original shows a switch for installed services,
        // and a website globe for everything else.
        let top_action = if sw.is_service && installed {
            let action_id = sw.id.clone();
            use gpui_component::Sizable;
            gpui_component::switch::Switch::new(format!("service-switch-{}", sw.id))
                .checked(running)
                .accessibility_label(format!("切换 {} 运行状态", sw.name))
                .color(success_color())
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_service_running(&action_id, cx);
                }))
                .into_any_element()
        } else {
            crate::app::command_button(format!("globe-{}", sw.id), false)
                .ghost()
                .size(px(29.))
                .p_0()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&globe_website);
                }))
                .child(
                    svg()
                        .size(px(15.0))
                        .data(ui_icon("globe").as_bytes())
                        .text_color(fg_muted()),
                )
                .into_any_element()
        };

        // Footer action row.
        let mut footer = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.0))
            .pt(px(9.0))
            .flex_none()
            .border_t_1()
            .border_color(border_soft());

        if !sw.versions.is_empty() && installed {
            let manage_id = sw.id.clone();
            footer = footer.child(self.card_button(
                format!("manage-{}", sw.id),
                "管理",
                true,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_drawer(&manage_id, DetailTab::Service, cx);
                }),
            ));
            let versions_id = sw.id.clone();
            footer = footer.child(self.card_button(
                format!("versions-{}", sw.id),
                "版本",
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_drawer(&versions_id, DetailTab::Versions, cx);
                }),
            ));
            if sw.has_config {
                let config_id = sw.id.clone();
                footer = footer.child(self.card_button(
                    format!("config-{}", sw.id),
                    "配置",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_drawer(&config_id, DetailTab::Config, cx);
                    }),
                ));
            }
            if sw.is_service && !sw.log_files.is_empty() {
                let logs_id = sw.id.clone();
                footer = footer.child(self.card_button(
                    format!("logs-{}", sw.id),
                    "日志",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_drawer(&logs_id, DetailTab::Logs, cx);
                    }),
                ));
            }
        } else if sw.versions.is_empty() {
            let website_for_link = website.clone();
            footer = footer
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(fg_muted())
                        .child("暂无适配包"),
                )
                .child(
                    crate::app::command_button(format!("website-{}", sw.id), false)
                        .ghost()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&website_for_link);
                        }))
                        .child("前往官网 ↗"),
                );
        } else {
            let version = sw.versions[0].version.clone();
            let install_id = sw.id.clone();
            let versions_id = sw.id.clone();

            footer = footer
                .justify_between()
                .child(
                    crate::app::command_button(format!("install-{}", sw.id), true)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.start_install(install_id.clone(), version.clone(), cx);
                        }))
                        .child(
                            svg()
                                .size(px(14.0))
                                .data(ui_icon("cloud-download").as_bytes())
                                .text_color(accent_color()),
                        )
                        .child("一键安装"),
                )
                .child(
                    crate::app::command_button(format!("choose-version-{}", sw.id), false)
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_drawer(&versions_id, DetailTab::Versions, cx);
                        }))
                        .child("选择版本")
                        .child(
                            svg()
                                .size(px(12.0))
                                .data(ui_icon("chevron-right").as_bytes())
                                .text_color(fg_secondary()),
                        ),
                );
        }

        div()
            .id(format!("software-card-{}", sw.id))
            .w(px(card_width))
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(8.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(border())
            .bg(surface_color())
            .pt(px(14.0))
            .px(px(16.0))
            // GPUI's text metrics are about 2px taller than Chromium's for this
            // card; trimming the bottom padding keeps every grid row aligned
            // with the original 1280x800 capture (139.39 / 156.78 px rows).
            .pb(px(10.0))
            .cursor_pointer()
            // CSS: box-shadow: 0 2px 4px #00000004
            .shadow(vec![
                BoxShadow::new(px(0.0), px(2.0), rgba(0x00000004).into()).blur_radius(px(4.0)),
            ])
            .hover(|s| {
                s.border_color(primary_ring()).shadow(vec![
                    BoxShadow::new(px(0.0), px(5.0), rgba(0x0000000a).into()).blur_radius(px(16.0)),
                ])
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_drawer(
                    &card_click_id,
                    if installed {
                        DetailTab::Service
                    } else {
                        DetailTab::Versions
                    },
                    cx,
                );
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .size(px(42.0))
                                    .flex_none()
                                    .rounded(px(10.0))
                                    .bg(rgb(icon_bg))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .w_full()
                                            .text_size(px(15.0))
                                            .font_weight(WEIGHT_CARD_TITLE)
                                            .text_color(fg_color())
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(sw.name.clone()),
                                    )
                                    .child(meta),
                            )
                            .child(top_action),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.4))
                            .text_color(fg_secondary())
                            .line_clamp(2)
                            .child(sw.description.clone()),
                    ),
            )
            .child(footer)
            .into_any_element()
    }

    fn card_button(
        &self,
        id: String,
        label: &'static str,
        primary: bool,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        command_button(id, false)
            .h(px(28.))
            .px(px(7.))
            .when(!primary, |b| b.ghost())
            .on_click(handler)
            .child(label)
            .into_any_element()
    }

    fn render_route(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.route {
            Route::Software => self.render_software(window, cx),
            Route::Home => self.dashboard(window, cx),
            Route::Database => self.render_database_workspace(window, cx),
            Route::Ops => self.render_ops_workspace(window, cx),
            Route::Test => self.render_api_lab(window, cx),
            Route::Tools => self.render_toolbox_workspace(window, cx),
            Route::Settings => self.render_settings_workspace(cx),
        }
    }
}

impl Render for GxboardApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.visibility_subscription.is_none() {
            let subscription =
                cx.observe_window_visibility(window, |_this, visibility, _window, _cx| {
                    if !visibility.is_visible() && crate::tray::minimize_to_tray() {
                        crate::tray::hide_main_window();
                    }
                });
            self.visibility_subscription = Some(subscription);
        }
        self.prepare_server_terminal(cx);
        if std::mem::take(&mut self.features.studio.refocus) || window.focused(cx).is_none() {
            window.focus(&self.focus_handle, cx);
        }
        if self.route == Route::Tools
            && self.features.toolbox.category == 1
            && !self.features.studio.terminal_open
        {
            self.prepare_notebook(window, cx)
        }
        let page = self.update_motion(window, cx);
        let nav = self.navigation(window, cx);
        let bar = self.studio_bar(window, cx);
        let side = self.state.settings.layout == "side";
        let workspace = if self.features.studio.terminal_open {
            self.terminal_view(window, cx)
        } else {
            self.render_route(window, cx)
        };
        let palette = self.features.studio.palette.then(|| self.palette_view(cx));
        let tools_editor = self
            .features
            .studio
            .tools_editor
            .then(|| self.tool_picker(cx));
        let account = self.features.home.account.then(|| self.account_dialog(cx));
        let ai = self
            .features
            .home
            .panel
            .then(|| self.render_assistant(window, cx));
        let dock = self.dock_width(window);
        let wizard = self.features.db.adding.then(|| self.render_db_wizard(cx));
        let server = (!self.features.ops.detail.wizard_kind.is_empty())
            .then(|| self.render_server_wizard(&self.features.ops.detail.wizard_kind, cx));
        self.features.active_input = None;
        let toast = self
            .save_error
            .as_ref()
            .map(|e| format!("本地状态未保存 · {e}"))
            .or_else(|| self.toast.clone());

        let overlay_view = match self.overlay.as_ref() {
            Some(Overlay::Root) => Some(self.install_settings(cx)),
            Some(Overlay::Drawer { id, tab }) => Some(self.render_drawer(id, *tab, cx)),
            None => None,
        };

        let motion = !self.state.settings.reduced_motion;
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .bg(bg_color())
            .pr(px(dock))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .overflow_hidden()
                    .child(workspace)
                    .with_animation(
                        format!("workspace-enter-{page}"),
                        studio::ease(165, motion),
                        |el, v| {
                            el.relative()
                                .top(px((1. - v) * 5.))
                                .opacity(0.68 + v * 0.32)
                        },
                    ),
            )
            .when(
                self.route != Route::Home && !self.features.studio.terminal_open,
                |s| s.child(self.render_footer(cx)),
            )
            .when_some(self.drag_surface(cx), |s, overlay| s.child(overlay))
            .when_some(ai, |s, pane| s.child(pane))
            .when_some(self.assistant_drag(cx), |s, drag| s.child(drag))
            .when_some(overlay_view, |el, view| {
                el.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .size_full()
                        .bg(rgba(0x00000026))
                        .id("overlay-backdrop")
                        .occlude()
                        .on_click(cx.listener(|this, _, _, cx| this.close_overlay(cx))),
                )
                .child(view)
            })
            .when_some(self.home_info(cx), |el, v| el.child(v))
            .when_some(wizard, |el, w| {
                el.child(div().absolute().inset_0().child(w).with_animation(
                    "wizard-in",
                    studio::ease(180, motion),
                    |el, v| el.opacity(0.58 + v * 0.42).top(px((1. - v) * 5.)),
                ))
            })
            .when_some(server, |el, w| el.child(w))
            .when_some(account, |s, a| s.child(a))
            .when_some(tools_editor, |s, p| s.child(p))
            .when_some(palette, |s, p| s.child(p))
            .when_some(self.features.settings.guide, |s, i| {
                s.child(self.guide(i, cx))
            })
            .when_some(toast, |el, text| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(42.0))
                        .left(px(24.0))
                        .max_w(px(590.))
                        .id("toast")
                        .px(px(14.0))
                        .py(px(9.0))
                        .rounded(px(9.0))
                        .bg(rgb(0x202222))
                        .text_color(rgb(0xffffff))
                        .text_size(px(12.0))
                        .shadow_lg()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            cx.notify();
                        }))
                        .child(text)
                        .with_animation(
                            format!("toast-in-{}", self.toast_sequence),
                            studio::ease(150, motion),
                            |el, v| el.bottom(px(36. + 6. * v)).opacity(v),
                        ),
                )
            });

        div()
            .id("gxboard-root")
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::studio_keys))
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .size_full()
            .bg(bg_color())
            .text_color(fg_color())
            .font_family(FONT)
            .text_size(px(14.0))
            .child(
                div()
                    .flex()
                    .size_full()
                    .when(!side, |s| s.flex_col())
                    .child(nav)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .child(bar)
                            .child(content),
                    ),
            )
    }
}
