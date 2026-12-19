use super::{GxboardApp, Route, color_svg, kit_icon, state::InputId};
use crate::theme::*;
use gpui::prelude::*;
use gpui::*;
use gpui_component::switch::Switch;

const SECTIONS: [(&str, &str, &str); 6] = [
    (
        "外观",
        "palette",
        "主题 亮色 暗色 跟随系统 配色主题 界面布局 顶部导航 侧边导航",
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
    ("关于我们", "info", "GXboard 版本"),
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
        .text_size(px(12.))
        .line_height(px(18.))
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
        let [bg, window, left, ink, dim, stroke, field] = if dark {
            [
                "#24282e", "#222428", "#292b30", "#f6f6f6", "#45484d", "#44474c", "#2b2e33",
            ]
        } else {
            [
                "#e4e9ef", "#ffffff", "#f8f9fb", "#111111", "#dfe4e9", "#dfe3e8", "#f6f8fa",
            ]
        };
        let clip = if dark && theme == "system" {
            r#"clip-path="url(#a)""#
        } else {
            ""
        };
        source.push_str(&format!(r##"<g {clip}><rect width="262" height="105" fill="{bg}"/><rect x="37" y="17" width="188" height="110" rx="7" fill="{window}"/><path fill="{left}" d="M37 34h57v72H37z"/><circle cx="47" cy="26" r="2" fill="#e7786e"/><circle cx="54" cy="26" r="2" fill="#e7be4e"/><circle cx="61" cy="26" r="2" fill="#48bd93"/><rect x="44" y="42" width="42" height="7" rx="3" fill="{ink}"/><rect x="44" y="56" width="42" height="7" rx="3" fill="{dim}"/><rect x="44" y="70" width="42" height="7" rx="3" fill="{dim}"/><rect x="107" y="42" width="76" height="5" rx="3" fill="{dim}"/><rect x="107" y="58" width="103" height="28" rx="3" fill="{field}" stroke="{stroke}"/><path stroke="{dim}" stroke-width="3" d="M119 68H198M119 75H198"/></g>"##));
    }
    source.push_str("</svg>");
    color_svg(&source, 262., 105.)
}

impl GxboardApp {
    pub(super) fn render_settings_workspace(&self, cx: &mut Context<Self>) -> AnyElement {
        let section = self.features.settings.section.min(SECTIONS.len() - 1);
        let needle = self.features.forms.settings_search.trim().to_lowercase();
        let side = div()
            .id("settings-menu")
            .w(px(204.))
            .flex_none()
            .h_full()
            .bg(surface_color())
            .border_r_1()
            .border_color(border())
            .px(px(12.))
            .pt(px(16.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(10.))
                    .h(px(30.))
                    .mb(px(11.))
                    .text_size(px(16.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child(kit_icon("settings", 16., fg_color()))
                    .child("设置"),
            )
            .children(SECTIONS.iter().enumerate().map(|(i, &(label, icon, _))| {
                let active = section == i && needle.is_empty();
                let fg = if active {
                    accent_color()
                } else {
                    fg_secondary()
                };
                div()
                    .id(format!("settings-nav-{i}"))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(38.))
                    .flex_none()
                    .px(px(12.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(fg)
                    .hover(|s| s.bg(primary_soft()))
                    .when(active, |s| {
                        s.bg(primary_soft()).font_weight(WEIGHT_SEMIBOLD)
                    })
                    .on_click(cx.listener(move |app, _, _, cx| app.settings_open_section(i, cx)))
                    .child(kit_icon(icon, 16., fg))
                    .child(label)
            }));
        let mut main = div()
            .w_full()
            .max_w(px(888.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(WEIGHT_CARD_TITLE)
                            .child(if needle.is_empty() {
                                SECTIONS[section].0
                            } else {
                                "搜索结果"
                            }),
                    )
                    .child(div().w(px(270.)).child(self.input_box(
                        InputId::SettingsSearch,
                        "搜索设置",
                        cx,
                    ))),
            );
        let mut found = false;
        for (i, &(label, _, terms)) in SECTIONS.iter().enumerate() {
            if if needle.is_empty() {
                i != section
            } else {
                !format!("{label} {terms}").to_lowercase().contains(&needle)
            } {
                continue;
            }
            found = true;
            let page = match i {
                0 => self.render_settings_appearance(cx),
                1 => self.render_settings_general(cx),
                2 => self.render_settings_database(cx),
                3 => self.render_settings_ai(cx),
                4 => self.render_settings_update(cx),
                _ => self.render_settings_about(),
            };
            main = main.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .bg(surface_color())
                    .border_1()
                    .border_color(border())
                    .rounded(px(15.))
                    .p(px(22.))
                    .gap(px(18.))
                    .when(!needle.is_empty(), |s| {
                        s.child(caption(label)).child(rule())
                    })
                    .child(page),
            )
        }
        if !found {
            main = main.child(
                div()
                    .py(px(40.))
                    .text_center()
                    .text_color(fg_muted())
                    .child(format!("未找到与「{needle}」相关的设置项")),
            )
        }
        div()
            .flex()
            .size_full()
            .min_h(px(0.))
            .child(side)
            .child(
                div()
                    .id(format!("settings-body-{section}"))
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .bg(inset_color())
                    .px(px(32.))
                    .pt(px(22.))
                    .pb(px(36.))
                    .child(main),
            )
            .into_any_element()
    }

    pub(super) fn apply_appearance(&mut self, cx: &mut Context<Self>) {
        let cfg = &self.state.settings;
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
        let colors = ACCENTS.iter().map(|&(key, _, c)| {
            let active = cfg.accent == key || (cfg.accent == "cyan" && key == "teal");
            div()
                .id(format!("palette-{key}"))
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
        let layouts = [
            ("top", "顶部导航", "为表格和编辑器留出更多宽度"),
            ("side", "侧边导航", "从左侧快速切换工作模块"),
        ]
        .into_iter()
        .map(|(key, label, sub)| {
            let active = cfg.layout == key;
            div()
                .id(format!("layout-{key}"))
                .flex_1()
                .min_w(px(0.))
                .h(px(70.))
                .flex()
                .items_center()
                .px(px(16.))
                .gap(px(12.))
                .border_1()
                .border_color(if active { accent_color() } else { border() })
                .rounded(px(10.))
                .cursor_pointer()
                .when(active, |s| s.bg(primary_soft()))
                .hover(|s| s.border_color(accent_color()))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.state.settings.layout = key.into();
                    app.persist();
                    cx.notify()
                }))
                .child(
                    div()
                        .w(px(54.))
                        .h(px(38.))
                        .flex_none()
                        .rounded(px(6.))
                        .bg(surface_color())
                        .border_1()
                        .border_color(border_soft())
                        .p(px(4.))
                        .flex()
                        .gap(px(3.))
                        .when(key == "top", |s| s.flex_col())
                        .child(
                            div()
                                .when(key == "top", |s| s.h(px(7.)))
                                .when(key == "side", |s| s.w(px(11.)))
                                .rounded(px(2.))
                                .bg(if active { accent_color() } else { fg_muted() }),
                        )
                        .child(div().flex_1().bg(primary_soft()).rounded(px(2.))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(WEIGHT_MEDIUM)
                                .child(label),
                        )
                        .child(muted(sub)),
                )
                .when(active, |s| s.child(check_mark()))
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
                    .child(caption("主题"))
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
                            .child(caption("配色主题"))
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
                    .child(caption("界面布局"))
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

    fn setting_toggle(
        &self,
        id: &'static str,
        title: &'static str,
        description: &'static str,
        field: fn(&mut crate::store::Settings) -> &mut bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let checked = *field(&mut self.state.settings.clone());
        div()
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
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .font_weight(WEIGHT_MEDIUM)
                            .child(title),
                    )
                    .child(muted(description)),
            )
            .child(
                Switch::new(id)
                    .checked(checked)
                    .color(accent_color())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let settings = &mut app.state.settings;
                        let current = field(settings);
                        *current = !*current;
                        if id == "reduce-motion" {
                            cx.set_reduce_motion(settings.reduced_motion);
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
        let group = || {
            div()
                .border_1()
                .border_color(border())
                .rounded(px(10.))
                .flex_none()
        };
        div().flex().flex_col().gap(px(10.))
            .child(group().child(self.setting_toggle("tray","启用系统托盘","在菜单栏 / 任务栏显示图标，关闭窗口后可随时唤回。",|s|&mut s.tray_enabled,cx)))
            .child(group().child(self.setting_toggle("close-tray","关闭时最小化到托盘","点击窗口关闭按钮时隐藏到托盘而非退出应用。",|s|&mut s.close_to_tray,cx)))
            .child(group().child(self.setting_toggle("startup","开机自启动","登录操作系统后自动启动 GXboard。",|s|&mut s.launch_at_startup,cx)))
            .child(group().flex().items_center().h(px(66.)).px(px(16.))
                .child(div().flex_1().flex().flex_col().gap(px(3.)).child(div().text_size(px(13.)).child("新手引导")).child(muted("分步演示如何新建连接、切换工作区、使用 AI 助手与云端同步。")))
                .child(self.action("guide-start","重新开始引导",false,cx,|app,cx|{app.go(Route::Home,cx);app.features.settings.guide=Some(0)})))
            .child(muted("左键单击托盘图标恢复窗口，右键打开快捷菜单。最小化到托盘后应用仍在后台运行，可从托盘或程序坞重新打开。").mt(px(8.)))
            .into_any_element()
    }

    pub(super) fn guide(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let steps = [
            (
                "新建连接",
                "点击「我的连接」右上角的新建，选择数据库或服务器类型，也可以使用 URI。",
            ),
            (
                "切换工作区",
                "通过导航栏切换开发、运维、测试、软件服务和工具箱。",
            ),
            (
                "AI 助手",
                "在设置中选择模型后，点击右上角打开 AI 助手，当前工作区会保留。",
            ),
            (
                "云端同步",
                "在笔记本的「云端存储与同步」中配置 WebDAV 目录，手动合并或上传已保存的笔记。",
            ),
        ];
        let (title, desc) = steps[i];
        div()
            .id("guide-screen")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000055))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(390.))
                    .bg(surface_color())
                    .rounded(px(14.))
                    .p(px(20.))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(caption(title))
                    .child(div().text_size(px(13.)).line_height(px(21.)).child(desc))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(muted(format!("{} / 4", i + 1)))
                            .child(div().flex_1())
                            .child(self.action("guide-skip", "跳过", false, cx, |app, cx| {
                                app.features.settings.guide = None;
                                cx.notify()
                            }))
                            .when(i > 0, |s| {
                                s.child(self.action(
                                    "guide-prev",
                                    "上一步",
                                    false,
                                    cx,
                                    move |app, cx| {
                                        app.features.settings.guide = Some(i - 1);
                                        cx.notify()
                                    },
                                ))
                            })
                            .child(self.action(
                                "guide-next",
                                if i == 3 { "完成" } else { "下一步" },
                                true,
                                cx,
                                move |app, cx| {
                                    app.features.settings.guide = (i < 3).then_some(i + 1);
                                    cx.notify()
                                },
                            )),
                    ),
            )
            .into_any_element()
    }

    fn render_settings_database(&self, cx: &mut Context<Self>) -> AnyElement {
        let panel = || {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .border_1()
                .border_color(border())
                .rounded(px(10.))
        };
        div().flex().flex_col().gap(px(10.))
            .child(caption("表与查询结果"))
            .child(panel().child(self.setting_toggle("comments","显示表注释","在左侧表名旁显示注释，支持按注释搜索。",|s|&mut s.show_table_comments,cx))
                .child(rule()).child(self.setting_toggle("column-types","显示字段类型","在结果表头显示字段类型。",|s|&mut s.show_field_types,cx)))
            .child(div().mt(px(8.)).flex().items_center().justify_between().child(caption("AI SQL 二次确认")).child(muted("开启后，执行前弹窗确认")))
            .child(panel().child(self.setting_toggle("confirm-query","查询","SELECT、SHOW、DESC 等只读语句",|s|&mut s.ai_confirm_query,cx))
                .child(rule()).child(self.setting_toggle("confirm-insert","新增","INSERT INTO 插入新记录",|s|&mut s.ai_confirm_insert,cx))
                .child(rule()).child(self.setting_toggle("confirm-update","修改","UPDATE 更新已有记录",|s|&mut s.ai_confirm_update,cx))
                .child(rule()).child(self.setting_toggle("confirm-delete","删除","DELETE FROM 删除记录",|s|&mut s.ai_confirm_delete,cx)))
            .child(muted("查询与写入设置适用于 AI 生成的 SQL 草稿。结构变更、多条语句和无法识别的操作仍需确认。"))
            .child(caption("Redis 自动执行").mt(px(8.)))
            .child(panel().child(self.setting_toggle("auto-redis","Redis 只读命令","允许助手读取 GET、TTL 等命令结果。当前版本仅提供手动读取。",|s|&mut s.ai_auto_redis,cx)))
            .into_any_element()
    }

    fn render_settings_update(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .items_center()
                    .h(px(78.))
                    .border_1()
                    .border_color(border())
                    .rounded(px(12.))
                    .px(px(18.))
                    .child(super::studio::glyph(40.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(caption("GXboard"))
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
            self.features.settings.release = "当前版本没有配置 GXboard 发布通道。".into();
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
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(caption(concat!("GXboard v", env!("CARGO_PKG_VERSION"))))
            .child(
                div()
                    .text_size(px(14.))
                    .child("新一代开发运维一体化管理面板工具"),
            )
            .child(rule())
            .child(caption("技术方向"))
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
    fn render_settings_ai(&self, cx: &mut Context<Self>) -> AnyElement {
        let message = if self.features.settings.message.is_empty() {
            div().into_any_element()
        } else {
            div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(7.0))
                .bg(rgba(0x10b9811a))
                .text_size(px(12.0))
                .text_color(success_text_color())
                .child(self.features.settings.message.clone())
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .flex_none()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(caption("服务商"))
                    .child(muted("兼容 OpenAI Chat Completions 协议")),
            )
            .child(
                div().flex().gap(px(8.)).flex_wrap().children(
                    [
                        ("DeepSeek", "https://api.deepseek.com", "deepseek-chat"),
                        ("OpenAI", "https://api.openai.com/v1", ""),
                        ("Ollama", "http://localhost:11434/v1", ""),
                        ("自定义", "", ""),
                    ]
                    .into_iter()
                    .map(|(label, base, model)| {
                        self.action(
                            format!("provider-{label}"),
                            label,
                            self.features.forms.ai_base == base,
                            cx,
                            move |app, cx| {
                                let f = &mut app.features.forms;
                                if f.ai_base != base {
                                    f.ai_base = base.into();
                                    f.ai_model = model.into();
                                    f.ai_key.clear();
                                    app.features.settings.models.clear();
                                    app.features.settings.message.clear();
                                    cx.notify()
                                }
                            },
                        )
                    }),
                ),
            )
            .child(self.settings_field(
                "API Base URL",
                InputId::AiBase,
                "https://api.deepseek.com",
                cx,
            ))
            .child(self.settings_field("模型", InputId::AiModel, "deepseek-chat", cx))
            .child(self.settings_field("API Key（选填）", InputId::AiKey, "sk-…（本地保存）", cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        crate::app::command_button("settings-save-ai", true)
                            .on_click(cx.listener(|this, _, _, cx| this.settings_save_ai(cx)))
                            .child("保存配置"),
                    )
                    .child(
                        crate::app::command_button("settings-test-ai", false)
                            .on_click(cx.listener(|this, _, _, cx| this.settings_test_ai(cx)))
                            .child("测试连接"),
                    ),
            )
            .child(self.action(
                "models-fetch",
                "获取可用模型",
                false,
                cx,
                Self::settings_fetch_models,
            ))
            .child(message)
            .when(!self.features.settings.models.is_empty(), |s| {
                s.child(
                    div()
                        .id("ai-model-list")
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .children(self.features.settings.models.iter().enumerate().map(
                            |(i, model)| {
                                let model = model.clone();
                                self.action(
                                    format!("ai-model-{i}"),
                                    model.clone(),
                                    self.features.forms.ai_model == model,
                                    cx,
                                    move |app, cx| {
                                        app.features.forms.ai_model = model.clone();
                                        app.features.settings.message =
                                            "已选择模型，点击保存后生效".into();
                                        cx.notify()
                                    },
                                )
                            },
                        )),
                )
            })
            .child(div().text_size(px(11.0)).text_color(fg_muted()).child(
                if self.state.settings.ai_api_key.trim().is_empty() {
                    "自建或本地模型可留空。"
                } else {
                    "当前已保存 AI API Key（界面不回显明文）。"
                },
            ))
            .child(self.assistant_settings(cx))
            .into_any_element()
    }

    fn settings_field(
        &self,
        label: &'static str,
        id: InputId,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .w_full()
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(WEIGHT_MEDIUM)
                    .text_color(fg_secondary())
                    .child(label),
            )
            .child(self.input_box(id, placeholder, cx))
            .into_any_element()
    }

    pub(super) fn settings_open_section(&mut self, section: usize, cx: &mut Context<Self>) {
        self.features.forms.settings_search.clear();
        self.features.settings.section = section;
        self.features.active_input = None;
        if section == 3 {
            let settings = &self.state.settings;
            let f = &mut self.features.forms;
            if f.ai_base.trim().is_empty() {
                f.ai_base = settings.ai_base_url.clone();
            }
            if f.ai_model.trim().is_empty() {
                f.ai_model = settings.ai_model.clone();
            }
            if f.ai_key.is_empty() && f.ai_base.trim() == settings.ai_base_url {
                f.ai_key = settings.ai_api_key.clone();
            }
            self.features.settings.message.clear();
        }
        cx.notify();
    }

    fn settings_save_ai(&mut self, cx: &mut Context<Self>) {
        let f = &self.features.forms;
        let base = f.ai_base.trim().to_string();
        let model = f.ai_model.trim().to_string();
        let key = f.ai_key.trim().to_string();
        if base.is_empty() || model.is_empty() {
            self.features.settings.message = "请填写 API Base URL 和模型".to_string();
            cx.notify();
            return;
        }
        if self.features.assistant.task.is_some() {
            self.features.settings.message = "请先完成或停止当前任务再切换模型".into();
            cx.notify();
            return;
        }
        self.features.assistant.generation += 1;
        self.state.assistant.verified.clear();
        self.state.settings.ai_configured = true;
        self.state.settings.ai_provider = match base.as_str() {
            "https://api.deepseek.com" => "deepseek",
            "https://api.openai.com/v1" => "openai",
            "http://localhost:11434/v1" => "ollama",
            _ => "custom",
        }
        .into();
        self.state.settings.ai_base_url = base;
        self.state.settings.ai_model = model;
        self.state.settings.ai_api_key = key;
        self.persist();
        if let Some(e) = &self.save_error {
            self.features.settings.message = e.clone();
            cx.notify();
            return;
        }
        self.features.settings.message = "AI 设置已保存到本地".to_string();
        self.set_toast("AI 设置已保存", cx);
        self.probe_model(cx);
        cx.notify();
    }

    fn settings_fetch_models(&mut self, cx: &mut Context<Self>) {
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
        self.features.settings.message = "正在获取模型…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let response = crate::net::http_request("GET", &url, &headers, "", 20);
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
            "stream": false,
            "max_tokens": 8
        })
        .to_string();
        let mut headers = String::from("Content-Type: application/json");
        if !key.is_empty() {
            headers.push_str(&format!("\nAuthorization: Bearer {key}"));
        }
        let task = cx.background_spawn(async move {
            crate::net::http_request("POST", &url, &headers, &body, 30)
        });
        cx.spawn(async move |this, cx| {
            let response = task.await;
            let _ = this.update(cx, |this, cx| {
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
