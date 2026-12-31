//! 组件库只负责排列实例和保存示例状态。正式组件来自 ui 和 Kit，色值从当前主题读取。
use super::*;
use gpui_component::{Disableable, tooltip::Tooltip};

const SECTIONS: [(&str, &str); 5] = [
    ("list-checks", "表单控件"),
    ("mouse-pointer-click", "按钮与反馈"),
    ("panel-top", "标签与导航"),
    ("folder-open", "资源列表"),
    ("table", "数据表格"),
];

pub(super) fn group(label: &'static str, content: impl IntoElement) -> Div {
    stack()
        .flex_none()
        .gap(px(13.))
        .py(px(19.))
        .border_t_1()
        .border_color(border_soft())
        .child(
            div()
                .text_color(fg_color())
                .text_size(px(14.))
                .font_weight(WEIGHT_SEMIBOLD)
                .child(label),
        )
        .child(content)
}

impl Playground {
    pub(super) fn catalog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // 右侧预览按目录真实占用的空间分配，外框两侧各有 1 px 描边。
        const MENU_WIDTH: f32 = 192.;
        const ROW: f32 = 36.;
        const BETWEEN: f32 = 4.;
        const GAP: f32 = 14.;
        let pane_width =
            window.viewport_size().width.as_f32() - 2. * (EDGE + 1.) - MENU_WIDTH - 3. * GAP;
        // 与正式导航共用选中底板。切换目录时仅改绘制位置，不移动按钮、焦点或滚动容器。
        let animate = ui::motion::enabled(window, cx);
        let offset = gpui_base::motion::transition(
            "catalog-selection",
            self.section as f32 * (ROW + BETWEEN),
            ui::motion::transition(ui::motion::REVEAL, animate),
            window,
            cx,
        );
        let menu = stack()
            .w(px(MENU_WIDTH))
            .flex_none()
            .relative()
            .child(folder_surface())
            .px(px(10.))
            .py(px(14.))
            .gap(px(4.))
            .child(
                line()
                    .flex_none()
                    .gap(px(9.))
                    .pl(px(10.))
                    .h(px(34.))
                    .mb(px(8.))
                    .child(kit_icon("layers", 18., fg_secondary()))
                    .child(
                        div()
                            .font_weight(WEIGHT_SEMIBOLD)
                            .text_size(px(16.))
                            .child("组件目录"),
                    ),
            )
            .child(
                stack()
                    .flex_none()
                    .relative()
                    .gap(px(BETWEEN))
                    .child(ui::selection_plate(
                        Axis::Vertical,
                        offset,
                        ROW,
                        spacing().radius,
                    ))
                    .children(SECTIONS.iter().enumerate().map(|(i, &(icon, name))| {
                        let selected = self.section == i;
                        line()
                            .id(("category", i))
                            .aria_label(name)
                            .cursor_pointer()
                            .flex_none()
                            .h(px(ROW))
                            .gap(px(10.))
                            .px(px(10.))
                            .rounded(px(spacing().radius))
                            .text_size(px(typography().button))
                            .when(selected, |s| {
                                s.font_weight(WEIGHT_SEMIBOLD).text_color(accent_ink())
                            })
                            .when(!selected, |s| {
                                s.text_color(fg_secondary()).hover(|s| s.bg(hover_fill()))
                            })
                            .active(|s| s.bg(primary_soft()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.section = i;
                                cx.notify();
                            }))
                            .child(kit_icon(
                                icon,
                                17.,
                                if selected {
                                    accent_ink()
                                } else {
                                    fg_secondary()
                                },
                            ))
                            .child(name)
                    })),
            );
        let body = match self.section {
            // 默认优先呈现完整表单，所有输入状态只属于本次预览。
            0 => self.form_examples(pane_width, window, cx),
            1 => self.buttons(),
            2 => self.navigation(cx),
            3 => {
                // 直接复用首页列表，当前收藏与筛选在两个预览位置间连续保留。
                let layout = ResourceLayout::new(pane_width);
                return div()
                    .size_full()
                    .flex()
                    .p(px(GAP))
                    .gap(px(GAP))
                    .bg(inset_color())
                    .child(menu)
                    .child(self.preview_list(layout, cx))
                    .into_any_element();
            }
            _ => stack().child(group(
                "可拖动列宽",
                div()
                    .h(px(287.))
                    .rounded(px(10.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(border())
                    .child(DataTable::new(&self.table).stripe(true)),
            )),
        };
        div()
            .size_full()
            .flex()
            .p(px(GAP))
            .gap(px(GAP))
            .bg(inset_color())
            .child(menu)
            .child(
                stack()
                    .relative()
                    .flex_1()
                    .child(collection_surface())
                    .px(px(20.))
                    .pb(px(10.))
                    .child(
                        line()
                            .flex_none()
                            .h(px(62.))
                            .gap(px(10.))
                            .child(kit_icon(SECTIONS[self.section].0, 19., fg_secondary()))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(WEIGHT_SEMIBOLD)
                                    .child(SECTIONS[self.section].1),
                            ),
                    )
                    .child(
                        stack()
                            .id(("demo-section", self.section))
                            .flex_1()
                            .overflow_y_scroll()
                            .child(body.flex_none().with_animation(
                                ("catalog-reveal", self.section),
                                ui::ease(ui::motion::FEEDBACK, animate),
                                |content, t| content.opacity(0.65 + t * 0.35),
                            )),
                    ),
            )
            .into_any_element()
    }

    fn buttons(&self) -> Div {
        stack()
            .child(group(
                "主要操作与次要操作",
                line()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        ui::action_button("add-server-demo", "plus", "新建服务器连接", true)
                            .on_click(|_, w, cx| show_dialog(w, cx)),
                    )
                    .child(
                        ui::action_button("view-demo", "eye", "预览", false)
                            .on_click(announce("预览")),
                    )
                    .child(
                        command_button("cancel-demo", false)
                            .ghost()
                            .label("取消")
                            .on_click(announce("取消")),
                    ),
            ))
            .child(group(
                "图标与菜单",
                line()
                    .gap_3()
                    .child(mini("show-search", "search", "搜索").on_click(announce("搜索")))
                    .child(mini("show-copy", "copy", "复制").on_click(announce("复制")))
                    .child(
                        mini("show-more", "ellipsis", "更多操作").dropdown_menu(|m, _, _| {
                            m.item(PopupMenuItem::new("收藏").on_click(announce("收藏")))
                                .item(PopupMenuItem::new("复制名称").on_click(announce("复制名称")))
                        }),
                    ),
            ))
            .child(group(
                "进行中与禁用",
                line()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        command_button("pending", false)
                            .loading(true)
                            .label("保存中"),
                    )
                    .child(
                        command_button("unavailable", false)
                            .disabled(true)
                            .label("不可用"),
                    ),
            ))
            .child(group(
                "加载反馈",
                stack()
                    .gap(px(14.))
                    .child(ui::Loading::panel("正在获取推荐视频", &ui::art::PLAYER))
                    .child(ui::Loading::banner(
                        "正在搜索视频 · 2 / 4",
                        &ui::art::FLIGHT,
                    ))
                    .child(ui::Loading::inline("正在加载更多视频")),
            ))
            .child(group(
                "浮层反馈",
                line()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        command_button("feedback", false)
                            .label("显示提示")
                            .on_click(announce("已复制名称")),
                    )
                    .child(
                        command_button("folder-dialog", false)
                            .label("双层折页弹窗")
                            .on_click(|_, w, cx| show_dialog(w, cx)),
                    ),
            ))
    }

    fn navigation(&self, cx: &mut Context<Self>) -> Div {
        let tabs = |id, i: usize, names| {
            text_tabs(id, self.tab[i], names).on_click(cx.listener(
                move |this, index: &usize, _, cx| {
                    this.tab[i] = *index;
                    cx.notify();
                },
            ))
        };
        stack()
            .child(group(
                "下划线标签",
                tabs(
                    "example-underline",
                    0,
                    &["终端", "远程文件", "系统监控", "Docker"],
                ),
            ))
            .child(group(
                "分段选择",
                div().w(px(266.)).child(
                    // 与工作区一样使用整行等宽的切换目标。
                    ui::segments("example-segment", self.tab[1], ["最近使用", "我的收藏"])
                        .on_click(cx.listener(|this, i: &usize, _, cx| {
                            this.tab[1] = *i;
                            cx.notify()
                        })),
                ),
            ))
            .child(group(
                "文件夹页签",
                div()
                    .bg(inset_color())
                    .rounded(px(9.))
                    .pt(px(6.))
                    .px(px(8.))
                    .child(
                        tabs(
                            "example-folders",
                            2,
                            &["青野工作室", "预发布环境", "备份节点"],
                        )
                        .folder()
                        .gap_0(),
                    ),
            ))
    }

    pub(super) fn appearance(&self, cx: &mut Context<Self>) -> AnyElement {
        // 主题预览不写回设置。每次重绘从颜色函数读取，文件热更新和手动切换走同一条路径。
        let tokens = [
            ("窗口", bg_color()),
            ("面板", surface_color()),
            ("侧栏", rail_color()),
            ("弹窗", dialog_color()),
            ("输入区", inset_color()),
            ("选中", picked_color()),
            ("主文字", fg_color()),
            ("次文字", fg_secondary()),
            ("辅助文字", fg_muted()),
            ("边框", border()),
            ("分隔线", border_soft()),
            ("强调色", accent_color()),
        ];
        let palette =
            line()
                .gap(px(13.))
                .flex_wrap()
                .children(ACCENTS.iter().map(|&(key, name, color)| {
                    let color = rgb(swatch_rgb(key, color));
                    line()
                        .id(format!("swatch-{key}"))
                        .aria_label(name)
                        .size(px(35.))
                        .rounded_full()
                        .border_2()
                        .border_color(if key == self.swatch {
                            fg_color()
                        } else {
                            border_soft()
                        })
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.border_color(fg_secondary()))
                        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.swatch = key;
                            apply_theme(if is_dark() { "dark" } else { "light" }, key);
                            sync_components(cx);
                            cx.notify()
                        }))
                        .child(div().size(px(25.)).rounded_full().bg(color))
                }));
        // 半透明边框保留透明度，便于直接对照 JSON 里的八位色值。
        let colors = line()
            .gap(px(14.))
            .flex_wrap()
            .children(tokens.into_iter().map(|(label, color)| {
                let value = u32::from(color);
                let hex = if value & 0xff == 0xff {
                    format!("#{:06X}", value >> 8)
                } else {
                    format!("#{value:08X}")
                };
                stack()
                    .gap(px(6.))
                    .w(px(107.))
                    .child(
                        div()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(border())
                            .bg(color)
                            .h(px(48.)),
                    )
                    .child(label)
                    .child(
                        div()
                            .font_family(MONO)
                            .text_color(fg_muted())
                            .text_size(px(12.))
                            .child(hex),
                    )
            }));
        // 直接取正式组件的图标和文字颜色，切换强调色时可对照哪些信息应保持可辨认。
        let states = line().flex_wrap().gap(px(18.)).children(
            [
                ("circle-check", "连接成功", success_text_color()),
                ("triangle-alert", "警告", warning_text()),
                ("circle-alert", "校验失败", danger_text()),
                ("info", "提示", tone(0)),
                ("star", "已收藏", tone(3)),
            ]
            .map(|(icon, label, color)| {
                line()
                    .gap(px(6.))
                    .text_color(color)
                    .child(kit_icon(icon, 16., color))
                    .child(label)
            }),
        );
        let type_scale = stack()
            .gap(px(9.))
            // 字体名取自当前主题，便于在不同电脑上核对实际选中的界面字体。
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(fg_secondary())
                    .child(format!("界面字体　{}", ui_font(cx))),
            )
            .child(
                div()
                    .text_size(px(30.))
                    .font_weight(WEIGHT_BOLD)
                    .child("下午好，青野"),
            )
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .child("快捷入口"),
            )
            .child(
                div()
                    .text_size(px(typography().body))
                    .child("最近使用的连接、应用与笔记"),
            )
            .child(
                div()
                    .font_family(MONO)
                    .text_size(px(typography().mono))
                    .text_color(fg_secondary())
                    .child("ssh studio.local"),
            );
        let sizes = spacing();
        let metrics = line()
            .flex_wrap()
            .gap(px(20.))
            .text_color(fg_secondary())
            .children(
                [
                    ("控件圆角", sizes.radius),
                    ("面板圆角", sizes.radius_lg),
                    ("弹窗内边距", sizes.dialog_padding),
                    ("按钮左右内边距", sizes.button_padding_x),
                    // 直接引用正式组件的度量，避免设计面板显示过时的尺寸。
                    ("表单高度", form::HEIGHT),
                    ("紧凑高度", form::COMPACT),
                    ("表单行距", form::ROW_GAP),
                ]
                .map(|(label, value)| div().child(format!("{label} {value} px"))),
            );
        let content = stack()
            .flex_none()
            .w_full()
            .max_w(px(1040.))
            .px(px(36.))
            .py_6()
            .child(
                div()
                    .mb(px(20.))
                    .font_weight(WEIGHT_SEMIBOLD)
                    .text_size(px(24.))
                    .child("主题与排版"),
            )
            .child(group("强调色", palette))
            .child(group("状态与图标", states))
            .child(group("界面颜色", colors))
            .child(group("文字层级", type_scale))
            .child(group("尺寸与间距", metrics))
            // 显示真实时间尺度，和右上角的减少动效开关配合查看。
            .child(group(
                "动效时长",
                line().flex_wrap().gap(px(20.)).children(
                    [
                        ("悬停与焦点", ui::motion::FEEDBACK),
                        ("面板与弹窗", ui::motion::REVEAL),
                        ("标签滑动响应", ui::motion::SETTLE),
                    ]
                    .map(|(label, value)| {
                        line().gap(px(8.)).child(label).child(
                            div()
                                .font_family(MONO)
                                .text_color(fg_secondary())
                                .child(format!("{value} ms")),
                        )
                    }),
                ),
            ))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(fg_muted())
                    .child("编辑 assets/themes 下的 JSON 文件，保存后预览会自动刷新。"),
            );
        stack()
            .id("sample-theme")
            .size_full()
            .overflow_y_scroll()
            .items_center()
            .child(content)
            .into_any_element()
    }
}
