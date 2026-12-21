//! cargo ui 的独立窗口。样例数据、输入、收藏和主题只保存在内存里。
//! 预览不创建 GxboardApp，不访问连接、请求或笔记，也不调用工作台的业务回调。
mod catalog;
mod forms;
// 工作区示例只组装共享组件，入口不依赖正式的连接、安装或同步状态。
mod workspace;
use forms::show_dialog;

use crate::{
    theme::*,
    ui::{
        self, command_button, form,
        home::{self, HomeLayout, ResourceLayout},
        kit_icon, mini, text_tabs,
    },
};
use gpui::{prelude::*, *};
use gpui_component::{
    Root, WindowExt,
    button::ButtonVariants,
    dialog::DialogFooter,
    input::{InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    table::{Column, DataTable, TableDelegate, TableState},
};

const BAR: f32 = 60.;
const EDGE: f32 = 14.;

/// 按正式页的资源种类顺序提供示例。地址只用于演示排版，点击不会联网。
const EXAMPLES: [(usize, &str, &str, &str); 7] = [
    (3, "青也工作室", "SSH · studio.local", "刚刚"),
    (4, "发布清单", "笔记 · Markdown", "12 分钟前"),
    (2, "用户详情", "GET · 工作台", "35 分钟前"),
    (0, "本地开发库", "SQLite · demo.db", "1 小时前"),
    (1, "本地终端", "PowerShell · CMD", "昨天"),
    (5, "图床", "工具箱", "昨天"),
    (2, "订单列表", "GET · 订单服务", "已保存"),
];

pub(super) fn root(window: &mut Window, cx: &mut App) -> Entity<Root> {
    apply_theme("dark", "ink");
    sync_components(cx);
    let table = cx.new(|cx| TableState::new(Samples, window, cx));
    let search = cx.new(|cx| InputState::new(window, cx).placeholder("按名称或地址查找"));
    let fields = forms::Examples::new(window, cx);
    let sample = workspace::Sample::new(window, cx);
    let view = cx.new(|cx: &mut Context<Playground>| {
        // 只订阅一次，切换目录与切换主题不会重置输入法状态。
        let subscription = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify()
            }
        });
        Playground {
            table,
            search,
            fields,
            sample,
            _subscription: subscription,
            page: 0,
            section: 0,
            tab: [0; 3],
            swatch: "ink",
            starred: false,
            searching: false,
            filter: 0,
            pinned: [true, false, true, false, false, false, false],
            hover: None,
            lifts: Default::default(),
        }
    });
    cx.new(|cx| Root::new(view, window, cx))
}

struct Playground {
    table: Entity<TableState<Samples>>,
    search: Entity<InputState>,
    fields: forms::Examples,
    sample: workspace::Sample,
    _subscription: Subscription,
    page: usize,
    section: usize,
    // 三种页签分开保存，使比较不同选中样式时彼此独立。
    tab: [usize; 3],
    swatch: &'static str,
    starred: bool,
    searching: bool,
    filter: usize,
    pinned: [bool; EXAMPLES.len()],
    hover: Option<usize>,
    lifts: [ui::Slide; 4],
}

// 使用 Kit 的虚拟表格和真实列配置，列拖动、选择与主题刷新均可直接检验。
struct Samples;
const ROWS: [[&str; 3]; 5] = [
    ["工作区", "background", "页面底色"],
    ["侧栏", "sidebar", "导航背景"],
    ["弹窗", "dialog", "正文与操作栏"],
    ["边框", "border", "控件轮廓"],
    ["次要文字", "muted", "说明文字"],
];

impl TableDelegate for Samples {
    fn columns_count(&self, _: &App) -> usize {
        3
    }
    fn rows_count(&self, _: &App) -> usize {
        ROWS.len()
    }

    fn column(&self, index: usize, _: &App) -> Column {
        let (key, name) = [("element", "组件"), ("token", "主题字段"), ("use", "用途")][index];
        Column::new(key, name).width(px(210.)).resizable(true)
    }

