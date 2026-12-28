use crate::ui::workspace as ws;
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
mod cast;
mod dialogs;
mod feedback;
mod files;
mod home_ui;
mod insights;
mod ops_extra_ui;
#[cfg(test)]
pub(crate) use ops_extra_ui::{deployment_batch, remote_text};
mod acp;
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

// 自绘标题栏不会显示系统标题，额外标记开发版，避免在错误的工作区录入数据。
const APP_NAME: &str = if crate::DEVELOPMENT {
    "qingye_board Dev"
} else {
    "qingye_board"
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

/// 卡片和详情取相同的服务图标和原始品牌配色，确保同一服务在卡片和详情中能直接对应。
fn software_icon(id: &str, size: f32) -> Div {
    let asset = brand(id);
    let source = asset.map_or_else(|| ui_icon("software"), |a| a.svg);
    ws::brand_tile(size, asset.map_or(0xf1f1f1, |a| a.bg)).child(
        svg()
            .size(px((size * 0.58).round()))
            .data(source.as_bytes())
            .text_color(rgb(asset.map_or(0x343436, |a| a.fg))),
    )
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
                "连接服务器后可以浏览远程文件，支持上传下载与在线编辑",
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
    Install { id: String, version: String },
    Details { id: String, tab: DetailTab },
}

pub struct GxboardApp {
    route: Route,
    catalog: Vec<Software>,
    status_filter: StatusFilter,
    category: String,
    focus_handle: FocusHandle,
    software_scroll: ScrollHandle,
    detail_scroll: ScrollHandle,
    overlay: Option<Overlay>,
    dialog: Option<(dialogs::Kind, gpui_component::dialog::DialogId)>,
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
        settings_ui::init_providers(&mut state.settings, &mut features);
        features.forms.ai_base = state.settings.ai_base_url.clone();
        features.forms.ai_model = state.settings.ai_model.clone();
        features.forms.ai_key = state.settings.ai_api_key.clone();
        features.forms.dav_folder = state.webdav.folder.clone();
        features.forms.dav_user = state.webdav.username.clone();
        features.forms.dav_password = state.webdav.password.clone();
        features.api.tab = 1;
        features.notes.load_drafts();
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
        let app = Self {
            route: Route::Home,
            catalog,
            status_filter: StatusFilter::All,
            category: "all".to_string(),
            focus_handle: cx.focus_handle(),
            software_scroll: ScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            overlay: None,
            dialog: None,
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
        };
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

    fn persist(&mut self) {
        let mut snapshot = self.state.clone();
        snapshot.ssh_profiles.retain(|p| !p.is_local_config());
        snapshot.software = Some(self.catalog.clone());
        self.save_error = snapshot.save().err();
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
        self.features.studio.refocus = true;
        self.features.studio.palette = false;
        self.features.assistant.follow = false;
        self.features.studio.tools_editor = false;
        self.route = route;
        self.hint = 0;
        self.overlay = None;
        self.features.active_input = None;
        self.software_scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    fn open_software_details(&mut self, id: &str, tab: DetailTab, cx: &mut Context<Self>) {
        self.prepare_detail(id, tab, cx);
        self.overlay = Some(Overlay::Details {
            id: id.to_string(),
            tab,
        });
        self.detail_scroll.set_offset(point(px(0.0), px(0.0)));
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
            && !self.composer_focused(_window, cx)
            && self.features.db.panel.view < 3
            && self.features.db.wizard.confirm.is_none()
            && self
                .selected_db_profile()
                .is_some_and(|p| p.kind != "redis")
        {
            self.db_run_sql(cx);
            cx.stop_propagation();
        }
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

    fn software_details(
        &self,
        dialog: gpui_component::dialog::Dialog,
        id: &str,
        tab: DetailTab,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> gpui_component::dialog::Dialog {
        let Some(sw) = self.catalog.iter().find(|s| s.id == id) else {
            return dialog.title("软件已移除");
        };
        let badge = |label: String, live: bool| -> AnyElement {
            div()
                .h(px(20.0))
                .px(px(6.0))
                .rounded(px(5.0))
                .bg(if live {
                    success_color().opacity(0.11)
                } else {
                    hover_fill()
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
            .pr_6()
            .child(software_icon(&sw.id, 34.))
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
        let tab_buttons = section_tabs("software-details", current, labels, cx, move |a, i, cx| {
            a.open_software_details(&software_id, tabs[i].0, cx)
        });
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
            .w_full()
            .h(height)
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
                    .track_scroll(&self.detail_scroll)
                    .child(content),
            );

        dialog.title(header).w(px(720.)).child(body)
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
                let version_number = version
                    .detected_version
                    .clone()
                    .unwrap_or_else(|| version.version.clone());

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
                        this.confirm_install(install_id.clone(), install_version.clone(), cx);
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
                            .child(if is_active {
                                "现用"
                            } else if is_installed {
                                "已安装"
                            } else {
                                "可安装"
                            }),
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
                                    this.confirm_install(id.clone(), version.clone(), cx);
                                }))
                                .child("安装…"),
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

    fn render_footer(&self, radius: Pixels, cx: &mut Context<Self>) -> AnyElement {
        // 有页脚的工具把短提示放在已有状态区，避免覆盖编辑内容和列表底部的操作。
        // 悬停可读完整文本。存储故障仍用独立常驻浮层，不能被下一条成功通知替换。
        if let Some(message) = self.toast.clone() {
            let full = message.clone();
            return div()
                .id("footer-message")
                .h(px(27.))
                .flex_none()
                .w_full()
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(15.))
                // GPUI 的矩形裁剪无法遮住子背景，常规与消息页脚都按外框内径收圆。
                .rounded_b(radius)
                .bg(rail_color())
                .border_t_1()
                .border_color(border_soft())
                .child(kit_icon("info", 15., tone(0)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .child(message),
                )
                .child(kit_icon("x", 14., fg_muted()))
                .cursor_pointer()
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(full.clone()).build(w, cx)
                })
                .on_click(cx.listener(|a, _, _, cx| {
                    a.toast = None;
                    cx.notify()
                }))
                .with_animation(
                    format!("footer-feedback-{}", self.toast_sequence),
                    studio::ease(crate::ui::motion::FEEDBACK, !cx.reduce_motion()),
                    |s, t| s.opacity(0.6 + 0.4 * t),
                )
                .into_any_element();
        }
        div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .w_full()
            .h(px(27.0))
            .flex_none()
            .px(px(12.0))
            .pl(px(14.0))
            // GPUI 的矩形裁剪无法遮住子背景，常规与消息页脚都按外框内径收圆。
            .rounded_b(radius)
            .bg(rail_color())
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
        let viewport = window.viewport_size();
        let width = viewport.width.as_f32() - self.rail_width(window) - self.dock_width(window);
        let (total, installed, running) = self.counts();
        let counts = [total, installed, running];
        // 筛选条件是互斥的，使用分段选择保留数量和滚动复位逻辑，给安装操作留出主按钮层级。
        let selected = StatusFilter::ALL
            .iter()
            .position(|&f| f == self.status_filter)
            .unwrap_or_default();
        let filters = section_tabs(
            "software-filter",
            selected,
            StatusFilter::ALL
                .into_iter()
                .enumerate()
                .map(|(i, f)| format!("{}  {}", f.label(), counts[i])),
            cx,
            |a, i, _| {
                a.status_filter = StatusFilter::ALL[i];
                a.software_scroll.set_offset(Default::default());
            },
        );
        let search_width = (width * 0.24).clamp(158., 330.);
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
        .gap(px(10.))
        .menu(true);

        let visible = self.visible_indices();
        let body = if visible.is_empty() {
            self.render_empty_software(cx)
        } else {
            // 预留外缘和滚动条；按实际可用宽度计算，避免最后一张卡片单独换行。
            let inner_width = (width - 48.).max(1.);
            let gap = 12.;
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
            .child(ws::header().child(categories))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .w_full()
                    .px(px(20.0))
                    .py(px(12.))
                    .flex_none()
                    .border_b_1()
                    .border_color(border_soft())
                    .child(div().w(px(318.)).max_w_full().child(filters))
                    .child(header_right),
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
                    .bg(rail_color())
                    .child(
                        div()
                            .id("software-scroll")
                            .flex_1()
                            .min_h(px(0.0))
                            .w_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.software_scroll)
                            .pb(px(16.))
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
        ws::empty(
            &crate::ui::art::FOLDER,
            "暂无匹配的软件服务",
            if filtered {
                "调整分类或清空筛选后再试"
            } else {
                "刷新软件列表后再试"
            },
        )
        .py(px(78.))
        .w_full()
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
            .text_size(px(12.))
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
                    .text_size(px(12.))
                    .child(version_label),
            );
        }

        // 已安装的服务保留开关，其他项目从同一位置访问官网。
        let top_action = if sw.is_service && installed {
            let action_id = sw.id.clone();
            use gpui_component::Sizable;
            crate::ui::form::switch(format!("service-switch-{}", sw.id))
                .checked(running)
                .accessibility_label(format!("切换 {} 运行状态", sw.name))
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

        // 底部操作允许换行，避免长版本号或多个管理操作挤出卡片。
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
                    this.open_software_details(&manage_id, DetailTab::Service, cx);
                }),
            ));
            let versions_id = sw.id.clone();
            footer = footer.child(self.card_button(
                format!("versions-{}", sw.id),
                "版本",
                false,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_software_details(&versions_id, DetailTab::Versions, cx);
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
                        this.open_software_details(&config_id, DetailTab::Config, cx);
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
                        this.open_software_details(&logs_id, DetailTab::Logs, cx);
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
                    crate::app::command_button(format!("install-{}", sw.id), false)
                        .text_color(accent_ink())
                        .border_color(primary_ring())
                        .bg(primary_soft())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.confirm_install(install_id.clone(), version.clone(), cx);
                        }))
                        .child(
                            svg()
                                .size(px(14.0))
                                .data(ui_icon("cloud-download").as_bytes())
                                .text_color(accent_ink()),
                        )
                        .child("安装…"),
                )
                .child(
                    crate::app::command_button(format!("choose-version-{}", sw.id), false)
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_software_details(&versions_id, DetailTab::Versions, cx);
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

        // 卡片悬停仅改变表面，不改变尺寸；子按钮继续中断冒泡。
        ws::panel()
            .id(format!("software-card-{}", sw.id))
            .w(px(card_width))
            .flex_none()
            .justify_between()
            .gap(px(12.))
            .pt(px(16.))
            .px(px(16.))
            .pb(px(12.))
            .cursor_pointer()
            .hover(|s| {
                s.border_color(field_border())
                    .bg(surface_color().blend(hover_fill()))
            })
            .active(|s| s.bg(picked_color()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_software_details(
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
                            .child(software_icon(&sw.id, 42.))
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
                            .text_size(px(13.))
                            .line_height(px(20.))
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
            Route::Settings => self.render_settings_workspace(window, cx),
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
        if self.dialog.is_none()
            && (std::mem::take(&mut self.features.studio.refocus) || window.focused(cx).is_none())
        {
            window.focus(&self.focus_handle, cx);
        }
        if self.route == Route::Tools && self.features.toolbox.category == 1 {
            self.prepare_notebook(window, cx)
        }
        let page = self.update_motion(window, cx);
        #[cfg(all(debug_assertions, feature = "dev-tools"))]
        crate::development::remember_page(page);
        let frame = self.frame(window);
        let bar = self.studio_bar(window, cx);

        // 连接可能在后台完成，只有用户正在查看的主机应用才按需初始化。
        self.prepare_host_apps(cx);
        let workspace = self.render_route(window, cx);
        let ai = self
            .features
            .home
            .panel
            .then(|| self.render_assistant(window, cx));
        let dock = self.dock_width(window);
        self.sync_dialog(window, cx);
        if self.dialog.is_none() {
            self.features.active_input = None;
        }
        let toast = self
            .save_error
            .as_ref()
            .map(|e| format!("本地状态未保存 · {e}"))
            .or_else(|| self.toast.clone().filter(|_| self.route == Route::Home));

        let motion = !self.state.settings.reduced_motion && crate::ui::motion::enabled(window, cx);
        // 工具页、助手和状态条始终在同一个面板里。三种位置共享子树，切换只改变外侧占位。
        let radius = px(if frame.edge > 10. { 21. } else { 14. });
        let content = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w_0()
            .rounded(radius)
            .border_1()
            .border_color(border())
            .shadow_lg()
            .overflow_hidden()
            .bg(surface_color())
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
                        // 页面切换只淡入内容，保持编辑器、表格和鼠标命中位置固定。
                        studio::ease(crate::ui::motion::REVEAL, motion),
                        |el, v| el.opacity(0.65 + v * 0.35),
                    ),
            )
            .when(self.route != Route::Home, |s| {
                s.child(self.render_footer(radius - px(1.), cx))
            })
            .when_some(self.drag_surface(cx), |s, overlay| s.child(overlay))
            .when_some(ai, |s, pane| s.child(pane))
            .when_some(self.assistant_drag(cx), |s, drag| s.child(drag))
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
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .size_full()
            .bg(bg_color())
            .text_color(fg_color())
            // 窗口正文继承与原生控件相同的字体，独立的字标和等宽区保留自己的覆盖。
            .font_family(ui_font(cx))
            .text_size(px(typography().body))
            .relative()
            .child(studio::desk_texture())
            .child(bar)
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .px(px(frame.edge))
                    .when(frame.side, |s| s.child(self.side_nav(frame, cx)))
                    .child(content),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .flex_none()
                    .h(px(frame.foot))
                    .items_center()
                    .justify_center()
                    .when(frame.bottom, |s| s.child(self.horizontal_nav(frame, cx))),
            )
    }
}
