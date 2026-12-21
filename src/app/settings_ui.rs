use super::{GxboardApp, Route, color_svg, kit_icon, state::InputId};
use crate::theme::*;
use crate::ui::workspace as ws;
use gpui::prelude::*;
use gpui::*;
use gpui_component::dialog::{Dialog, DialogFooter};
use gpui_component::{Disableable, ElementExt};

mod providers;
pub(super) use providers::init_providers;
const SECTIONS: [(&str, &str, &str); 6] = [
    (
        "外观",
        "palette",
        "主题 亮色 暗色 跟随系统 配色主题 界面布局 顶部导航 底部 Dock 侧边导航 侧栏",
    ),
    (
        "常规与托盘",
        "monitor",
        "系统托盘 关闭时最小化 开机自启动 新手引导",
    ),
    (
        "数据库",
        "database",
        "表注释 显示字段类型 SQL 确认 查询 新增 修改 删除 Redis 自动执行",
    ),
    (
        "AI 助手",
        "sparkles",
        "服务商 模型 接口 API Key OpenAI DeepSeek",
    ),
    ("更新管理", "cloud-download", "软件版本 检查更新"),
    ("关于我们", "info", "qingye_board 版本"),
];

const OPTIONS: &[(usize, &str, &str, &str)] = &[
    (0, "theme", "主题", "亮色 浅色 暗色 深色 跟随系统"),
    (0, "color", "配色主题", "强调色 自定义颜色"),
    (0, "layout", "界面布局", "顶部导航 底部 Dock 侧边导航 侧栏"),
    (0, "reduce-motion", "减少动态效果", "动画 动效"),
    (1, "tray", "启用系统托盘", "后台运行"),
    (1, "close-tray", "关闭时最小化到托盘", "隐藏窗口"),
    (1, "startup", "开机自启动", "登录系统启动"),
    (1, "guide", "新手引导", "示例 SQL 练习场"),
    (2, "comments", "显示表注释", "按注释搜索"),
    (2, "column-types", "显示字段类型", "查询结果 列名"),
    (2, "confirm-query", "查询前确认", "AI SQL SELECT SHOW DESC"),
    (2, "confirm-insert", "新增前确认", "AI SQL INSERT"),
    (2, "confirm-update", "修改前确认", "AI SQL UPDATE"),
    (2, "confirm-delete", "删除前确认", "AI SQL DELETE"),
    (2, "auto-redis", "Redis 只读命令", "自动执行 GET TTL"),
    (
        3,
        "provider",
        "服务商",
        "OpenAI DeepSeek 深度求索 Ollama 自定义 供应商 Claude Codex ACP OpenCode Gemini CLI",
    ),
    (3, "API Base URL", "API Base URL", "接口 服务地址"),
    (3, "模型", "模型", "模型名称"),
    (3, "API Key（选填）", "API Key", "密钥"),
    (
        3,
        "tools",
        "系统操作",
        "授权 权限 工具调用 Function Calling 指令",
    ),
    (4, "update", "检查更新", "软件版本 发布"),
    (5, "about", "关于 qingye_board", "版本 技术方向"),
];

fn caption(text: &'static str) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(21.))
        .text_color(fg_color())
        .font_weight(WEIGHT_SEMIBOLD)
        .child(text)
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(fg_muted())
        .child(text.into())
}

fn rule() -> Div {
    div().h(px(1.)).w_full().bg(border_soft())
}