    fn render_td(
        &mut self,
        row: usize,
        column: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div().child(ROWS[row][column])
    }
}

fn line() -> Div {
    div().flex().items_center().min_w_0()
}
fn stack() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}

/// 真实菜单和真实动作在正式窗口绑定。预览中的业务入口仅展示当前组件的本地反馈。
fn announce(label: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_, window, cx| window.push_notification(format!("组件预览 · {label}"), cx)
}

impl Playground {
    fn bar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        // 窄窗口保留闪电标记，优先让全部页签和右侧操作保持可见。
        let narrow = width < 880.;
        line()
            .h(px(BAR))
            .flex_none()
            .px(px(20.))
            .gap(px(if narrow { 9. } else { 14. }))
            .child(ui::glyph(28.))
            .when(!narrow, |bar| {
                bar.child(
                    div()
                        .font_family("Segoe UI")
                        .font_weight(WEIGHT_SEMIBOLD)
                        .text_size(px(18.))
                        .child("qingye_board"),
                )
                .child(div().h(px(19.)).w(px(1.)).bg(border()))
            })
            .child(
                div().w(px(303.)).child(
                    text_tabs(
                        "preview-pages",
                        self.page,
                        &["首页预览", "工作区", "组件库", "主题"],
                    )
                    .on_click(cx.listener(|this, page: &usize, _, cx| {
                        this.page = *page;
                        this.hover = None;
                        cx.notify();
                    })),
                ),
            )
            .child(div().flex_1())
            .child(
                command_button("dialog", false)
                    .label("打开弹窗")
                    .on_click(|_, w, cx| show_dialog(w, cx)),
            )
            .child(
                command_button("motion", false)
                    .ghost()
                    .label(if cx.reduce_motion() {
                        "开启动效"
                    } else {
                        "减少动效"
                    })
                    .on_click(cx.listener(|_, _, _, cx| {
                        let reduced = !cx.reduce_motion();
                        cx.set_reduce_motion(reduced);
                        cx.notify();
                    })),
            )
            .child(
                mini(
                    "mode",
                    if is_dark() { "sun" } else { "moon" },
                    if is_dark() {
                        "切换浅色"
                    } else {
                        "切换深色"
                    },
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    apply_theme(if is_dark() { "light" } else { "dark" }, this.swatch);
                    sync_components(cx);
                    cx.notify()
                })),
            )
    }

    fn filter_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let owner = cx.weak_entity();
        let current = self.filter;
        home::filter_button(current).dropdown_menu_with_anchor(
            Anchor::TopRight,
            move |mut m, _, _| {
                for (i, &label) in home::TYPES.iter().enumerate() {
                    let view = owner.clone();
                    m = m.item(PopupMenuItem::new(label).checked(i == current).on_click(
                        move |_, _, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.filter = i;
                                cx.notify();
                            });
                        },
                    ));
                }
                m
            },
        )
    }

    fn preview_list(&self, layout: ResourceLayout, cx: &mut Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let expanded = self.searching || !query.is_empty();
        let tabs =
            home::library_tabs(self.starred).on_click(cx.listener(|this, i: &usize, _, cx| {
                this.starred = *i == 1;
                cx.notify();
            }));
        let field = (layout.inline_search() || expanded).then(|| {
            form::Field::new(&self.search, "查找资源")
                .kind(form::Kind::Search)
                .into_any_element()
        });
        let toggle = mini(
            "recent-search",
            if expanded { "x" } else { "search" },
            if expanded {
                "关闭搜索"
            } else {
                "查找资源"
            },
        )
        .on_click(cx.listener(move |this, _, w, cx| {
            this.searching = !expanded;
            if expanded {
                this.search.update(cx, |s, cx| s.set_value("", w, cx));
            } else {
                w.focus(&this.search.focus_handle(cx), cx);
            }
            cx.notify();
        }));
        let mut items = home::resource_list();
        let mut empty = true;
        for (i, &(kind, title, detail, time)) in EXAMPLES.iter().enumerate() {
            if (self.starred && !self.pinned[i])
                || (self.filter != 0 && self.filter != kind + 1)
                || !format!("{title} {detail}").to_lowercase().contains(&query)
            {
                continue;
            }
            empty = false;
            items =
                items.child(
                    layout
                        .resource(
                            ("sample", i),
                            kind,
                            title.into(),
                            detail.into(),
                            time.into(),
                        )
                        .child(
                            home::favorite_button(("sample-pin", i), self.pinned[i]).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.pinned[i] = !this.pinned[i];
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            mini(("sample-more", i), "ellipsis", "更多操作")
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                                    m.item(PopupMenuItem::new("查看示例").on_click(announce(title)))
                                }),
                        )
                        .on_click(announce(title)),
                );
        }
        if empty {
            items = items.child(home::empty_list(
                "没有匹配的资源",
                "尝试其他名称或资源类型",
                command_button("clear-filter", false)
                    .label("显示全部")
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.search.update(cx, |s, cx| s.set_value("", w, cx));
                        this.filter = 0;
                        this.starred = false;
                        cx.notify();
                    })),
            ));
        }
        layout.panel(tabs, field, toggle, self.filter_menu(cx), items)
    }

    fn home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let viewport = window.viewport_size();
        let layout = HomeLayout::new(
            viewport.width.as_f32() - EDGE * 2. - 2.,
            viewport.height.as_f32() - BAR - EDGE - 2.,
        );
        let motion = ui::motion::enabled(window, cx);
        for (i, lift) in self.lifts.iter_mut().enumerate() {
            lift.hover(self.hover == Some(i), motion, window, cx);
        }
        let new = home::new_button().dropdown_menu(|mut m, _, _| {
            for label in ["数据库连接", "服务器连接", "终端会话", "接口请求", "笔记"]
            {
                m = m.item(PopupMenuItem::new(label).on_click(announce(label)));
            }
            m.separator()
                .item(PopupMenuItem::new("SQL 练习场").on_click(announce("SQL 练习场")))
        });
        let hero = layout.welcome(
            "青也",
            new,
            home::example_button(false).on_click(announce("SQL 练习场")),
            home::open_button().on_click(announce("打开")),
            Some(home::guide_button().on_click(announce("快速上手"))),
        );
        let shortcuts = layout.shortcuts(
            self.lifts.each_ref().map(|s| s.value),
            motion,
            |i, b| {
                b.on_click(announce(home::LAUNCHERS[i].1))
                    .on_hover(cx.listener(move |this, hover: &bool, _, cx| {
                        if *hover {
                            this.hover = Some(i);
                        } else if this.hover == Some(i) {
                            this.hover = None;
                        }
                        cx.notify();
                    }))
            },
            home::palette_button().on_click(announce("搜索命令")),
        );
        layout.page(hero, shortcuts, self.preview_list(layout.resources, cx))
    }
}

impl Render for Playground {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            0 => self.home(window, cx),
            1 => self.workspace(window, cx),
            2 => self.catalog(window, cx),
            _ => self.appearance(cx),
        };
        stack()
            .size_full()
            .bg(bg_color())
            // 预览使用工作台实际选中的字族，包含系统缺少首选字体时的回退结果。
            .font_family(ui_font(cx))
            .text_color(fg_color())
            .text_size(px(typography().body))
            .child(self.bar(window.viewport_size().width.as_f32(), cx))
            .child(
                stack()
                    .flex_1()
                    .mx(px(EDGE))
                    .mb(px(EDGE))
                    .bg(surface_color())
                    .border_1()
                    .border_color(border())
                    .rounded(px(18.))
                    .overflow_hidden()
                    // 只有页面索引变更才淡入；字段输入、切换配色和滚动不重播。
                    .child(stack().size_full().child(page).with_animation(
                        ("preview-page", self.page),
                        ui::ease(ui::motion::REVEAL, ui::motion::enabled(window, cx)),
                        |body, progress| body.opacity(0.65 + progress * 0.35),
                    )),
            )
    }
}