fn preview(theme: &str) -> impl IntoElement {
    let mut source = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="524" height="210" viewBox="0 0 262 105"><defs><clipPath id="a"><path d="M150 0H262V105H114Z"/></clipPath></defs>"##,
    );
    for dark in [false, true] {
        if (theme == "dark" && !dark) || (theme == "light" && dark) {
            continue;
        }
        // 缩略图使用工作台的浮动导航与闪电标识，避免在 Windows 上展示其他系统的窗口控制。
        let [bg, window, left, ink, dim, stroke, field] = if dark {
            [
                "#0a0a0b", "#1c1c1e", "#161618", "#f2f2f4", "#424244", "#49494c", "#111113",
            ]
        } else {
            [
                "#e9e9eb", "#fdfdfe", "#f5f5f7", "#19191a", "#e1e1e4", "#dcdcdf", "#efeff1",
            ]
        };
        let clip = if dark && theme == "system" {
            r#"clip-path="url(#a)""#
        } else {
            ""
        };
        source.push_str(&format!(r##"<g {clip}><rect width="262" height="105" fill="{bg}"/><path fill="{ink}" d="M59 8 47 19h7l-3 10 12-12h-7Z"/><rect x="79" y="10" width="104" height="16" rx="8" fill="{window}" stroke="{stroke}"/><path stroke="{dim}" stroke-width="4" stroke-linecap="round" d="M90 18h1m13 0h1m51 0h1m13 0h1"/><rect x="114" y="13" width="32" height="10" rx="5" fill="{ink}"/><rect x="41" y="33" width="180" height="84" rx="11" fill="{window}"/><rect x="50" y="43" width="44" height="67" rx="6" fill="{left}"/><path stroke="{dim}" stroke-width="4" stroke-linecap="round" d="M58 53h22M58 65h14M58 77h24M109 53h49"/><rect x="107" y="65" width="89" height="24" rx="5" fill="{field}" stroke="{stroke}"/><path stroke="{dim}" stroke-width="3" d="M116 74H183M116 81H164"/></g>"##));
    }
    source.push_str("</svg>");
    color_svg(&source, 262., 105.)
}

impl GxboardApp {
    pub(super) fn render_settings_workspace(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let section = self.features.settings.section.min(SECTIONS.len() - 1);
        let needle = self.features.forms.settings_search.trim().to_lowercase();
        // 设置和业务页共享侧栏，菜单自身滚动，折页与标题始终停在原位。
        let compact = self.features.panes.compact == Some(true);
        let side = ws::rail(if compact { 178. } else { 214. })
            .child(ws::heading("settings", "设置"))
            .child(
                div()
                    .id("settings-menu")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(SECTIONS.iter().enumerate().map(|(i, &(label, icon, _))| {
                        let active = section == i && needle.is_empty();
                        let fg = if active { accent_ink() } else { fg_secondary() };
                        ws::item(format!("settings-nav-{i}"), active)
                            .h(px(39.))
                            .when(active, |s| s.font_weight(WEIGHT_SEMIBOLD))
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.settings_open_section(i, cx)),
                            )
                            .child(kit_icon(icon, 16., fg))
                            .child(label)
                    })),
            );
        // 把搜索框放在滚动区外，定位设置项不会带走当前搜索词与输入焦点。
        let mut main = div()
            .w_full()
            .max_w(px(888.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(12.));
        let title = div()
            .w_full()
            .max_w(px(888.))
            .flex_none()
            .h(px(62.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.))
                    .font_weight(WEIGHT_CARD_TITLE)
                    .child(if needle.is_empty() {
                        SECTIONS[section].0
                    } else {
                        "搜索结果"
                    }),
            )
            .child(
                div()
                    .w(px(if compact { 176. } else { 270. }))
                    .min_w_0()
                    .child(self.input_box(InputId::SettingsSearch, "搜索设置", cx)),
            );
        let mut found = false;
        if needle.is_empty() {
            found = true;
            let page = match section {
                0 => self.render_settings_appearance(cx),
                1 => self.render_settings_general(cx),
                2 => self.render_settings_database(cx),
                3 => self.render_settings_ai(cx),
                4 => self.render_settings_update(cx),
                _ => self.render_settings_about(),
            };
            // 只在切换栏目时入场，修改开关或输入地址不会重启动画。
            main = main.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(16.))
                    .child(page)
                    .with_animation(
                        ("settings-section", section),
                        crate::ui::ease(
                            crate::ui::motion::REVEAL,
                            crate::ui::motion::enabled(window, cx),
                        ),
                        |s, v| s.opacity(0.7 + v * 0.3),
                    ),
            );
        } else {
            for &(i, id, title, keywords) in OPTIONS {
                let (group, icon, _) = SECTIONS[i];
                let info = format!("{group}  /  {keywords}");
                if !format!("{title} {info}").to_lowercase().contains(&needle) {
                    continue;
                }
                found = true;
                main = main.child(
                    ws::item(format!("setting-hit-{id}"), false)
                        .gap(px(12.))
                        .p(px(12.))
                        .bg(rail_color())
                        .child(kit_icon(icon, 18., fg_secondary()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .gap_1()
                                .child(
                                    div()
                                        .font_weight(WEIGHT_SEMIBOLD)
                                        .text_size(px(14.))
                                        .child(super::feedback::highlight(title, &needle)),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(fg_secondary())
                                        .child(super::feedback::highlight(&info, &needle)),
                                ),
                        )
                        .child(kit_icon("chevron-right", 16., fg_secondary()))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            a.settings_open_section(i, cx);
                            if i == 3 && matches!(id, "模型" | "API Base URL" | "API Key（选填）")
                            {
                                a.features.settings.acp_tab = false;
                            }
                            a.features.settings.locate = id;
                            a.features.settings.scroll_pending.set(true);
                            cx.notify()
                        })),
                );
            }
        }
        if !found {
            main = main.child(
                ws::empty(
                    &crate::ui::art::FOLDER,
                    "没有匹配的设置项",
                    format!("检查「{needle}」的拼写，或换个关键词"),
                )
                .py(px(48.)),
            )
        }
        let padding = if compact { 14. } else { 26. };
        ws::split(false)
            .child(side)
            .child(
                ws::document()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .px(px(padding))
                            .flex_none()
                            .border_b_1()
                            .border_color(border_soft())
                            .child(title),
                    )
                    .child(
                        div()
                            .id(format!("settings-body-{section}"))
                            .track_scroll(&self.features.settings.scroll)
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .overflow_y_scroll()
                            .px(px(padding))
                            .pt(px(20.))
                            .pb(px(36.))
                            .child(main),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        let cfg = &self.state.settings;
        // 助手与设置面板共用这条更新路径，正在播放的导航动画也要立即响应偏好。
        cx.set_reduce_motion(cfg.reduced_motion);
        apply_theme(&cfg.theme, &cfg.accent);
        sync_components(cx);
        self.persist();
        cx.notify()
    }

    fn render_settings_appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        let cfg = &self.state.settings;
        let themes = [
            ("light", "亮色", "sun"),
            ("dark", "暗色", "moon"),
            ("system", "跟随系统", "monitor"),
        ]
        .into_iter()
        .map(|(key, label, icon)| {
            let selected = cfg.theme == key;
            div()
                .id(format!("appearance-{key}"))
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .h(px(150.))
                .p(px(4.))
                .border_1()
                .rounded(px(12.))
                .border_color(if selected { accent_color() } else { border() })
                .cursor_pointer()
                .hover(|s| s.border_color(accent_color()))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.state.settings.theme = key.into();
                    app.apply_appearance(cx)
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(105.))
                        .rounded(px(8.))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(preview(key)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .gap(px(7.))
                        .text_size(px(13.))
                        .child(kit_icon(icon, 15., fg_secondary()))
                        .child(label)
                        .child(div().flex_1())
                        .when(selected, |s| s.child(check_mark())),
                )
        });
        // 色板名称和实际绘制保持一致，黑白在深色外观中显示为白色。
        let colors = ACCENTS.iter().map(|&(key, name, c)| {
            let c = swatch_rgb(key, c);
            let active = cfg.accent == key || (cfg.accent == "cyan" && key == "teal");
            div()
                .id(format!("palette-{key}"))
                .aria_label(name)
                .flex_none()
                .size(px(32.))
                .rounded_full()
                .border_2()
                .border_color(if active { rgb(c) } else { transparent() })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.opacity(0.8))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.state.settings.accent = key.into();
                    app.features.settings.custom = false;
                    app.apply_appearance(cx)
                }))
                .child(div().rounded_full().size(px(24.)).bg(rgb(c)))
        });
        // 预览展示的是同一工作区三个停靠位置，窄窗口仅保留位置示意和名称。
        let layouts = super::studio::LAYOUTS.into_iter().map(|(key, label, _)| {
            let active = cfg.layout == key;
            let color = if active { accent_color() } else { fg_muted() };
            div()
                .id(format!("layout-{key}"))
                .flex_1()
                .min_w_0()
                .h(px(96.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .border_1()
                .rounded(px(12.))
                .cursor_pointer()
                .border_color(if active { accent_color() } else { border() })
                .bg(if active {
                    primary_soft()
                } else {
                    surface_color()
                })
                .hover(|s| s.border_color(accent_color()))
                .on_click(cx.listener(move |app, _, _, cx| app.move_navigation(key, cx)))
                .child(
                    div()
                        .w(px(78.))
                        .h(px(46.))
                        .p(px(4.))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(border())
                        .bg(bg_color())
                        .flex()
                        .gap(px(3.))
                        .when(key == "top", |s| s.flex_col())
                        .when(key == "bottom", |s| s.flex_col_reverse())
                        .child(
                            div()
                                .rounded_full()
                                .bg(color)
                                .when(key == "side", |s| s.w(px(7.)))
                                .when(key != "side", |s| s.h(px(6.)).mx(px(10.))),
                        )
                        .child(div().flex_1().rounded(px(3.)).bg(picked_color())),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(13.))
                        .child(label)
                        .when(active, |s| s.child(kit_icon("check", 14., color))),
                )
        });
        let layouts = layouts.collect::<Vec<_>>();
        let custom = self.features.settings.custom;
        let accent_name = ACCENTS
            .iter()
            .find(|(id, _, _)| *id == cfg.accent)
            .map_or(cfg.accent.as_str(), |(_, name, _)| name);
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.setting_anchor("theme", caption("主题")))
                    .child(div().flex().gap(px(12.)).children(themes)),
            )
            .child(rule())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(self.setting_anchor("color", caption("配色主题")))
                            .child(muted(accent_name.to_owned())),
                    )
                    .child(
                        div()
                            .min_h(px(50.))
                            .border_1()
                            .border_color(border())
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(2.))
                            .px(px(10.))
                            .children(colors)
                            .child(
                                div()
                                    .id("custom-color")
                                    .size(px(24.))
                                    .ml(px(4.))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .overflow_hidden()
                                    .bg(linear_gradient(
                                        45.,
                                        linear_color_stop(rgb(0x7c3aed), 0.),
                                        linear_color_stop(rgb(0x00cda3), 1.),
                                    ))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.features.settings.custom =
                                            !app.features.settings.custom;
                                        app.features.forms.custom_accent =
                                            format!("#{:06x}", accent_rgb());
                                        cx.notify()
                                    })),
                            )
                            .child(div().flex_1())
                            .child(muted("用于按钮、开关和选中高亮的强调色")),
                    )
                    .when(custom, |s| {
                        s.child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .items_center()
                                .child(div().w(px(140.)).child(self.input_box(
                                    InputId::CustomAccent,
                                    "#RRGGBB",
                                    cx,
                                )))
                                .child(self.action(
                                    "apply-custom",
                                    "自定义配色",
                                    true,
                                    cx,
                                    |app, cx| {
                                        let hex = app
                                            .features
                                            .forms
                                            .custom_accent
                                            .trim()
                                            .trim_start_matches('#');
                                        if hex.len() == 6 && u32::from_str_radix(hex, 16).is_ok() {
                                            app.state.settings.accent = format!("#{hex}");
                                            app.apply_appearance(cx)
                                        } else {
                                            app.set_toast("请输入 6 位十六进制颜色", cx)
                                        }
                                    },
                                )),
                        )
                    }),
            )
            .child(rule())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(self.setting_anchor("layout", caption("界面布局")))
                    .child(div().flex().gap(px(12.)).children(layouts)),
            )
            .child(rule())
            .child(self.setting_toggle(
                "reduce-motion",
                "减少动态效果",
                "面板、向导和通知直接显示。",
                |s| &mut s.reduced_motion,
                cx,
            ))
            .into_any_element()
    }

    fn setting_anchor(&self, id: &str, block: Div) -> Div {
        if self.features.settings.locate != id {
            return block;
        }
        let scroll = self.features.settings.scroll.clone();
        let pending = self.features.settings.scroll_pending.clone();
        block
            .bg(primary_soft())
            .relative()
            .border_l_2()
            .border_color(accent_color())
            .rounded_md()
            .on_prepaint(move |bounds, _, cx| {
                if pending.replace(false) {
                    cx.defer(move |cx| {
                        let gap = bounds.origin.y - scroll.bounds().origin.y;
                        scroll.set_offset(point(
                            px(0.),
                            (scroll.offset().y - gap + px(68.)).min(px(0.)),
                        ));
                        cx.refresh_windows()
                    })
                }
            })
    }
    fn setting_toggle(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        field: fn(&mut crate::store::Settings) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 调试窗口必须可被监听器关闭，系统级设置保持禁用并展示实际状态。
        let dev_locked = crate::DEVELOPMENT && matches!(id, "tray" | "close-tray" | "startup");
        let checked = !dev_locked && *field(&mut self.state.settings.clone());
        self.setting_anchor(id, div())
            .flex()
            .items_center()
            .gap(px(18.))
            .min_h(px(64.))
            .px(px(16.))
            .py(px(10.))
            .w_full()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .font_weight(WEIGHT_MEDIUM)
                            .child(title),
                    )
                    .child(muted(description)),
            )
            .child(
                crate::ui::form::switch(id)
                    .accessibility_label(title)
                    .disabled(dev_locked)
                    .checked(checked)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let settings = &mut app.state.settings;
                        let current = field(settings);
                        *current = !*current;
                        if id == "reduce-motion" {
                            app.apply_appearance(cx);
                            return;
                        }
                        if id == "startup" {
                            crate::tray::set_launch_at_startup(settings.launch_at_startup)
                        }
                        if matches!(id, "tray" | "close-tray") {
                            crate::tray::configure(
                                settings.tray_enabled,
                                settings.close_to_tray,
                                settings.minimize_to_tray,
                            );
                        }
                        app.persist();
                        cx.notify()
                    })),
            )
            .into_any_element()
    }

    fn render_settings_general(&self, cx: &mut Context<Self>) -> AnyElement {
        // 系统行为归为一组，行间细线比每个开关各自带边框更容易扫读。
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(caption("系统与启动"))
            .child(
                ws::panel()
                    .flex_none()
                    .child(self.setting_toggle(
                        "tray",
                        "启用系统托盘",
                        "在任务栏显示图标，可从托盘恢复窗口。",
                        |s| &mut s.tray_enabled,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "close-tray",
                        "关闭时最小化到托盘",
                        "关闭窗口后继续在后台运行。",
                        |s| &mut s.close_to_tray,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "startup",
                        "开机自启动",
                        "登录系统时启动 qingye_board。",
                        |s| &mut s.launch_at_startup,
                        cx,
                    )),
            )
            .child(
                self.setting_anchor("guide", ws::panel().flex_row())
                    .items_center()
                    .min_h(px(66.))
                    .px(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(3.))
                            .child(div().text_size(px(13.)).child("新手引导"))
                            .child(muted("试用本地查询，认识连接、搜索和助手入口。")),
                    )
                    .child(self.action(
                        "guide-start",
                        "重新开始引导",
                        false,
                        cx,
                        |app, cx| {
                            app.go(Route::Home, cx);
                            app.features.home.panel = false;
                            app.features.settings.guide = Some(0)
                        },
                    )),
            )
            .child(
                muted(if crate::DEVELOPMENT {
                    "开发模式下关闭窗口会退出应用，托盘和开机自启动已停用。"
                } else {
                    "单击托盘图标恢复窗口，右键打开快捷菜单。"
                })
                .mt(px(8.)),
            )
            .into_any_element()
    }

    pub(in crate::app) fn guide(&self, dialog: Dialog, i: usize, cx: &mut Context<Self>) -> Dialog {
        let (title, hint, action) = [
            (
                "连接到你的数据",
                "工作台上方的「新建」可以创建数据库或服务器连接。准备好主机、端口和登录方式，建议先测试再保存。",
                "新建连接",
            ),
            (
                "运行第一条查询",
                "点击高亮的「SQL 练习场」打开本地示例库。按 F5 运行，再切换到图表核对服务延迟，无需服务器。",
                "打开练习场",
            ),
            (
                "快速查找",
                "点击顶部的放大镜或按 Ctrl+K 可以查找命令、连接、文档及草稿。试试输入“SQL”。",
                "打开搜索",
            ),
            (
                "从当前页面提问",
                "点击顶部的星光图标打开 AI 助手，查看当前上下文。用 @ 引用资源，用 / 打开命令。",
                "打开助手",
            ),
        ][i.min(3)];
        dialog
            .title(format!("{title}  ·  {} / 4", i + 1))
            .description(hint)
            .footer(
                DialogFooter::new()
                    .child(
                        self.dialog_action("guide-skip", "跳过", false, cx, |a, cx| {
                            a.features.settings.guide = None;
                            cx.notify()
                        }),
                    )
                    .when(i > 0, |s| {
                        s.child(self.dialog_action(
                            "guide-prev",
                            "上一步",
                            false,
                            cx,
                            move |a, cx| {
                                a.features.settings.guide = Some(i - 1);
                                cx.notify()
                            },
                        ))
                    })
                    .child(div().flex_1())
                    .child(
                        self.dialog_action("guide-act", action, false, cx, move |a, cx| {
                            a.features.settings.guide = None;
                            match i {
                                0 => a.db_new_draft(cx),
                                1 => a.sql_lab(cx),
                                2 => a.open_palette(cx),
                                _ => a.toggle_assistant(cx),
                            }
                        }),
                    )
                    .child(self.dialog_action(
                        "guide-next",
                        if i == 3 { "完成" } else { "下一步" },
                        true,
                        cx,
                        move |a, cx| {
                            a.features.settings.guide = (i < 3).then_some(i + 1);
                            cx.notify()
                        },
                    )),
            )
    }

    fn render_settings_database(&self, cx: &mut Context<Self>) -> AnyElement {
        // 将数据库权限说明与开关分开排版，窄窗口中保留完整的确认条件。
        let confirm_note =
            "查询与写入设置适用于 AI 生成的 SQL 草稿。结构变更、多条语句和无法识别的操作仍需确认。";
        let redis_note = "允许助手读取 GET、TTL 等命令结果。当前版本仅提供手动读取。";
        let panel = || ws::panel().flex_none();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(caption("表与查询结果"))
            .child(
                panel()
                    .child(self.setting_toggle(
                        "comments",
                        "显示表注释",
                        "在左侧表名旁显示注释，支持按注释搜索。",
                        |s| &mut s.show_table_comments,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "column-types",
                        "显示字段类型",
                        "在结果表头显示字段类型。",
                        |s| &mut s.show_field_types,
                        cx,
                    )),
            )
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption("AI SQL 二次确认"))
                    .child(muted("开启后，执行前弹窗确认")),
            )
            .child(
                panel()
                    .child(self.setting_toggle(
                        "confirm-query",
                        "查询",
                        "SELECT、SHOW、DESC 等只读语句",
                        |s| &mut s.ai_confirm_query,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "confirm-insert",
                        "新增",
                        "INSERT INTO 插入新记录",
                        |s| &mut s.ai_confirm_insert,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "confirm-update",
                        "修改",
                        "UPDATE 更新已有记录",
                        |s| &mut s.ai_confirm_update,
                        cx,
                    ))
                    .child(rule())
                    .child(self.setting_toggle(
                        "confirm-delete",
                        "删除",
                        "DELETE FROM 删除记录",
                        |s| &mut s.ai_confirm_delete,
                        cx,
                    )),
            )
            .child(muted(confirm_note))
            .child(caption("Redis 自动执行").mt(px(8.)))
            .child(panel().child(self.setting_toggle(
                "auto-redis",
                "Redis 只读命令",
                redis_note,
                |s| &mut s.ai_auto_redis,
                cx,
            )))
            .into_any_element()
    }

    fn render_settings_update(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                ws::panel()
                    .flex_row()
                    .gap(px(12.))
                    .items_center()
                    .min_h(px(78.))
                    .px(px(18.))
                    .child(super::studio::glyph(40.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(self.setting_anchor("update", caption("qingye_board")))
                            .child(muted(concat!("当前版本：v", env!("CARGO_PKG_VERSION")))),
                    )
                    .child(
                        self.action("check-release", "检查更新", true, cx, |app, cx| {
                            app.check_release(cx)
                        }),
                    ),
            )
            .child(muted(if self.features.settings.release.is_empty() {
                "本地构建使用 GXBOARD_UPDATE_FEED 指定的发布清单。".to_owned()
            } else {
                self.features.settings.release.clone()
            }))
            .when_some(self.features.settings.release_link.clone(), |s, url| {
                s.child(self.action(
                    "release-open",
                    "查看新版本",
                    false,
                    cx,
                    move |_, cx| cx.open_url(&url),
                ))
            })
            .into_any_element()
    }

    pub(super) fn check_release(&mut self, cx: &mut Context<Self>) {
        self.features.settings.release_link = None;
        let Ok(url) = std::env::var("GXBOARD_UPDATE_FEED") else {
            self.features.settings.release = "当前版本没有配置 qingye_board 发布通道。".into();
            cx.notify();
            return;
        };
        if !url.starts_with("https://") {
            self.set_toast("更新清单必须使用 HTTPS", cx);
            return;
        }
        self.features.settings.release = "正在检查更新…".into();
        cx.notify();
        let job = cx.background_spawn(async move {
            let response = crate::net::http_request("GET", &url, "", "", 15);
            if let Some(e) = response.error {
                return Err(e);
            }
            let json = serde_json::from_str::<serde_json::Value>(&response.body)
                .map_err(|e| e.to_string())?;
            let version = json["version"].as_str().ok_or("未找到版本号")?;
            let parse = |s: &str| {
                s.trim_start_matches('v')
                    .split('.')
                    .map(|n| n.parse::<u32>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())
            };
            if parse(version)? <= parse(env!("CARGO_PKG_VERSION"))? {
                return Ok(("已是最新版本".to_owned(), None));
            }
            let link = json["url"]
                .as_str()
                .filter(|v| v.starts_with("https://"))
                .ok_or("无下载链接")?;
            Ok((format!("发现新版本 {version}"), Some(link.to_owned())))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                let (text, link) = result.unwrap_or_else(|e| (e, None));
                app.features.settings.release = text;
                app.features.settings.release_link = link;
                cx.notify()
            });
        })
        .detach();
    }

    fn render_settings_about(&self) -> AnyElement {
        // 版本信息和品牌字标保持一个组合，正文继续使用工作台字体。
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                self.setting_anchor("about", div())
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .py(px(18.))
                    .child(super::studio::glyph(48.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .font_family("Segoe UI")
                                    .text_size(px(23.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child("qingye_board"),
                            )
                            .child(muted(concat!(
                                "青也的个人工作台 · 效率至上    v",
                                env!("CARGO_PKG_VERSION")
                            ))),
                    ),
            )
            .child(rule())
            .child(caption("本地工作区"))
            .child(muted(
                "Rust · GPUI Kit · 本地开发环境、数据库、运维与接口测试",
            ))
            .child(muted(
                crate::store::PersistentState::store_path()
                    .display()
                    .to_string(),
            ))
            .into_any_element()
    }
    fn settings_field(
        &self,
        label: &'static str,
        id: InputId,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // 字段标题与输入框的间距跟随预览中的统一表单规范。
        crate::ui::form::stacked(label, self.input_box(id, placeholder, cx))
            .w_full()
            .map(|s| self.setting_anchor(label, s))
            .into_any_element()
    }

    pub(super) fn settings_open_section(&mut self, section: usize, cx: &mut Context<Self>) {
        self.features.settings.locate = "";
        self.features.settings.scroll.set_offset(Default::default());
        self.features.forms.settings_search.clear();
        self.features.settings.section = section;
        self.features.active_input = None;
        if section == 3 {
            self.features.settings.message.clear();
            if self.features.settings.acp_tab {
                self.scan_agents(cx);
            }
        }
        cx.notify()
    }

    fn settings_fetch_models(&mut self, cx: &mut Context<Self>) {
        let Some(epoch) = self.begin_api_request(cx) else {
            return;
        };
        let f = &self.features.forms;
        let base = f
            .ai_base
            .trim()
            .trim_end_matches('/')
            .trim_end_matches("/chat/completions");
        let url = format!("{base}/models");
        let headers = if f.ai_key.trim().is_empty() {
            String::new()
        } else {
            format!("Authorization: Bearer {}", f.ai_key.trim())
        };
        self.features.settings.models.clear();
        self.features.forms.ai_model_filter.clear();
        self.features.settings.message = "正在获取模型…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let response = crate::net::request_bytes("GET", &url, &headers, b"", 20, false);
            if let Some(e) = response.error {
                return Err(e);
            }
            let json = serde_json::from_str::<serde_json::Value>(&response.body)
                .map_err(|e| e.to_string())?;
            let rows = json["data"].as_array().ok_or_else(|| {
                json["error"]["message"]
                    .as_str()
                    .unwrap_or("未收到兼容的模型列表")
                    .to_string()
            })?;
            let mut models: Vec<_> = rows
                .iter()
                .filter_map(|x| x["id"].as_str().map(String::from))
                .collect();
            models.sort();
            models.dedup();
            Ok(models)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                let settings = &mut app.features.settings;
                if settings.ai_epoch != epoch {
                    return;
                }
                settings.message = match result {
                    Ok(models) => {
                        settings.models = models;
                        format!("可选模型 {} 个", settings.models.len())
                    }
                    Err(e) => format!("获取失败：{e}"),
                };
                cx.notify()
            });
        })
        .detach();
    }

    fn settings_test_ai(&mut self, cx: &mut Context<Self>) {
        let Some(epoch) = self.begin_api_request(cx) else {
            return;
        };
        let f = &self.features.forms;
        let key = f.ai_key.trim().to_string();
        let base = f.ai_base.trim().trim_end_matches('/').to_string();
        let model = f.ai_model.trim().to_string();
        if base.is_empty() || model.is_empty() {
            self.features.settings.message = "填写 API Base URL 和模型后再测试".into();
            cx.notify();
            return;
        }
        self.features.settings.message = "正在测试当前配置…".into();
        cx.notify();
        let url = if base.ends_with("/chat/completions") {
            base
        } else {
            format!("{base}/chat/completions")
        };
        let body = serde_json::json!({
            "model": model,
            "messages": [{"role": "user", "content": "Reply with exactly: OK"}],
            "stream": false
        })
        .to_string();
        let mut headers = String::from("Content-Type: application/json");
        if !key.is_empty() {
            headers.push_str(&format!("\nAuthorization: Bearer {key}"));
        }
        let task = cx.background_spawn(async move {
            crate::net::request_bytes("POST", &url, &headers, body.as_bytes(), 30, false)
        });
        cx.spawn(async move |this, cx| {
            let response = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.features.settings.ai_epoch != epoch {
                    return;
                }
                if let Some(error) = response.error {
                    this.features.settings.message = format!("测试失败：{error}");
                } else if let Ok(json) = serde_json::from_str::<serde_json::Value>(&response.body) {
                    if json["choices"][0]["message"]["content"].as_str().is_some() {
                        this.features.settings.message = format!(
                            "AI 连接成功（HTTP {:?}，{} ms）",
                            response.status, response.elapsed_ms
                        );
                    } else if let Some(message) = json["error"]["message"].as_str() {
                        this.features.settings.message = format!("AI 返回错误：{message}");
                    } else {
                        this.features.settings.message =
                            format!("AI 响应格式异常（HTTP {:?}）", response.status);
                    }
                } else {
                    this.features.settings.message =
                        format!("AI 响应不是 JSON（HTTP {:?}）", response.status);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn check_mark() -> Div {
    div()
        .rounded_full()
        .bg(accent_color())
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .child(kit_icon("check", 11., on_accent()))
}
